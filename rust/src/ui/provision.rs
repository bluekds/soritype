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
pub(super) fn offer_for(d: Device, size: ModelSize, runtime: bool) -> String {
    if size != ModelSize::Standard {
        return crate::text::download_mb(
            size.label(),
            models::pack_for(d, size).file.size.div_ceil(1_000_000),
        );
    }

    let bytes = models::pack(d).file.size
        + if d == Device::Cuda && runtime {
            manifest().wheels.iter().map(|p| p.file.size).sum()
        } else {
            0u64
        };
    crate::text::model_up_to_mb(
        if d == Device::Cuda { "GPU" } else { "CPU" },
        if d == Device::Cuda && runtime {
            crate::text::runtime()
        } else {
            ""
        },
        bytes.div_ceil(1_000_000),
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
    initial_offer: Option<Offer>,
    pub current_offer: Option<Offer>,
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
    fn set_offer(&mut self, offer: Offer) {
        self.initial_offer = Some(offer);
        self.label = offer.to_string()
    }
    // Preserve the exact download and consent state when the UI language changes.
    pub fn switch_language(&mut self, m: &mut SettingsModel) {
        if !m.values.language.korean()
            && m.selection == Some(ModelSize::Tiny)
            && m.discard_selection(&self.label)
        {
            self.pending = None;
            self.confirmed_device = None;
        }
        let original = m.gpu_task == self.label;
        let offer = self.initial_offer.filter(|o| o.to_string() == self.label);
        let current = self.current_offer.filter(|o| o.to_string() == m.gpu_task);
        let driver_error = || {
            self.driver
                .as_ref()
                .and_then(|d| d.check().err())
                .map(|e| e.to_string())
        };
        let driver = driver_error().as_ref() == Some(&self.label);
        crate::text::set(m.values.language);
        self.label = if let Some(o) = offer {
            o.to_string()
        } else if driver {
            driver_error().unwrap()
        } else {
            crate::text::cached(&self.label).into()
        };
        if original {
            m.gpu_task.clone_from(&self.label)
        } else if let Some(o) = current {
            m.gpu_task = o.to_string()
        } else if let Some(size) = m.selection {
            m.select_size(size, &self.label)
        } else {
            m.gpu_task = crate::text::cached(&m.gpu_task).into()
        }
    }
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
            initial_offer: None,
            current_offer: None,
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
                plan.set_offer(Offer::Model(Device::Cpu, plan.size, false));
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
            bus.post(UiEvent::Provisioning(crate::text::checking_gpu().into()));
            let driver = cache.driver();
            plan.driver = Some(driver.clone());
            if gpu::blocked(base, &driver) {
                plan.label = crate::text::gpu_unavailable_retry().into();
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
                                plan.label =
                                    crate::text::older_model_download_new_model_mb().into();
                                plan.upgrade = true;
                            }
                        }
                        Err(e) => {
                            stop.check()?;
                            gpu::record(base, &driver, Some(models::status(&e, 6)))?;
                            plan.label = crate::text::gpu_unavailable_retry().into();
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
                            plan.set_offer(Offer::from_error(&e).unwrap());
                            plan.consent = true;
                        }
                        Err(e) => {
                            stop.check()?;
                            gpu::record(base, &driver, Some(models::status(&e, 6)))?;
                            plan.label = crate::text::gpu_unavailable_retry().into();
                        }
                    }
                }
            } else if models::custom(&c.models.join("gpu_int8")) {
                plan.label = crate::text::restore_your_gpu_model().into();
            } else {
                plan.set_offer(Offer::Model(Device::Cuda, ModelSize::Standard, true));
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
                crate::text::cannot_save_model_verification().into(),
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
                        crate::text::restore_the_model_from_its_original().into()
                    } else {
                        let offer = Offer::Model(Device::Cpu, ModelSize::Standard, true);
                        plan.initial_offer = Some(offer);
                        offer.to_string()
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
                let pct = crate::text::download_progress(
                    if id.ends_with(".whl") {
                        crate::text::gpu_libraries()
                    } else {
                        crate::text::models()
                    },
                    n * 100 / total,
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
                    ensure!(!personal, crate::text::no_custom_model_for_this_device());
                    ensure!(
                        size != ModelSize::Standard
                            || !models::custom(&models.join(device.folder())),
                        crate::text::restore_your_model_from_its_original()
                    );
                    if !consent {
                        anyhow::bail!(Offer::Model(
                            device,
                            size,
                            device == Device::Cuda && !gpu::ready(&gpu::target(&base), manifest())
                        ))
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

#[derive(Debug, Clone, Copy)]
pub enum Offer {
    Model(Device, ModelSize, bool),
    Libraries(u64),
}
impl Offer {
    pub fn from_error(e: &anyhow::Error) -> Option<Self> {
        e.downcast_ref::<Self>().copied().or_else(|| {
            e.downcast_ref::<gpu::Download>()
                .map(|d| Self::Libraries(d.0))
        })
    }
}
impl std::fmt::Display for Offer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::Model(device, size, runtime) => f.write_str(&offer_for(device, size, runtime)),
            Self::Libraries(bytes) => gpu::Download(bytes).fmt(f),
        }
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
        assert!(
            plan.recovery && !plan.consent && plan.label.contains(crate::text::start_at_login())
        );
        assert_eq!(plan.label, error.to_string());
        assert_eq!(c.device.as_deref(), Some(requested));
        std::fs::remove_dir_all(p)?;
    }
    Ok(())
}
