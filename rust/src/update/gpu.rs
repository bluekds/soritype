use super::{
    archive::*,
    http::{self, Cancel, Http, Progress},
};
use crate::runtime::Device;
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

pub fn target(base: &Path) -> PathBuf {
    base.join("runtime")
        .join(env!("CARGO_PKG_VERSION"))
        .join("win-x64-gpu")
}
#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct Driver {
    pub version: i32,
    pub sm: i32,
    pub build: u64,
}
impl Driver {
    pub fn check(&self) -> Result<()> {
        let m = manifest();
        ensure!(self.version > 0, crate::text::nvidia_driver_not_found());
        ensure!(
            self.version >= m.driver_min,
            crate::text::a_cuda_driver_is_required(self.version)
        );
        ensure!(
            (m.sm_min..=m.sm_max).contains(&self.sm),
            crate::text::unsupported_gpu_sm(self.sm)
        );
        Ok(())
    }
}
// CUDA's API version can stay unchanged across a Windows driver patch.
fn file_version() -> Option<u64> {
    use windows_sys::Win32::{
        Storage::FileSystem::*,
        System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW},
    };
    unsafe {
        let module = GetModuleHandleW(crate::win::wide("nvcuda.dll").as_ptr());
        if module.is_null() {
            return None;
        }
        let mut path = vec![0u16; 32768];
        let n = GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32);
        if n == 0 || n as usize >= path.len() {
            return None;
        }
        let size = GetFileVersionInfoSizeW(path.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return None;
        }
        let mut bytes = vec![0u8; size as usize];
        if GetFileVersionInfoW(path.as_ptr(), 0, size, bytes.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let mut info = std::ptr::null_mut();
        let mut len = 0;
        if VerQueryValueW(
            bytes.as_ptr().cast(),
            crate::win::wide("\\").as_ptr(),
            &mut info,
            &mut len,
        ) == 0
            || info.is_null()
            || (len as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let v = info.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        Some(((v.dwFileVersionMS as u64) << 32) | v.dwFileVersionLS as u64)
    }
}
/// Only called inside the short-lived probe process.
pub fn probe() -> Result<Driver> {
    ensure!(crate::runtime::CUDA_SUPPORTED, crate::runtime::cpu_only());
    unsafe {
        use libloading::os::windows::Library;
        use windows_sys::Win32::System::LibraryLoader::LOAD_LIBRARY_SEARCH_SYSTEM32;
        let lib = Library::load_with_flags("nvcuda.dll", LOAD_LIBRARY_SEARCH_SYSTEM32)?;
        type Init = unsafe extern "system" fn(u32) -> i32;
        type Value = unsafe extern "system" fn(*mut i32) -> i32;
        type DeviceGet = unsafe extern "system" fn(*mut i32, i32) -> i32;
        type Attr = unsafe extern "system" fn(*mut i32, i32, i32) -> i32;
        let (mut version, mut count, mut device, mut major, mut minor) = (0, 0, 0, 0, 0);
        ensure!(lib.get::<Value>(b"cuDriverGetVersion\0")?(&mut version) == 0);
        let build = file_version().unwrap_or_default();
        let attr = lib.get::<Attr>(b"cuDeviceGetAttribute\0")?;
        if lib.get::<Init>(b"cuInit\0")?(0) == 0
            && lib.get::<Value>(b"cuDeviceGetCount\0")?(&mut count) == 0
            && count > 0
            && lib.get::<DeviceGet>(b"cuDeviceGet\0")?(&mut device, 0) == 0
            && attr(&mut major, 75, device) == 0
            && attr(&mut minor, 76, device) == 0
        {
            return Ok(Driver {
                version,
                sm: major * 10 + minor,
                build,
            });
        }
        Ok(Driver {
            version,
            sm: 0,
            build,
        })
    }
}
pub fn available() -> Driver {
    if !crate::runtime::CUDA_SUPPORTED {
        return Driver::default();
    }
    fn child() -> Result<Driver> {
        use std::io::Read;
        let mut child = Command::new(std::env::current_exe()?)
            .env_remove("HF_TOKEN")
            .creation_flags(0x08000000)
            .arg("--gpu-probe")
            .stdout(std::process::Stdio::piped())
            .spawn()?;
        let start = Instant::now();
        while child.try_wait()?.is_none() {
            if start.elapsed() > Duration::from_secs(8) {
                let _ = child.kill();
                let _ = child.wait();
                anyhow::bail!(crate::text::gpu_timeout());
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let mut bytes = vec![];
        child
            .stdout
            .take()
            .context(crate::text::gpu_details())?
            .read_to_end(&mut bytes)?;
        Ok(serde_json::from_slice(&bytes)?)
    }
    child().unwrap_or_default()
}
fn failure(base: &Path) -> PathBuf {
    target(base).with_file_name("gpu-failed")
}
pub fn blocked(base: &Path, d: &Driver) -> bool {
    let Ok(bytes) = fs::read(failure(base)) else {
        return false;
    };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return false;
    };
    v["build"] == d.build
        && v["driver"] == d.version
        && v["sm"] == d.sm
        && v["manifest"] == super::verify::revision()
}
pub fn record(base: &Path, d: &Driver, status: Option<i32>) -> Result<()> {
    let path = failure(base);
    if let Some(code) = status {
        let stage = Stage::new(path.parent().unwrap())?;
        let tmp = stage.0.join("failure");
        fs::write(
            &tmp,
            serde_json::to_vec(
                &serde_json::json!({"build":d.build,"driver":d.version,"sm":d.sm,"manifest":super::verify::revision(),"code":code,"time":std::time::UNIX_EPOCH.elapsed()?.as_secs()}),
            )?,
        )?;
        fs::rename(tmp, path)?;
    } else if path.try_exists()? {
        fs::remove_file(path)?;
    }
    Ok(())
}
#[derive(Debug)]
pub struct Download(pub u64);
impl std::fmt::Display for Download {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            crate::text::prepare_gpu_up_to_mb(self.0.div_ceil(1_000_000))
        )
    }
}
impl std::error::Error for Download {}
pub fn self_test(runtime: &Path, models: &Path, device: Device, cancel: &Cancel) -> Result<()> {
    self_test_size(
        runtime,
        models,
        device,
        cancel,
        crate::config::ModelSize::Standard,
    )
}
pub fn self_test_size(
    runtime: &Path,
    models: &Path,
    device: Device,
    cancel: &Cancel,
    size: crate::config::ModelSize,
) -> Result<()> {
    let mut child = Command::new(std::env::current_exe()?)
        .env_remove("HF_TOKEN")
        .creation_flags(0x08000000)
        .args([
            "--self-test",
            "--model-size",
            size.key(),
            "--device",
            if device == Device::Cuda {
                "cuda"
            } else {
                "cpu"
            },
            "--runtime",
        ])
        .arg(runtime)
        .arg("--models")
        .arg(models)
        .args(
            std::env::args_os()
                .any(|s| s == "--installer-proof")
                .then_some("--installer-proof"),
        )
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(
                status.success(),
                super::models::Failure::Test(status.code().unwrap_or(-1))
            );
            return Ok(());
        }
        if cancel.check().is_err() || start.elapsed() > Duration::from_secs(120) {
            let _ = child.kill();
            let _ = child.wait();
            cancel.check()?;
            anyhow::bail!(super::models::Failure::Test(-2));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
pub fn reuse(src: &Path, dest: &Path, m: &Member, link: bool) -> Result<bool> {
    if !http::matches(src, m.size, &m.sha) {
        return Ok(false);
    }
    directory(dest.parent().context(crate::text::invalid_path())?)?;
    if !link || fs::hard_link(src, dest).is_err() {
        let mut out = fs::File::create_new(dest)?;
        std::io::copy(&mut fs::File::open(src)?, &mut out)?;
        out.sync_all()?;
    }
    ensure!(
        http::matches(dest, m.size, &m.sha),
        crate::text::copied_file_differs()
    );
    Ok(true)
}
pub fn ready(path: &Path, m: &Manifest) -> bool {
    verify(path, &m.core) && m.wheels.iter().all(|p| verify(path, &p.members))
}
pub struct Preparation<'a> {
    pub base: &'a Path,
    pub core: &'a Path,
    pub target: &'a Path,
    pub manifest: &'a Manifest,
}
impl Preparation<'_> {
    pub async fn prepare(
        &self,
        net: &Http,
        allow_download: bool,
        progress: &mut Progress<'_>,
        test: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<()> {
        self.prepare_from(self.base, net, allow_download, progress, test)
            .await
    }
    pub async fn prepare_from(
        &self,
        source: &Path,
        net: &Http,
        allow_download: bool,
        progress: &mut Progress<'_>,
        test: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<()> {
        ensure!(crate::runtime::CUDA_SUPPORTED, crate::runtime::cpu_only());
        let parent = self.target.parent().context(crate::text::runtime_path())?;
        recover(parent, &["win-x64-gpu"])?;
        let stage = Stage::new(parent)?;
        let dir = stage.0.join("win-x64-gpu.staging");
        directory(&dir)?;
        for m in &self.manifest.core {
            net.cancel.check()?;
            ensure!(
                reuse(&self.core.join(&m.name), &dir.join(&m.to), m, true)?,
                crate::text::invalid_runtime_file(&m.name)
            );
        }
        let pending = self.target.with_extension("pending");
        directory(&pending)?;
        let cache = self.base.join(".cache/wheels");
        directory(&cache)?;
        let mut needed = 0;
        let mut sources = vec![
            pending.clone(),
            self.target.to_owned(),
            self.core.to_owned(),
        ];
        // Earlier application versions keep the same win-x64-gpu layout.
        let previous = source.join("runtime");
        let previous = if source == self.base {
            self.core
        } else {
            &previous
        };
        if previous != self.core {
            sources.push(previous.to_owned());
        }
        let entries = match fs::read_dir(previous) {
            Ok(dir) => Some(dir),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        for entry in entries.into_iter().flatten().flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir())
                && entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(|c: char| c.is_ascii_digit())
            {
                let prev = entry.path().join("win-x64-gpu");
                if prev.is_dir() && directory(&prev).is_ok() && prev != self.target {
                    sources.push(prev);
                }
            }
        }
        for pack in &self.manifest.wheels {
            let mut missing = false;
            for m in &pack.members {
                net.cancel.check()?;
                let dst = dir.join(&m.to);
                let mut found = false;
                for src in sources.iter().map(|s| s.join(&m.to)).chain(std::iter::once(
                    source.join(".venv/Lib/site-packages").join(&m.name),
                )) {
                    if reuse(&src, &dst, m, true)? {
                        found = true;
                        break;
                    }
                }
                missing |= !found;
            }
            if missing {
                let unpacked = pack.members.iter().map(|m| m.size).sum::<u64>();
                if allow_download {
                    reserve_space(&cache, pack.file.size + 2 * unpacked)?;
                    reserve_space(parent, 2 * unpacked)?;
                }
                let path = if allow_download {
                    net.fetch(&pack.file, &cache, None, false, progress).await?
                } else {
                    let path = pack.file.cached(&cache);
                    if !http::matches(&path, pack.file.size, &pack.file.sha) {
                        needed += pack.file.size;
                        continue;
                    }
                    path
                };
                unpack(&path, &dir, pack, true, false, &net.cancel)
                    .context(super::models::Failure::Invalid)?;
                for m in &pack.members {
                    let dst = pending.join(&m.to);
                    directory(dst.parent().unwrap())?;
                    if !http::matches(&dst, m.size, &m.sha) {
                        if dst.try_exists()? {
                            regular(&dst)?;
                            fs::remove_file(&dst)?;
                        }
                        ensure!(reuse(&dir.join(&m.to), &dst, m, true)?);
                    }
                }
            }
        }
        ensure!(needed == 0, Download(needed));
        ensure!(
            ready(&dir, self.manifest),
            crate::text::gpu_runtime_verification_failed()
        );
        test(&dir)?;
        net.cancel.check()?;
        ensure!(
            ready(&dir, self.manifest),
            crate::text::gpu_runtime_changed()
        );
        stage.publish(&dir, self.target)?;
        let _ = fs::remove_dir_all(pending);
        for p in &self.manifest.wheels {
            let _ = fs::remove_file(p.file.cached(&cache));
        }
        Ok(())
    }
}
pub fn prepare(
    base: &Path,
    models: &Path,
    allow_download: bool,
    cancel: Cancel,
    progress: &mut Progress<'_>,
) -> Result<PathBuf> {
    let dest = target(base);
    if ready(&dest, manifest()) {
        self_test(&dest, models, Device::Cuda, &cancel)?;
        return Ok(dest);
    }
    let job = Preparation {
        base,
        core: &base.join("runtime"),
        target: &dest,
        manifest: manifest(),
    };
    http::run(async {
        job.prepare(
            &Http::new(60, cancel.clone())?,
            allow_download,
            progress,
            |rt| self_test(rt, models, Device::Cuda, &cancel),
        )
        .await
    })?;
    Ok(dest)
}

pub(crate) fn schedule_prune(base: PathBuf) {
    let _ = std::thread::Builder::new()
        .name("runtime-cleanup".into())
        .spawn(move || {
            use windows_sys::Win32::System::Threading::*;
            unsafe {
                SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
            }
            let _ = prune(&base);
        });
}

/// Only remove managed GPU trees strictly older than the working version.
/// Never touch a sibling prerelease of the same version or a downgrade target.
pub(crate) fn prune(base: &Path) -> Result<()> {
    let root = base.join("runtime");
    let active = target(base);
    directory(&root)?;
    regular(&active.with_file_name("dictation-ok"))?;
    let Some(current) = super::release::parse(env!("CARGO_PKG_VERSION").split('-').next().unwrap())
    else {
        return Ok(());
    };
    for entry in fs::read_dir(root)?.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let (v, pre) = name.split_once('-').unwrap_or((name, ""));
        if !v.starts_with(|c: char| c.is_ascii_digit())
            || !pre
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-')
            || !super::release::parse(v).is_some_and(|n| n < current)
        {
            continue;
        }
        let old = entry.path().join("win-x64-gpu");
        if old.is_dir()
            && directory(&old).is_ok()
            && regular(&old.join("onnxruntime.dll")).is_ok()
            && regular(&old.join("onnxruntime_providers_cuda.dll")).is_ok()
        {
            // remove_dir_all does not follow child symlinks or junctions.
            if fs::remove_dir_all(old).is_ok() {
                // Preserve unrelated files and per-version state.
                let _ = fs::remove_dir(entry.path());
            }
        }
    }
    Ok(())
}

#[test]
fn prune_after_success_only() -> Result<()> {
    let root = std::env::temp_dir();
    let stage = Stage::new(&root)?;
    let base = &stage.0;
    for v in [
        "1.2.3",
        "1.2.4",
        "9.9.9",
        "other",
        env!("CARGO_PKG_VERSION"),
    ] {
        let dir = base.join("runtime").join(v).join("win-x64-gpu");
        directory(&dir)?;
        for name in ["onnxruntime.dll", "onnxruntime_providers_cuda.dll"] {
            fs::write(dir.join(name), [])?;
        }
    }
    fs::write(base.join("runtime/1.2.4/keep"), [])?;
    assert!(prune(base).is_err());
    let old = base.join("runtime/1.2.3/win-x64-gpu");
    assert!(old.exists());
    fs::write(target(base).with_file_name("dictation-ok"), [])?;
    prune(base)?;
    assert!(!old.parent().unwrap().exists());
    assert!(base.join("runtime/1.2.4/keep").is_file());
    assert!(!base.join("runtime/1.2.4/win-x64-gpu").exists());
    assert!(target(base).exists());
    // A CPU-only installation has the success marker but no active GPU tree.
    fs::remove_dir_all(target(base))?;
    directory(&old)?;
    for file in ["onnxruntime.dll", "onnxruntime_providers_cuda.dll"] {
        fs::write(old.join(file), [])?;
    }
    prune(base)?;
    assert!(!old.parent().unwrap().exists());
    for v in ["9.9.9", "other"] {
        assert!(base.join("runtime").join(v).join("win-x64-gpu").exists());
    }
    Ok(())
}
