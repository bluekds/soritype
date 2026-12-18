use super::*;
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
    let bytes = models::pack(d).file.size
        + if d == Device::Cuda {
            manifest().wheels.iter().map(|p| p.file.size).sum()
        } else {
            0u64
        };
    format!(
        "{} 모델{} · 최대 {} MB 받기",
        if d == Device::Cuda { "GPU" } else { "CPU" },
        if d == Device::Cuda { "·런타임" } else { "" },
        bytes.div_ceil(1_000_000)
    )
}
fn download(
    base: &Path,
    models: &Path,
    device: Device,
    cancel: Cancel,
    progress: &mut Progress<'_>,
) -> Result<()> {
    let request = Fetch {
        models,
        runtime: &base.join("runtime"),
        device,
        private: None,
    };
    http::run(async { request.download(&Http::new(60, cancel)?, progress).await })
}
#[derive(Default)]
pub(crate) struct Plan {
    pub upgrade: bool,
    pub driver: Option<gpu::Driver>,
    pub using_gpu: bool,
    pub recovery: bool,
    pub cpu: bool,
    pub consent: bool,
    pub managed: bool,
    pub auto: bool,
    pub label: String,
    pub models: PathBuf,
    pub cancel: Option<Cancel>,
    worker: Option<std::thread::JoinHandle<()>>,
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
        if c.model.is_some() || c.runtime.is_some() {
            crate::console::custom_runtime(c, base)?;
            return Ok(Self::default());
        }
        let mut plan = Self {
            managed: true,
            models: c.models.clone(),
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
                let ready = cache.verify(&rt, &manifest().core)
                    && manifest()
                        .wheels
                        .iter()
                        .all(|p| cache.verify(&rt, &p.members));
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
        Ok(plan)
    }
    pub fn begin(&mut self, base: PathBuf, bus: Bus, device: Device, button: bool) {
        if self.cancel.is_some() || self.quitting {
            return;
        }
        let token = Cancel::default();
        self.cancel = Some(token.clone());
        let models = self.models.clone();
        let upgrade = button && self.upgrade;
        let consent = button && (self.consent || upgrade);
        self.consent = false;
        self.cpu = device == Device::Cpu;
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
            let driver = (device == Device::Cuda).then(gpu::available);
            let r = (|| -> Result<()> {
                if let Some(d) = &driver {
                    d.check()?;
                }
                if upgrade || !models::valid(&models, device) {
                    ensure!(
                        !models::custom(&models.join(device.folder())),
                        "사용자 모델은 원래 저장소에서 복구하세요"
                    );
                    if !consent {
                        anyhow::bail!(Offer(offer(device)))
                    }
                    download(&base, &models, device, token.clone(), &mut progress)?;
                } else if device == Device::Cuda {
                    gpu::prepare(&base, &models, consent, token.clone(), &mut progress)?;
                } else {
                    gpu::self_test(&base.join("runtime"), &models, device, &token)?;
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
