use super::{
    archive::*,
    gpu,
    http::{self, Cancel, Http, Progress},
};
use crate::{config::ModelSize, runtime::Device};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};
const PUBLIC_HF: Option<(&str, &str)> = Some((
    "bluekds/cohere-transcribe-2.0-nano-onnx",
    "9f20036dcea6cd9ee9bc4abf7a1c743d4ee1a79e",
));
pub fn pack(dev: Device) -> &'static Pack {
    pack_for(dev, ModelSize::Standard)
}
pub fn pack_for(dev: Device, size: ModelSize) -> &'static Pack {
    manifest()
        .models
        .iter()
        .find(|p| p.file.id == size.folder(dev))
        .unwrap()
}
pub fn custom(dir: &Path) -> bool {
    dir.join("SOURCE.txt").exists()
}
pub fn valid(models: &Path, dev: Device) -> bool {
    valid_for(models, dev, ModelSize::Standard)
}
pub fn valid_for(models: &Path, dev: Device, size: ModelSize) -> bool {
    let p = models.join(size.folder(dev));
    if size != ModelSize::Standard {
        return verify(&p, &pack_for(dev, size).members);
    }
    if custom(&p) {
        return [
            "encoder.onnx",
            "decoder.onnx",
            "mel_filters.npy",
            "vocab.json",
        ]
        .iter()
        .all(|n| {
            regular(&p.join(n)).is_ok_and(|_| p.join(n).metadata().is_ok_and(|m| m.len() != 0))
        });
    }
    verify(&p, &pack(dev).members)
        || manifest()
            .legacy
            .iter()
            .any(|l| l.file.id == dev.folder() && verify(&p, &l.members))
}
fn listed_hash(bytes: &[u8], key: &str) -> Result<String> {
    for line in std::str::from_utf8(bytes)?
        .trim_start_matches('\u{feff}')
        .lines()
    {
        let mut fields = line.split_whitespace();
        if let (Some(h), Some(f)) = (fields.next(), fields.next())
            && f.trim_start_matches('*') == key
        {
            ensure!(
                h.len() == 64 && h.bytes().all(|c| c.is_ascii_hexdigit()),
                crate::text::invalid_custom_model_hash()
            );
            return Ok(h.to_ascii_lowercase());
        }
    }
    anyhow::bail!(crate::text::missing_model_hash_in_sha_sums())
}
#[test]
fn checksum_bom_and_missing_target() -> Result<()> {
    let hash = "A".repeat(64);
    let bytes = format!("\u{feff}{hash}  onnx/int8.zip\r\n");
    assert_eq!(
        listed_hash(bytes.as_bytes(), "onnx/int8.zip")?,
        hash.to_lowercase()
    );
    assert!(listed_hash(bytes.as_bytes(), "onnx/gpu_int8.zip").is_err());
    Ok(())
}
pub(crate) fn origin(repo: &str, rev: &str) -> Result<String> {
    ensure!(
        repo.split('/').count() == 2
            && [repo, rev].iter().all(|v| safe(v)
                && !v.ends_with('/')
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"./_-".contains(&b))),
        crate::text::invalid_repository_or_revision()
    );
    Ok(format!(
        "https://huggingface.co/{repo}/resolve/{}",
        rev.replace('/', "%2F")
    ))
}
#[derive(Clone)]
pub struct Private {
    pub repo: String,
    pub revision: String,
    pub token: Option<String>,
}
pub struct Fetch<'a> {
    pub models: &'a Path,
    pub runtime: &'a Path,
    pub device: Device,
    pub size: ModelSize,
    pub private: Option<Private>,
}
impl Fetch<'_> {
    pub async fn download(&self, net: &Http, progress: &mut Progress<'_>) -> Result<()> {
        ensure!(
            crate::runtime::CUDA_SUPPORTED || self.device == Device::Cpu,
            crate::runtime::cpu_only()
        );
        ensure!(
            self.size == ModelSize::Standard
                || (self.device == Device::Cpu && self.private.is_none())
        );
        let mut spec = pack_for(self.device, self.size).clone();
        let id = spec.file.id.clone();
        let dest = self.models.join(&id);
        ensure!(
            self.size != ModelSize::Standard || self.private.is_some() || !custom(&dest),
            crate::text::download_your_model_again_from_its()
        );
        regular(&self.models.join("silero_vad.onnx")).context(Failure::Invalid)?;
        recover(self.models, &[&id])?;
        let required = if self.private.is_some() {
            4 << 30
        } else {
            spec.file.size + spec.members.iter().map(|m| m.size).sum::<u64>()
        };
        reserve_space(self.models, required + (8 << 20))?;
        let stage = Stage::new(self.models)?;
        let dir = stage.0.join(&id);
        let cache = self.models.join(".downloads");
        let mut expected = None;
        let path = if let Some(private) = &self.private {
            let root = origin(&private.repo, &private.revision)?;
            let token = private.token.as_deref();
            let key = format!("onnx/{id}.zip");
            if let Some(bytes) = net
                .small(
                    &format!("{root}/SHA256SUMS.txt"),
                    token,
                    Duration::from_secs(60),
                )
                .await?
            {
                expected = Some(listed_hash(&bytes, &key)?);
            }
            spec.file.url = format!("{root}/{key}");
            spec.file.size = 1024 << 20;
            spec.file.sha.clear();
            net.fetch(&spec.file, &cache, token, false, progress)
                .await?
        } else {
            let primary = PUBLIC_HF
                .filter(|_| self.size == ModelSize::Standard)
                .map(|(repo, rev)| origin(repo, rev))
                .transpose()?
                .map(|root| format!("{root}/onnx/{id}.zip"));
            net.fetch_public(&spec.file, primary, &cache, progress)
                .await?
        };
        let extracted = (|| -> Result<()> {
            let actual = if self.private.is_some() {
                http::hash(&path)?
            } else {
                spec.file.sha.clone()
            };
            ensure!(
                expected.as_ref().is_none_or(|v| v == &actual),
                Failure::Hash
            );
            unpack(
                &path,
                &dir,
                &spec,
                false,
                self.private.is_some(),
                &net.cancel,
            )?;
            if let Some(pr) = &self.private {
                writeln!(
                    fs::File::create_new(dir.join("SOURCE.txt"))?,
                    "https://huggingface.co/{} revision {} onnx/{id}.zip sha256 {actual}",
                    pr.repo,
                    pr.revision
                )?;
            }
            Ok(())
        })();
        if self.private.is_some() {
            fs::remove_file(&path)?;
        }
        extracted.map_err(|e| {
            if e.is::<Failure>() {
                e
            } else {
                e.context(Failure::Invalid)
            }
        })?;
        regular(&self.models.join("silero_vad.onnx"))?;
        fs::copy(
            self.models.join("silero_vad.onnx"),
            stage.0.join("silero_vad.onnx"),
        )?;
        if self.device == Device::Cuda
            && !self
                .runtime
                .join("onnxruntime_providers_cuda.dll")
                .is_file()
        {
            let base = self
                .runtime
                .parent()
                .context(crate::text::runtime_folder_required())?;
            let target = gpu::target(base);
            if gpu::ready(&target, manifest()) {
                gpu::self_test(&target, &stage.0, self.device, &net.cancel)?;
            } else {
                let job = gpu::Preparation {
                    base,
                    core: self.runtime,
                    target: &target,
                    manifest: manifest(),
                };
                job.prepare(net, true, progress, |rt| {
                    gpu::self_test(rt, &stage.0, self.device, &net.cancel)
                })
                .await?;
            }
        } else {
            gpu::self_test_size(self.runtime, &stage.0, self.device, &net.cancel, self.size)?;
        }
        net.cancel.check()?;
        stage.publish(&dir, &dest)?;
        let _ = fs::remove_file(path);
        Ok(())
    }
}
pub fn cli(args: &[std::ffi::OsString], stage: &mut u8) -> Result<()> {
    let mut opts = std::collections::HashMap::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let key = a.to_str().context(crate::text::invalid_option())?;
        ensure!(
            matches!(
                key,
                "--fetch"
                    | "--models"
                    | "--runtime"
                    | "--device"
                    | "--model-size"
                    | "--stage-private"
                    | "--model-repo"
                    | "--model-revision"
                    | "--cancel-file"
                    | "--runtime-only"
                    | "--installer-proof"
            ),
            crate::text::unknown_option()
        );
        let value = if matches!(key, "--fetch" | "--installer-proof" | "--stage-private") {
            ""
        } else {
            it.next()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty() && !s.starts_with("--"))
                .context(crate::text::missing_option_value())?
        };
        ensure!(
            opts.insert(key, value).is_none(),
            crate::text::duplicate_option()
        );
    }
    let models = PathBuf::from(opts.get("--models").context("--models")?);
    let size = ModelSize::parse(opts.get("--model-size").copied().unwrap_or("standard"))?;
    let requested = *opts.get("--device").context("--device")?;
    let device = if size != ModelSize::Standard {
        ensure!(
            !opts.contains_key("--model-repo") && matches!(requested, "cpu" | "cuda"),
            "small models require public CPU packs"
        );
        Device::Cpu
    } else {
        Device::parse(requested)?
    };
    let base = std::env::current_exe()?.parent().unwrap().to_owned();
    let runtime = opts
        .get("--runtime")
        .map(PathBuf::from)
        .unwrap_or_else(|| base.join("runtime"));
    ensure!(
        models.is_absolute() && runtime.is_absolute(),
        crate::text::absolute_path_required()
    );
    ensure!(opts.contains_key("--model-repo") || !opts.contains_key("--model-revision"));
    let mode = opts.get("--runtime-only").copied();
    if let Some(m) = mode {
        ensure!(
            matches!(m, "reuse" | "download")
                && device == Device::Cuda
                && !opts.contains_key("--model-repo")
                && models.parent().is_some()
                && runtime.parent().is_some(),
            "invalid runtime-only request"
        );
    }
    let private = opts.get("--model-repo").map(|r| Private {
        repo: r.to_string(),
        revision: opts.get("--model-revision").unwrap_or(&"main").to_string(),
        token: std::env::var("HF_TOKEN")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty()),
    });
    let mut cancel = Cancel::default();
    if let Some(path) = opts.get("--cancel-file") {
        let p = PathBuf::from(path);
        ensure!(p.is_absolute());
        if p.exists() {
            *stage = 7;
            anyhow::bail!(crate::text::canceled());
        }
        cancel = Cancel::with_file(p.clone());
        let token = cancel.clone();
        std::thread::spawn(move || {
            loop {
                if p.exists() {
                    token.stop();
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
    }
    if let Some(pr) = &private {
        origin(&pr.repo, &pr.revision)?;
    }
    regular(&models.join("silero_vad.onnx")).context(crate::text::silero_file_required())?;
    *stage = 6;
    let driver = if device == Device::Cuda {
        let d = gpu::available();
        if let Err(e) = d.check() {
            if let Some(root) = runtime.parent() {
                gpu::record(root, &d, Some(3))?;
            }
            return Err(e.context(Failure::Test(3)));
        }
        Some(d)
    } else {
        None
    };
    let personal = private.is_some();
    let mut last = (u8::MAX, u64::MAX);
    let mut totals = std::collections::BTreeMap::<String, u64>::new();
    let mut received = std::collections::BTreeMap::<String, u64>::new();
    let mut progress = |name: &str, n: u64, total: u64, attempt: u8| {
        let key = (attempt, n >> 20);
        if key != last || n == total || n == 0 {
            last = key;
            received.insert(name.to_owned(), n);
            totals.insert(name.to_owned(), total);
            let all = received.values().sum::<u64>();
            let known = (!personal).then(|| totals.values().sum::<u64>());
            let _ = writeln!(
                std::io::stdout(),
                "{}",
                serde_json::json!({"event":"progress","aggregate_received":all,"aggregate_known_total":known,"id":name,"received":n,"total":if personal&&!name.ends_with(".whl"){None}else{Some(total)},"attempt":attempt+1})
            );
        }
    };
    // setup.ps1 already owns a staging directory. A direct private fetch
    // queues the pack for registration without replacing a public model.
    ensure!(
        !opts.contains_key("--stage-private")
            || (personal
                && models
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(".import-")
                        && n.len() == 40
                        && n[8..].bytes().all(|b| b.is_ascii_hexdigit()))),
        crate::text::invalid_temporary_folder()
    );
    let pending = if personal && !opts.contains_key("--stage-private") {
        let temp = Stage::new(&models)?;
        fs::copy(
            models.join("silero_vad.onnx"),
            temp.0.join("silero_vad.onnx"),
        )?;
        Some(temp)
    } else {
        None
    };
    let fetch = Fetch {
        models: pending.as_ref().map_or(&models, |p| &p.0),
        runtime: &runtime,
        device,
        size,
        private,
    };
    let result = http::run(async {
        if let Some(mode) = mode {
            let root = runtime.parent().unwrap();
            let dest = gpu::target(root);
            let job = gpu::Preparation {
                base: root,
                core: &runtime,
                target: &dest,
                manifest: manifest(),
            };
            return job
                .prepare_from(
                    if opts.contains_key("--installer-proof")
                        && models.parent().is_some_and(|p| p.ends_with("custom"))
                    {
                        models
                            .ancestors()
                            .nth(3)
                            .context(crate::text::invalid_installation_path())?
                    } else {
                        models.parent().unwrap()
                    },
                    &Http::new(60, cancel.clone())?,
                    mode == "download",
                    &mut progress,
                    |rt| gpu::self_test(rt, &models, device, &cancel),
                )
                .await;
        }
        fetch
            .download(&Http::new(60, cancel.clone())?, &mut progress)
            .await
    });
    if cancel.check().is_err() {
        *stage = 7;
    } else if !result.as_ref().is_err_and(|e| e.is::<gpu::Download>())
        && let Some(d) = driver
        && let Some(root) = runtime.parent()
    {
        gpu::record(root, &d, result.as_ref().err().map(|e| status(e, 6)))?;
    }
    result?;
    if let Some(temp) = pending {
        let stage = Stage::new(&models)?;
        fs::rename(temp.0.join(device.folder()), stage.0.join(device.folder()))?;
        publish_pending(&stage.0, &models, crate::catalog::next_key()?)?;
    }
    writeln!(std::io::stdout(), "{{\"event\":\"done\"}}")?;
    Ok(())
}

fn publish_pending(stage: &Path, models: &Path, mut key: u128) -> Result<()> {
    loop {
        let dest = models.join(format!(".pending-{key:032x}"));
        if !dest.try_exists()? {
            match fs::rename(stage, &dest) {
                Ok(()) => return Ok(()),
                Err(e) if !dest.try_exists()? => return Err(e.into()),
                Err(_) => {}
            }
        }
        key = key
            .checked_add(1)
            .context(crate::text::no_model_ids_available())?;
    }
}
#[test]
fn occupied_pending_key() -> Result<()> {
    let tmp = Stage::new(&std::env::temp_dir())?;
    for name in ["first", "second"] {
        let stage = Stage::new(&tmp.0)?;
        fs::write(stage.0.join(name), "x")?;
        publish_pending(&stage.0, &tmp.0, 1)?;
    }
    assert!(tmp.0.join(format!(".pending-{:032x}/first", 1)).is_file());
    assert!(tmp.0.join(format!(".pending-{:032x}/second", 2)).is_file());
    Ok(())
}
#[derive(Debug)]
pub enum Failure {
    Test(i32),
    Hash,
    Invalid,
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Test(c) => write!(f, "{}", crate::text::device_test_failed(c)),
            Self::Hash => write!(f, "{}", crate::text::sha_mismatch()),
            Self::Invalid => write!(f, "{}", crate::text::model_or_package_verification_failed()),
        }
    }
}
impl std::error::Error for Failure {}
pub fn status(e: &anyhow::Error, stage: u8) -> i32 {
    if let Some(Failure::Test(n)) = e.downcast_ref() {
        *n
    } else {
        classify(e, stage).0 as i32
    }
}
pub fn classify(e: &anyhow::Error, stage: u8) -> (u8, &'static str) {
    if e.is::<gpu::Download>() {
        return (13, "consent_required");
    }
    if stage == 2 {
        return (2, "arguments");
    }
    if stage == 7 {
        return (7, "cancelled");
    }
    if let Some(err) = e.downcast_ref::<std::io::Error>() {
        match err.raw_os_error() {
            Some(112 | 39) => return (9, "disk_full"),
            Some(5 | 19 | 32 | 33) => return (10, "permission"),
            _ => {}
        }
    }
    match e.downcast_ref::<Failure>() {
        Some(Failure::Test(_)) => (8, "self_test"),
        Some(Failure::Hash) => (11, "hash"),
        Some(Failure::Invalid) => (12, "invalid"),
        None => (6, "network"),
    }
}

pub fn error_report(e: &anyhow::Error, stage: u8) -> (u8, serde_json::Value) {
    let (code, kind) = classify(e, stage);
    let mut report = serde_json::json!({"event":"error","kind":kind,"code":code});
    if !crate::runtime::CUDA_SUPPORTED && e.to_string() == crate::runtime::cpu_only() {
        report["message"] = crate::runtime::cpu_only().into();
    }
    (code, report)
}
