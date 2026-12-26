//! A model directory is published by rename. Legacy moves are replayable until settings commit.
use crate::{
    config::{Field, ModelSize, Settings},
    runtime::Device,
    update::{
        archive::{Stage, directory, regular},
        models,
    },
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub source: String,
    #[serde(skip)]
    pub language: Option<crate::language::Language>,
}
pub fn valid_id(id: &str) -> bool {
    id.len() > 1
        && id.len() <= 42
        && id.starts_with('m')
        && id[1..].bytes().all(|b| b.is_ascii_digit())
}
pub fn root(models: &Path, id: Option<&str>) -> PathBuf {
    match id.filter(|s| valid_id(s)) {
        Some(id) => models.join("custom").join(id),
        None => models.into(),
    }
}
pub fn entry(models: &Path, id: &str) -> Result<Entry> {
    ensure!(valid_id(id));
    let p = root(models, Some(id));
    ensure!(p.is_dir());
    directory(&p)?;
    let file = p.join("model.json");
    regular(&file)?;
    ensure!(file.metadata()?.len() < 4096);
    let mut e: Entry = serde_json::from_slice(&fs::read(file)?)?;
    ensure!(e.id == id && e.name.chars().count() <= 24 && !e.name.contains(char::is_control));
    for folder in ["int8", "gpu_int8"] {
        let dir = p.join(folder);
        if dir.is_dir() {
            e.language = directory(&dir)
                .and_then(|_| crate::answer::language_tag(&dir))
                .unwrap_or_default();
            if e.language.is_some() {
                break;
            }
        }
    }
    Ok(e)
}
pub fn list(models: &Path) -> Vec<Entry> {
    let mut entries: Vec<_> = fs::read_dir(models.join("custom"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|d| entry(models, d.file_name().to_str()?).ok())
        .collect();
    entries.sort_by(|a, b| a.id.cmp(&b.id));
    entries
}
pub(crate) fn next_key() -> Result<u128> {
    static LAST: std::sync::Mutex<u128> = std::sync::Mutex::new(0);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    *last = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos()
        .max(*last + 1);
    Ok(*last)
}
fn unused_id(models: &Path, mut key: u128) -> Result<String> {
    loop {
        let id = format!("m{key}");
        if !root(models, Some(&id)).try_exists()? {
            return Ok(id);
        }
        key = key
            .checked_add(1)
            .context(crate::text::no_model_ids_available())?;
    }
}
#[test]
fn occupied_model_id() -> Result<()> {
    let tmp = Stage::new(&std::env::temp_dir())?;
    fs::create_dir_all(tmp.0.join("custom/m7"))?;
    assert_eq!(unused_id(&tmp.0, 7)?, "m8");
    assert!(next_key()? < next_key()?);
    Ok(())
}
pub fn create(models: &Path, name: &str, source: String) -> Result<Entry> {
    let mut base: String = name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(20)
        .collect();
    if base.is_empty() {
        base = crate::text::my_model().into()
    }
    let entries = list(models);
    let name = (1..1000)
        .map(|i| {
            if i == 1 {
                base.clone()
            } else {
                format!("{base} {i}")
            }
        })
        .find(|n| entries.iter().all(|e| &e.name != n))
        .context(crate::text::name_already_in_use())?;
    let id = unused_id(models, next_key()?)?;
    Ok(Entry {
        id,
        name,
        source,
        language: Default::default(),
    })
}
pub fn remove(models: &Path, id: &str, current: Option<&str>) -> Result<()> {
    ensure!(
        Some(id) != current,
        crate::text::apply_another_model_before_removing_this()
    );
    entry(models, id)?;
    let stage = Stage::new(&models.join("custom"))?;
    fs::rename(root(models, Some(id)), stage.0.join(id))?;
    // Drop removes the detached tree. Startup recovery retries locked files.
    Ok(())
}
pub fn init(models: &Path, dest: &Path, e: &Entry) -> Result<()> {
    directory(dest)?;
    regular(&models.join("silero_vad.onnx"))?;
    fs::copy(models.join("silero_vad.onnx"), dest.join("silero_vad.onnx"))?;
    fs::write(dest.join("model.json"), serde_json::to_vec_pretty(e)?)?;
    Ok(())
}
fn source(path: &Path) -> Result<String> {
    regular(path)?;
    ensure!(path.metadata()?.len() < 4096);
    let Ok(data) = String::from_utf8(fs::read(path)?) else {
        return Ok("Local model".into());
    };
    let mut fields = data.trim_start_matches('\u{feff}').split_whitespace();
    if let (Some(url), Some("revision"), Some(rev)) = (fields.next(), fields.next(), fields.next())
        && let Some(repo) = url.strip_prefix("https://huggingface.co/")
        && models::origin(repo, rev).is_ok()
    {
        return Ok(format!("{repo} @ {rev}"));
    }
    Ok("Local model".into())
}
#[derive(Serialize, Deserialize)]
struct Move {
    #[serde(default)]
    selected: bool,
    #[serde(default)]
    prefer_cpu: Option<bool>,
    entry: Entry,
    packs: Vec<String>,
}
fn move_pack(from: &Path, to: &Path) -> std::io::Result<()> {
    retry_move(from, to, || {
        std::thread::sleep(std::time::Duration::from_millis(100))
    })
}
fn retry_move(from: &Path, to: &Path, mut wait: impl FnMut()) -> std::io::Result<()> {
    for _ in 0..3 {
        match fs::rename(from, to) {
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32)) => wait(),
            result => return result,
        }
    }
    fs::rename(from, to)
}
fn publish(src: &Path, job: &Move) -> Result<()> {
    let temp = Stage::new(src)?;
    let file = temp.0.join("plan");
    fs::write(&file, serde_json::to_vec(job)?)?;
    move_pack(&file, &src.join(".migration.json"))
        .context(crate::text::cannot_save_migration_history())
}
fn resume(models: &Path, src: &Path, settings: &Path, prefer_cpu: bool) -> Result<()> {
    let journal = src.join(".migration.json");
    if !journal.exists() {
        return Ok(());
    }
    regular(&journal)?;
    let mut job: Move = serde_json::from_slice(&fs::read(&journal)?)?;
    let e = job.entry.clone();
    ensure!(valid_id(&e.id));
    let dest = root(models, Some(&e.id));
    let preferred = if job.prefer_cpu.unwrap_or(prefer_cpu) {
        "int8"
    } else {
        "gpu_int8"
    };
    let mut moved = false;
    let mut failure = None;
    let original_count = job.packs.len();
    for pack in job.packs.clone() {
        ensure!(matches!(pack.as_str(), "int8" | "gpu_int8"));
        let target = dest.join(&pack);
        let from = src.join(&pack);
        let result = (|| -> Result<()> {
            if !target.try_exists()? {
                let marker = from.join("SOURCE.txt");
                let exists = from.try_exists()?;
                if exists {
                    directory(&from)?;
                }
                if !exists || !marker.try_exists()? {
                    // Do not attach a future replacement to this interrupted import.
                    job.packs.retain(|id| id != &pack);
                    return Ok(());
                }
                regular(&marker).context(crate::text::cannot_verify_source_txt())?;
                if !dest.try_exists()? {
                    let stage = Stage::new(&models.join("custom"))?;
                    init(models, &stage.0, &e)?;
                    move_pack(&stage.0, &dest)?;
                }
                entry(models, &e.id)?;
                move_pack(&from, &target)?;
            }
            entry(models, &e.id)?;
            regular(&target.join("SOURCE.txt"))?;
            moved = true;
            if !job.selected && (pack == preferred || src != models) {
                let mut saved = Settings::load(settings);
                if (src != models || saved.model_size == ModelSize::Standard)
                    && saved.custom_model.as_ref() != Some(&e.id)
                {
                    saved.model_size = ModelSize::Standard;
                    saved.custom_model = Some(e.id.clone());
                    saved
                        .save_edit(settings, Field::ModelSize)
                        .context(Unsaved(e.id.clone()))?;
                }
                job.selected = true;
                publish(src, &job)?;
            }
            Ok(())
        })()
        .with_context(|| crate::text::cannot_migrate(&pack));
        if let Err(err) = result
            && (failure.is_none() || err.is::<Unsaved>())
        {
            failure = Some(err);
        }
    }
    if !moved && dest.is_dir() && !dest.join("int8").exists() && !dest.join("gpu_int8").exists() {
        remove(models, &e.id, None)?;
    }
    if let Some(err) = failure {
        if job.packs.len() != original_count
            && let Err(write) = publish(src, &job)
        {
            return Err(err.context(format!("{write:#}")));
        }
        return Err(err);
    }
    fs::remove_file(journal)?;
    Ok(())
}
fn migrate_from(models: &Path, src: &Path, settings: &Path, prefer_cpu: bool) -> Result<()> {
    resume(models, src, settings, prefer_cpu)?;
    let mut groups: Vec<(String, Vec<String>)> = vec![];
    for pack in if prefer_cpu {
        ["gpu_int8", "int8"]
    } else {
        ["int8", "gpu_int8"]
    } {
        let marker = src.join(pack).join("SOURCE.txt");
        if !marker.try_exists()? {
            continue;
        }
        let s = source(&marker).with_context(|| crate::text::cannot_read_source_txt_for(pack))?;
        if let Some((_, packs)) = groups.iter_mut().find(|g| g.0 == s) {
            packs.push(pack.into())
        } else {
            groups.push((s, vec![pack.into()]))
        }
    }
    for (s, packs) in groups {
        let name = s.split_once(" @ ").map_or(crate::text::my_model(), |x| x.1);
        let job = Move {
            selected: false,
            prefer_cpu: Some(prefer_cpu),
            entry: create(models, name, s.clone())?,
            packs,
        };
        publish(src, &job)?;
        resume(models, src, settings, prefer_cpu)?;
    }
    Ok(())
}
#[derive(Debug)]
struct Unsaved(String);
impl std::fmt::Display for Unsaved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(crate::text::cannot_save_custom_model_selection())
    }
}
pub fn startup(c: &mut crate::config::Cli, base: &Path) -> Result<()> {
    if !c.models.join("int8/SOURCE.txt").exists()
        && !c.models.join("gpu_int8/SOURCE.txt").exists()
        && !c.models.join(".migration.json").exists()
    {
        return startup_with(c, true);
    }
    let supported = crate::runtime::CUDA_SUPPORTED;
    let device = c.device.as_deref();
    let valid = supported
        && !matches!(device, Some("cpu" | "dml"))
        && models::valid(&c.models, Device::Cuda);
    let driver = valid.then(crate::update::gpu::available);
    let ready = driver.as_ref().is_some_and(|d| d.check().is_ok());
    let blocked = ready
        && driver
            .as_ref()
            .is_some_and(|d| crate::update::gpu::blocked(base, d));
    let gpu = prefer_gpu(supported, valid, device, ready, blocked);
    startup_with(c, !gpu)
}
fn prefer_gpu(
    supported: bool,
    valid: bool,
    device: Option<&str>,
    ready: bool,
    blocked: bool,
) -> bool {
    supported && valid && !matches!(device, Some("cpu" | "dml")) && ready && !blocked
}
#[test]
fn legacy_device_preference() {
    for (supported, valid, device, ready, blocked, expected) in [
        (true, true, None, true, false, true),
        (true, true, Some("cuda"), true, false, true),
        (true, false, Some("cuda"), true, false, false),
        (false, true, Some("cuda"), true, false, false),
        (true, true, Some("cpu"), true, false, false),
        (true, true, Some("dml"), true, false, false),
        (true, true, None, false, false, false),
        (true, true, None, true, true, false),
    ] {
        assert_eq!(
            prefer_gpu(supported, valid, device, ready, blocked),
            expected
        );
    }
}
fn startup_with(c: &mut crate::config::Cli, cpu: bool) -> Result<()> {
    migrate(&c.models, &c.settings, cpu).map_err(|e| {
        // The directory is already registered. Use it for this run while
        // keeping the journal so the next launch can retry the settings write.
        if c.model_size.is_none()
            && let Some(Unsaved(id)) = e.downcast_ref::<Unsaved>()
        {
            c.custom_model = Some(id.clone());
            c.model_size = Some(ModelSize::Standard);
        }
        anyhow::anyhow!(crate::text::cannot_migrate_custom_model(&e))
    })
}
pub fn migrate(models: &Path, settings: &Path, prefer_cpu: bool) -> Result<()> {
    if !models.is_dir() {
        return Ok(());
    }
    directory(models)?;
    crate::update::archive::recover(models, &["int8", "gpu_int8"])?;
    crate::update::archive::recover(&models.join("custom"), &[])?;
    let mut errors = Vec::new();
    if let Err(e) = migrate_from(models, models, settings, prefer_cpu) {
        errors.push(e.context(crate::text::cannot_register_existing_model()));
    }
    let mut pending: Vec<_> = fs::read_dir(models)?
        .flatten()
        .filter(|d| {
            d.file_name().to_str().is_some_and(|s| {
                s.starts_with(".pending-")
                    && s.len() == 41
                    && s[9..].bytes().all(|b| b.is_ascii_hexdigit())
            })
        })
        .map(|d| d.path())
        .collect();
    pending.sort_by_key(|p| p.metadata().and_then(|m| m.modified()).ok());
    for src in pending {
        let result = directory(&src)
            .and_then(|_| crate::update::archive::recover(&src, &[]))
            .and_then(|_| migrate_from(models, &src, settings, prefer_cpu));
        match result {
            Ok(()) => {
                let _ = fs::remove_dir(src);
            }
            Err(e) => errors.push(e.context(crate::text::cannot_register_pending_model())),
        }
    }
    // Keep the typed settings error for startup_with.
    if !errors.is_empty() {
        let index = errors.iter().rposition(|e| e.is::<Unsaved>()).unwrap_or(0);
        let mut cause = errors.remove(index);
        for e in errors {
            cause = cause.context(format!("{e:#}"));
        }
        return Err(cause);
    }
    Ok(())
}
pub fn devices(dir: &Path) -> (bool, bool) {
    (
        models::valid(dir, Device::Cpu),
        crate::runtime::CUDA_SUPPORTED && models::valid(dir, Device::Cuda),
    )
}

pub(crate) fn select_device(device: &mut Option<String>, dir: &Path) -> Result<()> {
    let (cpu, gpu) = devices(dir);
    match device.as_deref() {
        Some("cuda") => ensure!(gpu, crate::text::no_compatible_cuda_pack_check_device()),
        Some("cpu" | "dml") => ensure!(cpu, crate::text::no_cpu_pack_check_device_or()),
        None => match (cpu, gpu) {
            (true, false) => *device = Some("cpu".into()),
            (false, true) => *device = Some("cuda".into()),
            (false, false) => {
                anyhow::bail!(crate::text::no_usable_custom_pack_select_another())
            }
            _ => {}
        },
        _ => {}
    }
    Ok(())
}

#[test]
fn temporary_move_lock() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let tmp = Stage::new(&std::env::temp_dir())?;
    let from = tmp.0.join("int8");
    fs::create_dir(&from)?;
    let mut lock = Some(
        fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .custom_flags(0x02000000)
            .open(&from)?,
    );
    retry_move(&from, &tmp.0.join("moved"), || drop(lock.take().unwrap()))?;
    assert!(lock.is_none());
    Ok(())
}
