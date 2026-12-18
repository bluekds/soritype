use super::{
    archive::*,
    gpu,
    http::{self, Cancel, Http, Progress},
};
use crate::runtime::Device;
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};
// Set Some(("owner/repo","immutable revision")) after publication.
const PUBLIC_HF: Option<(&str, &str)> = None;
pub fn pack(dev: Device) -> &'static Pack {
    manifest()
        .models
        .iter()
        .find(|p| p.file.id == dev.folder())
        .unwrap()
}
pub fn custom(dir: &Path) -> bool {
    dir.join("SOURCE.txt").exists()
}
pub fn valid(models: &Path, dev: Device) -> bool {
    let p = models.join(dev.folder());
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
fn origin(repo: &str, rev: &str) -> Result<String> {
    ensure!(
        repo.split('/').count() == 2
            && [repo, rev].iter().all(|v| safe(v)
                && !v.ends_with('/')
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"./_-".contains(&b))),
        "저장소 또는 revision 오류"
    );
    Ok(format!("https://huggingface.co/{repo}/resolve/{rev}"))
}
pub struct Private {
    pub repo: String,
    pub revision: String,
    pub token: Option<String>,
}
pub struct Fetch<'a> {
    pub models: &'a Path,
    pub runtime: &'a Path,
    pub device: Device,
    pub private: Option<Private>,
}
impl Fetch<'_> {
    pub async fn download(&self, net: &Http, progress: &mut Progress<'_>) -> Result<()> {
        ensure!(
            crate::runtime::CUDA_SUPPORTED || self.device == Device::Cpu,
            crate::runtime::CPU_ONLY
        );
        let mut spec = pack(self.device).clone();
        let id = spec.file.id.clone();
        let dest = self.models.join(&id);
        ensure!(
            self.private.is_some() || !custom(&dest),
            "사용자 모델은 원래 저장소에서 다시 받아 주세요"
        );
        regular(&self.models.join("silero_vad.onnx")).context(Failure::Invalid)?;
        recover(self.models, &["int8", "gpu_int8"])?;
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
                for line in std::str::from_utf8(&bytes)?.lines() {
                    let mut fields = line.split_whitespace();
                    if let (Some(h), Some(f)) = (fields.next(), fields.next())
                        && f.trim_start_matches('*') == key
                    {
                        ensure!(
                            h.len() == 64 && h.bytes().all(|c| c.is_ascii_hexdigit()),
                            "개인 모델 해시 오류"
                        );
                        expected = Some(h.to_ascii_lowercase());
                        break;
                    }
                }
            }
            spec.file.url = format!("{root}/{key}");
            spec.file.size = 1024 << 20;
            spec.file.sha.clear();
            net.fetch(&spec.file, &cache, token, false, progress)
                .await?
        } else {
            let start = tokio::time::Instant::now();
            let mut urls = Vec::new();
            if let Some((repo, rev)) = PUBLIC_HF {
                urls.push(format!("{}/onnx/{id}.zip", origin(repo, rev)?));
            }
            urls.push(spec.file.url.clone());
            let mut result = Err(anyhow::anyhow!("모델 주소 없음"));
            for url in urls {
                net.cancel.check()?;
                spec.file.url = url;
                result = tokio::time::timeout_at(
                    start + Duration::from_secs(3600),
                    net.fetch(&spec.file, &cache, None, false, progress),
                )
                .await
                .context("파일 시간 초과")?;
                if result.is_ok() {
                    break;
                }
            }
            result?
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
            let base = self.runtime.parent().context("runtime 폴더 필요")?;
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
            gpu::self_test(self.runtime, &stage.0, self.device, &net.cancel)?;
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
        let key = a.to_str().context("옵션 오류")?;
        ensure!(
            matches!(
                key,
                "--fetch"
                    | "--models"
                    | "--runtime"
                    | "--device"
                    | "--model-repo"
                    | "--model-revision"
                    | "--cancel-file"
                    | "--runtime-only"
                    | "--installer-proof"
            ),
            "알 수 없는 옵션"
        );
        let value = if matches!(key, "--fetch" | "--installer-proof") {
            ""
        } else {
            it.next()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty() && !s.starts_with("--"))
                .context("옵션 값 누락")?
        };
        ensure!(opts.insert(key, value).is_none(), "중복 옵션");
    }
    let models = PathBuf::from(opts.get("--models").context("--models")?);
    let device = Device::parse(opts.get("--device").context("--device")?)?;
    let base = std::env::current_exe()?.parent().unwrap().to_owned();
    let runtime = opts
        .get("--runtime")
        .map(PathBuf::from)
        .unwrap_or_else(|| base.join("runtime"));
    ensure!(
        models.is_absolute() && runtime.is_absolute(),
        "절대 경로 필요"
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
    let cancel = Cancel::default();
    if let Some(path) = opts.get("--cancel-file") {
        let p = PathBuf::from(path);
        ensure!(p.is_absolute());
        if p.exists() {
            *stage = 7;
            anyhow::bail!("취소했습니다");
        }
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
    regular(&models.join("silero_vad.onnx")).context("Silero 파일이 필요합니다")?;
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
    let fetch = Fetch {
        models: &models,
        runtime: &runtime,
        device,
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
                    models.parent().unwrap(),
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
    writeln!(std::io::stdout(), "{{\"event\":\"done\"}}")?;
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
            Self::Test(c) => write!(f, "장치 자체 시험 실패 ({c})"),
            Self::Hash => write!(f, "SHA-256 불일치"),
            Self::Invalid => write!(f, "모델 또는 패키지 검증 실패"),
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
