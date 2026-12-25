use super::{
    http::{self, Cancel, Http},
    install,
    release::{self, Release},
};
use crate::{
    config::Settings,
    ui::{
        Bus, UiEvent,
        model::{UpdateState as Phase, VERSION},
    },
};
use anyhow::{Context, Result};
use crossbeam_channel::{RecvTimeoutError, Sender};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}
pub(crate) fn when(t: f64) -> Option<String> {
    use windows_sys::Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        Storage::FileSystem::FileTimeToLocalFileTime,
        System::Time::FileTimeToSystemTime,
    };
    if !(1.0..253402300800.).contains(&t) {
        return None;
    }
    let n = (t * 1e7) as u64 + 116444736000000000;
    let ft = FILETIME {
        dwLowDateTime: n as _,
        dwHighDateTime: (n >> 32) as _,
    };
    let mut local = FILETIME::default();
    let mut s = SYSTEMTIME::default();
    unsafe {
        if FileTimeToLocalFileTime(&ft, &mut local) == 0
            || FileTimeToSystemTime(&local, &mut s) == 0
        {
            return None;
        }
    }
    Some(crate::text::last_check_time(
        s.wMonth, s.wDay, s.wHour, s.wMinute,
    ))
}
pub fn current() -> &'static str {
    VERSION.split('-').next().unwrap()
}
pub async fn latest(http: &Http, url: &str, version: &str) -> Result<Option<Release>> {
    let b = http
        .small(url, None, Duration::from_secs(60))
        .await
        .map_err(|e| {
            if e.is::<reqwest::Error>() {
                anyhow::anyhow!(crate::text::check_your_internet_connection())
            } else {
                e
            }
        })?
        .context(crate::text::no_release_list())?;
    release::select(&b, version)
}
// Keep the original chain and localize only app messages when drawing the tab.
#[derive(Clone, Debug)]
pub struct UpdateError {
    source: Arc<anyhow::Error>,
    details: bool,
}
impl UpdateError {
    pub(crate) fn new(source: anyhow::Error, details: bool) -> Self {
        Self {
            source: Arc::new(source),
            details,
        }
    }
}
impl From<&str> for UpdateError {
    fn from(s: &str) -> Self {
        Self::new(anyhow::Error::msg(s.to_owned()), false)
    }
}
impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, cause) in self.source.chain().enumerate() {
            if i > 0 {
                if !self.details {
                    break;
                }
                f.write_str(": ")?;
            }
            f.write_str(crate::text::cached(&cause.to_string()))?;
        }
        Ok(())
    }
}
#[derive(Clone)]
pub struct State {
    pub installed: bool,
    pub phase: Phase,
    pub info: Option<Release>,
    pub enabled: bool,
    pub checked: f64,
    pub notified: String,
}
impl State {
    pub fn new(s: &Settings, installed: bool) -> Self {
        Self {
            installed,
            phase: Phase::Idle(s.update_checked),
            info: None,
            enabled: s.update_check,
            checked: s.update_checked,
            notified: s.update_notified.clone(),
        }
    }
    pub fn busy(&self) -> bool {
        matches!(
            self.phase,
            Phase::Checking | Phase::Downloading(_) | Phase::Installing
        )
    }
    pub fn due(&self, now: f64) -> bool {
        self.enabled
            && (!(0.0..86400.).contains(&(now - self.checked))
                || self.info.is_none()
                    && release::parse(&self.notified) > release::parse(current()))
    }
    pub fn check(&mut self, manual: bool, now: f64) -> Option<Phase> {
        if self.busy() || !manual && !self.due(now) {
            return None;
        }
        Some(std::mem::replace(&mut self.phase, Phase::Checking))
    }
    pub fn begin_install(&mut self) -> bool {
        if !self.installed || self.info.is_none() || !matches!(self.phase, Phase::Available(_)) {
            return false;
        }
        self.phase = Phase::Downloading(0);
        true
    }
    pub fn finish(
        &mut self,
        result: Result<Option<Release>>,
        before: Phase,
        manual: bool,
        now: f64,
    ) -> Option<String> {
        match result {
            Err(e) => {
                self.phase = if self.info.is_some() {
                    Phase::Available(Some(UpdateError::new(e, false)))
                } else if manual {
                    Phase::Failed(UpdateError::new(e, false))
                } else {
                    before
                }
            }
            Ok(info) => {
                self.checked = now;
                self.info = info;
                if let Some(i) = &self.info {
                    self.phase = Phase::Available(None);
                    if self.notified != i.version {
                        self.notified.clone_from(&i.version);
                        if !manual && self.enabled {
                            return Some(i.version.clone());
                        }
                    }
                } else {
                    self.phase = Phase::Latest(now);
                }
            }
        }
        None
    }
}
enum Job {
    Check(bool, Phase),
    Install,
    Wake,
    Stop,
}
pub(crate) struct Updater {
    state: Arc<Mutex<State>>,
    tx: Sender<Job>,
    cancel: Cancel,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Drop for Updater {
    fn drop(&mut self) {
        self.cancel.stop();
        let _ = self.tx.send(Job::Stop);
        if let Some(t) = self.worker.take() {
            let _ = t.join();
        }
    }
}
impl Updater {
    pub fn enabled(&self, on: bool) {
        self.state.lock().unwrap().enabled = on;
        if on {
            let _ = self.tx.send(Job::Wake);
        }
    }
    pub fn check(&self) {
        if let Some(old) = self.state.lock().unwrap().check(true, now()) {
            let _ = self.tx.send(Job::Check(true, old));
        }
    }
    pub fn install(&self) {
        if self.state.lock().unwrap().begin_install() {
            let _ = self.tx.send(Job::Install);
        }
    }
    pub fn start(s: State, base: PathBuf, path: PathBuf, bus: Bus) -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        let shared = Arc::new(Mutex::new(s));
        let cancel = Cancel::default();
        let mut handle = Self {
            worker: None,
            state: shared.clone(),
            tx,
            cancel: cancel.clone(),
        };
        handle.worker = Some(std::thread::spawn(move || {
            let folder = base.join(".cache/update");
            let mut next = Instant::now() + Duration::from_secs(60);
            let mut first = true;
            let post = |s: &State| bus.post(UiEvent::Update(s.clone()));
            loop {
                let job = match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
                    Ok(Job::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                    Ok(Job::Wake) | Err(RecvTimeoutError::Timeout) => {
                        next = Instant::now() + Duration::from_secs(3600);
                        let mut s = shared.lock().unwrap();
                        if first && !s.busy() {
                            install::clean(&folder);
                        }
                        first = false;
                        let Some(before) = s.check(false, now()) else {
                            continue;
                        };
                        Job::Check(false, before)
                    }
                    Ok(j) => j,
                };
                post(&shared.lock().unwrap());
                match job {
                    Job::Check(manual, old) => {
                        let result = http::run(async {
                            latest(&Http::new(15, cancel.clone())?, release::API, current()).await
                        });
                        if cancel.check().is_err() {
                            break;
                        }
                        let success = result.is_ok();
                        let mut s = shared.lock().unwrap();
                        let toast = s.finish(result, old, manual, now());
                        if success
                            && let Err(e) = Settings::save_check(&path, s.checked, &s.notified)
                        {
                            bus.post(UiEvent::Warning(e.to_string()));
                        }
                        post(&s);
                        if let Some(ver) = toast {
                            bus.post(UiEvent::Warning(
                                crate::text::version_is_available_click_the_tray(&ver),
                            ));
                        }
                    }
                    Job::Install => {
                        let info = shared.lock().unwrap().info.clone().unwrap();
                        let result = install::apply(
                            &folder,
                            &info,
                            cancel.clone(),
                            &mut |_, n, total, _| {
                                let pct = (n * 100 / total) as u8;
                                let mut s = shared.lock().unwrap();
                                if !matches!(s.phase,Phase::Downloading(v) if v==pct) {
                                    s.phase = Phase::Downloading(pct);
                                    post(&s);
                                }
                            },
                            || install::installed(&base),
                            |exe| {
                                let mut s = shared.lock().unwrap();
                                s.phase = Phase::Installing;
                                post(&s);
                                install::launch(exe)
                            },
                        );
                        if let Err(e) = result {
                            let mut s = shared.lock().unwrap();
                            s.installed = install::installed(&base);
                            s.phase = Phase::Available(Some(UpdateError::new(e, true)));
                            post(&s);
                        } else {
                            bus.post(UiEvent::Installed);
                            break;
                        }
                    }
                    _ => unreachable!(),
                }
            }
        }));
        handle
    }
}
