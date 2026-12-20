use super::*;
use crate::config::ModelSize;
use crate::{
    runtime::Device,
    update::{
        archive::{self, manifest},
        gpu,
        http::{self, Cancel, Http, Progress},
        models::{self, Fetch},
        verify::Cache,
    },
};
use std::path::PathBuf;
pub(super) const RETRY: &str = "GPU 준비 안 됨 · 다시 시도";
fn offer(d: Device) -> String {
    offer_for(d, ModelSize::Standard, true)
}
pub(super) fn offer_for(d: Device, size: ModelSize, runtime: bool) -> String {
    if size != ModelSize::Standard {
        return format!(
            "{} · {} MB 받기",
            size.label(),
            models::pack_for(d, size).file.size.div_ceil(1_000_000)
        );
    }

    let bytes = models::pack(d).file.size
        + if d == Device::Cuda && runtime {
            manifest().wheels.iter().map(|p| p.file.size).sum()
        } else {
            0u64
        };
    format!(
        "{} 모델{} · 최대 {} MB 받기",
        if d == Device::Cuda { "GPU" } else { "CPU" },
        if d == Device::Cuda && runtime {
            "·런타임"
        } else {
            ""
        },
        bytes.div_ceil(1_000_000)
    )
}
fn download(
    base: &Path,
    models: &Path,
    device: Device,
    size: ModelSize,
    cancel: Cancel,
    progress: &mut Progress<'_>,
) -> Result<()> {
    let request = Fetch {
        models,
        runtime: &base.join("runtime"),
        device,
        size,
        private: None,
    };
    http::run(async { request.download(&Http::new(60, cancel)?, progress).await })
}
#[derive(Default)]
pub(crate) struct Plan {
    pub size: ModelSize,
    pub library: PathBuf,
    pub target_id: Option<String>,
    pub(super) import_checks: Vec<crate::update::verify::ImportCheck>,
    pub active_id: Option<String>,
    pub pending: Option<ModelSize>,
    pub confirmed_device: Option<Device>,
    pub previous_saved: Option<(ModelSize, Option<String>)>,
    preferred: Option<String>,
    pub upgrade: bool,
    pub driver: Option<gpu::Driver>,
    pub using_gpu: bool,
    pub recovery: bool,
    pub cpu: bool,
    pub consent: bool,
    pub managed: bool,
    pub auto: bool,
    pub label: String,
    pub cancel: Option<Cancel>,
    pub(super) worker: Option<std::thread::JoinHandle<()>>,
    pub quitting: bool,
}
impl Drop for Plan {
    fn drop(&mut self) {
        if let Some(c) = &self.cancel {
            c.stop();
        }
        if let Some(t) = self.worker.take() {
            let _ = t.join();
        }
    }
}
impl Plan {
    pub fn startup(c: &mut Cli, base: &Path, bus: &Bus, stop: &Cancel) -> Result<Self> {
        let preferred = c.device.clone();
        let library = c.models.clone();
        c.models = crate::catalog::root(&library, c.custom_model.as_deref());
        let conflict = c
            .custom_model
            .as_ref()
            .and_then(|_| crate::catalog::select_device(&mut c.device, &c.models).err());
        if conflict.is_none() && (c.model.is_some() || c.runtime.is_some()) {
            if let Some(message) = crate::console::custom_runtime(c, base)? {
                bus.post(UiEvent::Warning(message.into()));
            }
            return Ok(Self::default());
        }
        let mut plan = Self {
            library,
            active_id: c.custom_model.clone(),
            target_id: None,
            import_checks: Vec::new(),
            size: c.size(),
            pending: None,
            confirmed_device: None,
            previous_saved: None,
            preferred,
            managed: true,
            upgrade: false,
            driver: None,
            using_gpu: false,
            recovery: false,
            cpu: false,
            consent: false,
            auto: false,
            label: String::new(),
            cancel: None,
            worker: None,
            quitting: false,
        };
        if let Some(error) = conflict {
            plan.label = error.to_string();
            plan.cpu = c.device.as_deref() != Some("cuda");
            plan.recovery = true;
            return Ok(plan);
        }
        if plan.size != ModelSize::Standard {
            c.device = Some("cpu".into());
            plan.cpu = true;
            let pack = models::pack_for(Device::Cpu, plan.size);
            archive::recover(&c.models, &[&pack.file.id])?;
            let root = base.join("runtime");
            let mut cache = Cache::load(&root);
            if !cache.verify(&c.models.join(&pack.file.id), &pack.members) {
                plan.recovery = true;
                plan.consent = true;
                plan.label = offer_for(Device::Cpu, plan.size, false);
            }
            let _ = cache.save(&root);
            return Ok(plan);
        }
        let rt = gpu::target(base);
        let root = rt.parent().unwrap();
        if crate::runtime::CUDA_SUPPORTED {
            archive::recover(root, &["win-x64-gpu"])?;
        }
        archive::recover(
            &c.models,
            if crate::runtime::CUDA_SUPPORTED {
                &["gpu_int8", "int8"]
            } else {
                &["int8"]
            },
        )?;
        let mut cache = Cache::load(root);
        let mut check = |d: Device| {
            let dir = c.models.join(d.folder());
            if models::custom(&dir) {
                return models::valid(&c.models, d);
            }
            cache.verify(&dir, &models::pack(d).members)
        };
        let cpu_present = check(Device::Cpu);
        let want_gpu =
            crate::runtime::CUDA_SUPPORTED && !matches!(c.device.as_deref(), Some("cpu" | "dml"));
        let gpu_current = want_gpu && check(Device::Cuda);
        let legacy = want_gpu
            && !gpu_current
            && !models::custom(&c.models.join("gpu_int8"))
            && manifest().legacy.iter().any(|p| {
                p.file.id == "gpu_int8" && cache.verify(&c.models.join("gpu_int8"), &p.members)
            });
        let core = base.join("runtime");
        let cpu = cpu_present
            && (!models::custom(&c.models.join("int8"))
                || cache
                    .tested(&core, &c.models, Device::Cpu, 0, || {
                        gpu::self_test(&core, &c.models, Device::Cpu, stop)
                    })
                    .is_ok());
        stop.check()?;
        if want_gpu {
            bus.post(UiEvent::Provisioning("GPU 확인 중".into()));
            let driver = cache.driver();
            plan.driver = Some(driver.clone());
            if gpu::blocked(base, &driver) {
                plan.label = RETRY.into();
            } else if let Err(e) = driver.check() {
                plan.label = e.to_string();
            } else if gpu_current || legacy {
                let ready = cache.gpu_ready(&rt, manifest());
                if ready {
                    let result = if !cpu || models::custom(&c.models.join("gpu_int8")) {
                        cache.tested(
                            &rt,
                            &c.models,
                            Device::Cuda,
                            driver.build.max(driver.version as u64),
                            || gpu::self_test(&rt, &c.models, Device::Cuda, stop),
                        )
                    } else {
                        Ok(())
                    };
                    match result {
                        Ok(()) => {
                            c.runtime = Some(rt.clone());
                            plan.using_gpu = true;
                            if legacy {
                                plan.label = "이전 모델 사용 중 · 새 모델 받기 (496 MB)".into();
                                plan.upgrade = true;
                            }
                        }
                        Err(e) => {
                            stop.check()?;
                            gpu::record(base, &driver, Some(models::status(&e, 6)))?;
                            plan.label = RETRY.into();
                        }
                    }
                } else if cpu {
                    plan.auto = true;
                } else {
                    match gpu::prepare(base, &c.models, false, stop.clone(), &mut |_, _, _, _| {}) {
                        Ok(path) => {
                            c.runtime = Some(path);
                            plan.using_gpu = true;
                        }
                        Err(e) if e.is::<gpu::Download>() => {
                            plan.label = e.to_string();
                            plan.consent = true;
                        }
                        Err(e) => {
                            stop.check()?;
                            gpu::record(base, &driver, Some(models::status(&e, 6)))?;
                            plan.label = RETRY.into();
                        }
                    }
                }
            } else if models::custom(&c.models.join("gpu_int8")) {
                plan.label = "사용자 GPU 모델 복구 필요".into();
            } else {
                plan.label = offer(Device::Cuda);
                plan.consent = true;
            }
        }
        if !want_gpu
            && crate::runtime::CUDA_SUPPORTED
            && c.custom_model.is_some()
            && models::valid(&c.models, Device::Cuda)
        {
            plan.driver = Some(cache.driver());
        }
        if cache.save(root).is_err() {
            bus.post(UiEvent::Warning(
                "모델 검증 기록을 저장하지 못했습니다.".into(),
            ));
        }
        if !plan.using_gpu {
            c.device = Some("cpu".into());
            if !cpu {
                plan.recovery = true;
                if !plan.consent || !want_gpu {
                    if !plan.label.is_empty() {
                        bus.post(UiEvent::Warning(plan.label.clone()));
                    }
                    plan.cpu = true;
                    plan.consent = true;
                    plan.label = if models::custom(&c.models.join("int8")) {
                        "사용자 모델을 원래 저장소에서 복구하세요".into()
                    } else {
                        offer(Device::Cpu)
                    };
                }
            }
        }
        if c.custom_model.is_some() {
            if !gpu_current && cpu && !models::valid(&c.models, Device::Cuda) {
                plan.label.clear();
                plan.consent = false;
            }
            if plan.recovery && (plan.cpu || !gpu_current) {
                plan.label.clear();
                plan.consent = false;
            }
        }
        Ok(plan)
    }
    pub fn begin(&mut self, base: PathBuf, bus: Bus, device: Device, button: bool) {
        if self.cancel.is_some() || self.quitting {
            return;
        }
        let token = Cancel::default();
        self.cancel = Some(token.clone());
        let custom = if self.pending.is_some() {
            self.target_id.as_deref()
        } else {
            self.active_id.as_deref()
        };
        let models = crate::catalog::root(&self.library, custom);
        let personal = custom.is_some();
        let size = self.pending.unwrap_or(self.size);
        let upgrade = self.pending.is_none() && button && self.upgrade;
        let switching = self.pending.is_some();
        let mut preferred = self.preferred.clone();
        let checks = std::mem::take(&mut self.import_checks);
        let confirmed = self.confirmed_device.take();
        let consent = button
            && if switching {
                confirmed.is_some()
            } else {
                self.consent || upgrade
            };
        if self.pending.is_none() {
            self.consent = false;
            self.cpu = device == Device::Cpu;
        }
        self.worker = Some(std::thread::spawn(move || {
            let mut last = String::new();
            let mut progress = |id: &str, n: u64, total: u64, _| {
                let pct = format!(
                    "{} {}% · 취소",
                    if id.ends_with(".whl") {
                        "GPU 라이브러리"
                    } else {
                        "모델"
                    },
                    n * 100 / total
                );
                if last != pct {
                    bus.post(UiEvent::Provisioning(pct.clone()));
                    last = pct;
                }
            };
            if personal
                && switching
                && let Err(e) = crate::catalog::select_device(&mut preferred, &models)
            {
                bus.post(UiEvent::Prepared(device, Err(e)));
                return;
            }
            let device = if switching {
                confirmed
                    .unwrap_or_else(|| switch_device(size, preferred.as_deref(), &models, &base))
            } else {
                device
            };
            let driver = (device == Device::Cuda).then(gpu::available);
            let r = (|| -> Result<()> {
                if let Some(d) = &driver {
                    d.check()?;
                }
                if upgrade || !models::valid_for(&models, device, size) {
                    ensure!(!personal, "해당 장치용 내 모델이 없습니다");
                    ensure!(
                        size != ModelSize::Standard
                            || !models::custom(&models.join(device.folder())),
                        "사용자 모델은 원래 저장소에서 복구하세요"
                    );
                    if !consent {
                        anyhow::bail!(Offer(offer_for(
                            device,
                            size,
                            device == Device::Cuda && !gpu::ready(&gpu::target(&base), manifest())
                        )))
                    }
                    download(&base, &models, device, size, token.clone(), &mut progress)?;
                } else if personal
                    && switching
                    && checks
                        .iter()
                        .any(|check| check.matches(&base, &models, device))
                {
                    return token.check();
                } else if device == Device::Cuda {
                    gpu::prepare(&base, &models, consent, token.clone(), &mut progress)?;
                } else {
                    gpu::self_test_size(&base.join("runtime"), &models, device, &token, size)?;
                }
                token.check()
            })();
            if let Some(d) = driver
                && token.check().is_ok()
                && !r
                    .as_ref()
                    .is_err_and(|e| e.is::<gpu::Download>() || e.is::<Offer>())
                && let Err(e) =
                    gpu::record(&base, &d, r.as_ref().err().map(|e| models::status(e, 6)))
            {
                bus.post(UiEvent::Warning(e.to_string()));
            }
            bus.post(UiEvent::Prepared(device, r))
        }));
    }
}

#[derive(Debug)]
pub struct Offer(String);
impl std::fmt::Display for Offer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Offer {}

fn switch_device(size: ModelSize, preferred: Option<&str>, models: &Path, base: &Path) -> Device {
    preferred_device(size, preferred, || {
        if !models::valid(models, Device::Cuda) {
            return false;
        }
        let driver = gpu::available();
        driver.check().is_ok() && !gpu::blocked(base, &driver)
    })
}
fn preferred_device(
    size: ModelSize,
    preferred: Option<&str>,
    auto_gpu: impl FnOnce() -> bool,
) -> Device {
    if size != ModelSize::Standard
        || !crate::runtime::CUDA_SUPPORTED
        || matches!(preferred, Some("cpu" | "dml"))
    {
        return Device::Cpu;
    }
    if preferred == Some("cuda") || auto_gpu() {
        Device::Cuda
    } else {
        Device::Cpu
    }
}
#[test]
fn gpu_installation_returns_to_standard() {
    assert_eq!(
        preferred_device(ModelSize::Standard, None, || true),
        if crate::runtime::CUDA_SUPPORTED {
            Device::Cuda
        } else {
            Device::Cpu
        }
    );
    assert_eq!(
        preferred_device(ModelSize::Standard, None, || false),
        Device::Cpu
    );
    assert_eq!(
        preferred_device(ModelSize::Tiny, Some("cuda"), || unreachable!()),
        Device::Cpu
    );
}
#[test]
fn missing_small_model_is_cpu_recovery() -> Result<()> {
    let tmp = archive::Stage::new(&std::env::temp_dir())?;
    let bus = Bus {
        hwnd: 0,
        tx: unbounded().0,
    };
    for (name, mb) in [("tiny", "102 MB"), ("light", "294 MB")] {
        let mut c = Cli::parse(
            [
                "--model-size".into(),
                name.into(),
                "--device".into(),
                "cuda".into(),
            ],
            &tmp.0,
        )?;
        let plan = Plan::startup(&mut c, &tmp.0, &bus, &Cancel::default())?;
        assert!(plan.cpu && plan.recovery && plan.consent && plan.label.contains(mb));
        assert_eq!(
            switch_device(plan.size, Some("cuda"), &c.models, &tmp.0),
            Device::Cpu
        );
        assert_eq!(
            switch_device(ModelSize::Standard, Some("cpu"), &c.models, &tmp.0),
            Device::Cpu
        );
        if crate::runtime::CUDA_SUPPORTED {
            assert_eq!(
                switch_device(
                    ModelSize::Standard,
                    plan.preferred.as_deref(),
                    &c.models,
                    &tmp.0
                ),
                Device::Cuda
            );
        }
    }
    Ok(())
}

#[test]
fn explicit_personal_device_conflict() -> Result<()> {
    let tmp = archive::Stage::new(&std::env::temp_dir())?;
    let bus = Bus {
        hwnd: 0,
        tx: unbounded().0,
    };
    for (requested, pack) in [("cpu", "gpu_int8"), ("cuda", "int8")] {
        let mut c = Cli::parse(["--device".into(), requested.into()], &tmp.0)?;
        c.custom_model = Some("m1".into());
        let root = c.models.join("custom/m1");
        let p = root.join(pack);
        std::fs::create_dir_all(&p)?;
        for file in [
            "encoder.onnx",
            "decoder.onnx",
            "mel_filters.npy",
            "vocab.json",
            "SOURCE.txt",
        ] {
            std::fs::write(p.join(file), "x")?;
        }
        let mut auto = None;
        let choice = crate::catalog::select_device(&mut auto, &root);
        if pack == "gpu_int8" && !crate::runtime::CUDA_SUPPORTED {
            assert!(choice.is_err());
        } else {
            choice?;
            assert_eq!(
                auto.as_deref(),
                Some(if requested == "cpu" { "cuda" } else { "cpu" })
            );
        }
        let error = crate::catalog::select_device(&mut c.device, &root).unwrap_err();
        assert!(error.to_string().contains(requested));
        let plan = Plan::startup(&mut c, &tmp.0, &bus, &Cancel::default())?;
        assert!(plan.recovery && !plan.consent && plan.label.contains("자동 실행"));
        assert_eq!(plan.label, error.to_string());
        assert_eq!(c.device.as_deref(), Some(requested));
        std::fs::remove_dir_all(p)?;
    }
    Ok(())
}
