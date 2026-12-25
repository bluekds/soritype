use anyhow::{Result, ensure};
use ort::{environment::Environment, logging::LogLevel};
use std::{
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::OnceLock,
};
use windows_sys::Win32::System::LibraryLoader::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Device {
    Cpu,
    Cuda,
}
pub const CUDA_SUPPORTED: bool = cfg!(target_arch = "x86_64");
pub fn cpu_only() -> &'static str {
    crate::text::arm_supports_cpu_only_use_device()
}
impl Device {
    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "cpu" => Ok(Self::Cpu),
            "cuda" if CUDA_SUPPORTED => Ok(Self::Cuda),
            "cuda" => anyhow::bail!(cpu_only()),
            _ => anyhow::bail!("expected cpu or cuda"),
        }
    }
    pub fn folder(self) -> &'static str {
        match self {
            Self::Cpu => "int8",
            Self::Cuda => "gpu_int8",
        }
    }
}

pub fn secure_search() -> Result<()> {
    // SAFETY: process-wide, no borrowed state. Exclude CWD and PATH.
    if unsafe {
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_USER_DIRS)
    } == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

// ORT and its delay-loaded providers are process-global. Never mix installations.
pub fn register(dir: &Path) -> Result<PathBuf> {
    secure_search()?;
    static ROOT: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    let dir = dir.canonicalize()?;
    ensure!(dir.is_dir(), "not a runtime directory");
    let registered = ROOT
        .get_or_init(|| {
            let name: Vec<_> = dir.as_os_str().encode_wide().chain([0]).collect();
            // SAFETY: name is terminated, registration lives until process exit.
            unsafe {
                if AddDllDirectory(name.as_ptr()).is_null() {
                    return Err(std::io::Error::last_os_error().to_string());
                }
            }
            Ok(dir.clone())
        })
        .as_ref()
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    ensure!(registered == &dir, "runtime already selected");
    Ok(dir)
}

pub fn load(dir: &Path, device: Device) -> Result<Environment> {
    load_threads(dir, device, 0)
}
pub(crate) fn load_threads(dir: &Path, device: Device, threads: usize) -> Result<Environment> {
    let dir = dir.canonicalize()?;
    ensure!(CUDA_SUPPORTED || device == Device::Cpu, cpu_only());
    for name in [
        "onnxruntime.dll",
        "onnxruntime_providers_shared.dll",
        "msvcp140.dll",
        "msvcp140_1.dll",
        "vcruntime140.dll",
        #[cfg(target_arch = "x86_64")]
        "vcruntime140_1.dll",
    ] {
        ensure!(dir.join(name).is_file(), "missing {name}");
    }
    if device == Device::Cuda {
        for name in [
            "onnxruntime_providers_cuda",
            "cublas64_13",
            "cublasLt64_13",
            "cudart64_13",
            "cudnn64_9",
            "cudnn_adv64_9",
            "cudnn_cnn64_9",
            "cudnn_engines_precompiled64_9",
            "cudnn_engines_runtime_compiled64_9",
            "cudnn_engines_tensor_ir64_9",
            "cudnn_ext64_9",
            "cudnn_graph64_9",
            "cudnn_heuristic64_9",
            "cudnn_ops64_9",
        ] {
            ensure!(dir.join(format!("{name}.dll")).is_file(), "missing {name}");
        }
    }
    let dir = register(&dir)?;
    let mut builder = ort::init_from(dir.join("onnxruntime.dll"))?.with_telemetry(false);
    if device == Device::Cuda {
        builder = builder.with_global_thread_pool(
            ort::environment::GlobalThreadPoolOptions::default()
                .with_intra_threads(if threads == 0 { 4 } else { threads.min(4) })?
                .with_inter_threads(1)?
                .with_spin_control(false)?,
        );
    }
    let env = builder.build()?;
    env.set_log_level(LogLevel::Error);
    Ok(env)
}
