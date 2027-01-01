//! Native controls stay on the message thread. Cross-thread notifications carry no pointers.
mod import;
mod instance;
pub mod model;
mod overlay;
mod picker;
mod provision;
use crate::runtime::Device;
pub mod startup;
pub mod tray;
mod view;
use crate::{
    config::{Cli, ModelSize, Settings},
    win::{hook::Input, wide},
};
use anyhow::{Context, Result, ensure};
use crossbeam_channel::{Receiver, Sender, unbounded};
use model::*;
use std::{
    cell::RefCell,
    path::Path,
    ptr::{null, null_mut},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::*, HiDpi::*, WindowsAndMessaging::*},
};
// WinUser.h static styles.
const SS_BITMAP: u32 = 14;
const SS_NOPREFIX: u32 = 0x80;
const CLASS: &str = "SoriTypeWindow";
const TRAY: u32 = WM_APP + 1;
const SHOW: u32 = WM_APP + 2;
const WAKE: u32 = WM_APP + 3;
fn module() -> HINSTANCE {
    unsafe { GetModuleHandleW(null()) }
}
fn primary() -> Result<(MONITORINFO, i32)> {
    unsafe {
        let m = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        ensure!(GetMonitorInfoW(m, &mut info) != 0);
        let (mut x, mut y) = (0, 0);
        ensure!(GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y) >= 0);
        Ok((info, x as i32))
    }
}
struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
fn font_face() -> &'static str {
    if crate::text::ko() {
        "Malgun Gothic"
    } else {
        "Segoe UI"
    }
}
struct Font(HFONT);
impl Font {
    fn new(pt: i32, dpi: i32) -> Result<Self> {
        Self::weighted(pt, dpi, 400)
    }
    fn weighted(pt: i32, dpi: i32, weight: i32) -> Result<Self> {
        let f = unsafe {
            CreateFontW(
                -(pt * dpi + 36) / 72,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                1,
                0,
                0,
                0,
                0,
                wide(font_face()).as_ptr(),
            )
        };
        ensure!(!f.is_null());
        Ok(Self(f))
    }
}
impl Drop for Font {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.0);
        }
    }
}
fn extent(h: HWND, font: &Font, text: &str, width: i32, wrap: bool) -> RECT {
    unsafe {
        let dc = GetDC(h);
        let old = SelectObject(dc, font.0);
        let mut rect = RECT {
            right: width,
            ..Default::default()
        };
        DrawTextW(
            dc,
            wide(text).as_ptr(),
            -1,
            &mut rect,
            DT_CALCRECT | DT_NOPREFIX | if wrap { DT_WORDBREAK } else { DT_SINGLELINE },
        );
        SelectObject(dc, old);
        ReleaseDC(h, dc);
        rect
    }
}
fn window(title: &str, style: u32, ex: u32, w: i32, h: i32) -> Result<Window> {
    let handle = unsafe {
        CreateWindowExW(
            ex,
            wide(CLASS).as_ptr(),
            wide(title).as_ptr(),
            style,
            0,
            0,
            w,
            h,
            null_mut(),
            null_mut(),
            module(),
            null(),
        )
    };
    ensure!(
        !handle.is_null(),
        crate::text::cannot_create_window(std::io::Error::last_os_error())
    );
    Ok(Window(handle))
}
fn init() -> Result<()> {
    unsafe {
        InitCommonControls();
        let name = wide(CLASS);
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            lpszClassName: name.as_ptr(),
            hInstance: module(),
            hIcon: LoadIconW(module(), 1usize as _),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
            ..Default::default()
        };
        ensure!(RegisterClassW(&class) != 0 || GetLastError() == ERROR_CLASS_ALREADY_EXISTS);
        Ok(())
    }
}

pub(crate) enum UiEvent {
    ListenTranslate(f64, f32, Option<crate::language::Language>),
    TranslationStatus(&'static str, crate::language::Language, String),
    Translation(Translation),
    TranslatorPlace(crate::translate::Place),
    Recent(String),
    Ready(Sender<Input>, Settings, Vec<(i32, String)>, bool),
    Edit(crate::config::Field, Settings),
    Mic(Option<String>),
    Listen(f64, f32, Option<String>),
    Status(&'static str, String),
    Warning(String),
    Planned(provision::Plan),
    Confirm(u64, Sender<bool>),
    Imported(
        Result<(
            crate::catalog::Entry,
            Vec<crate::update::verify::ImportCheck>,
        )>,
    ),
    Provisioning(String),
    Prepared(Device, Result<()>),
    Update(crate::update::state::State),
    Installed,
    End(Result<()>),
}
#[derive(Clone)]
pub(crate) struct Bus {
    hwnd: usize,
    tx: Sender<UiEvent>,
}
impl Bus {
    pub fn post(&self, e: UiEvent) {
        if self.tx.send(e).is_ok() {
            unsafe {
                PostMessageW(self.hwnd as _, WAKE, 0, 0);
            }
        }
    }
}
const REQUEST: &str = r"Local\soritype_show_settings";
const READY: &str = r"Local\soritype_ready";

const MENU: u32 = WM_APP + 5;
struct TranslationTask(
    crate::update::http::Cancel,
    Option<std::thread::JoinHandle<()>>,
);
impl Drop for TranslationTask {
    fn drop(&mut self) {
        self.0.stop();
        if let Some(t) = self.1.take() {
            let _ = t.join();
        }
    }
}
struct App {
    mt: Option<TranslationTask>,
    resume: Sender<Option<(Device, ModelSize)>>,
    stop: crate::update::http::Cancel,
    plan: provision::Plan,
    updater: Option<crate::update::state::Updater>,
    page: Option<String>,
    base: std::path::PathBuf,
    settings: std::path::PathBuf,
    bus: Bus,
    owner: HWND,
    rx: Receiver<UiEvent>,
    tx: Option<Sender<Input>>,
    model: SettingsModel,
    view: Option<view::View>,
    tray: tray::Tray,
    recent: tray::Recent,
    overlay: overlay::Overlay,
    display: Display,
    wait: instance::Wait,
    created: u32,
    escape_cancel: Option<u32>,
    epoch: Instant,
    marked: bool,
    retrying: bool,
    language_changed: bool,
    queued: bool,
    dict: std::path::PathBuf,
    warnings: Vec<String>,
    end: Option<Result<()>>,
}
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}
// Ask Windows for matching button captions. Some machines lack the requested resources.
unsafe fn message_box(
    owner: HWND,
    body: *const u16,
    title: *const u16,
    style: MESSAGEBOX_STYLE,
) -> MESSAGEBOX_RESULT {
    let lang = if crate::text::ko() { 0x0412 } else { 0x0409 };
    let result = unsafe { MessageBoxExW(owner, body, title, style, lang) };
    if result == 0 {
        unsafe { MessageBoxW(owner, body, title, style) }
    } else {
        result
    }
}
pub fn error(s: &str) {
    unsafe {
        message_box(
            null_mut(),
            wide(s).as_ptr(),
            wide(crate::text::soritype_dictation()).as_ptr(),
            MB_ICONERROR | MB_TOPMOST,
        );
    }
}
fn dictionary(path: &Path, sample: &str) -> Result<()> {
    use std::{io::Write, os::windows::ffi::OsStrExt};
    if !path.exists() {
        std::fs::File::create_new(path)?.write_all(sample.as_bytes())?;
    }
    let name: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let r = unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            null_mut(),
            null(),
            name.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    ensure!(r as usize > 32, crate::text::cannot_open_replacements());
    Ok(())
}
impl App {
    fn now(&self) -> u64 {
        self.epoch.elapsed().as_millis() as _
    }
    fn copy_recent(&mut self, text: &str) -> Result<()> {
        let mut d = crate::win::Windows::new(Instant::now());
        ensure!(
            crate::output::copy(&mut d, text),
            crate::text::recent_failed()
        );
        self.display.status("recentcopied", "", self.now());
        self.render(false)
    }
    fn show(&mut self, tab: Option<usize>) -> Result<()> {
        // Keep the reason for a failure until the next attempt.
        if !self.model.open
            && self.mt.is_none()
            && !matches!(self.model.translation, Translation::Failed(_))
            && cfg!(target_arch = "x86_64")
        {
            self.translation(0)?
        }
        self.model.show(if self.tx.is_none() && !self.queued {
            Some(4)
        } else {
            tab
        });
        self.model.auto = startup::autostart(None).unwrap_or(false);
        if self.view.is_none() {
            self.view = Some(view::View::create(&self.model, primary()?.1, false)?);
        }
        if let Some(v) = &mut self.view {
            v.select(self.model.tab);
            v.show();
        }
        Ok(())
    }
    fn close(&mut self) {
        if self.model.discard_selection(&self.plan.label) {
            self.plan.confirmed_device = None;
            self.plan.pending = None;
        }
        self.model.close();
        self.view.take();
    }
    fn prepare_device(&mut self, device: Device, button: bool) {
        if let Some(cancel) = &self.plan.cancel {
            cancel.stop();
            return;
        }
        if !crate::runtime::CUDA_SUPPORTED && device == Device::Cuda {
            return;
        }
        if matches!(
            self.model.update,
            UpdateState::Downloading(_) | UpdateState::Installing
        ) {
            self.tray
                .balloon(crate::text::wait_for_the_update_to_finish());
            return;
        }
        self.model.preparing = true;
        self.model.gpu_task = crate::text::preparing_cancel().into();
        if let Some(v) = self.view.as_mut() {
            v.sync(&self.model, self.epoch.elapsed().as_millis() as u64);
        }
        self.plan
            .begin(self.base.clone(), self.bus.clone(), device, button);
    }
    fn translation(&mut self, id: u16) -> Result<()> {
        if let Some(task) = &self.mt {
            if id == CANCEL_MT {
                task.0.stop()
            }
            return Ok(());
        }
        if id == CANCEL_MT
            || (id != 0
                && (self.model.preparing
                    || self.model.restarting.is_some()
                    || matches!(
                        self.model.update,
                        UpdateState::Downloading(_) | UpdateState::Installing
                    )))
        {
            return Ok(());
        }
        if !cfg!(target_arch = "x86_64") {
            return Ok(());
        }
        let root = self.base.join("translator");
        let gpu = self.model.gpu;
        let bus = self.bus.clone();
        let cancel = crate::update::http::Cancel::default();
        let token = cancel.clone();
        let wait = if id == DELETE_MT {
            let (tx, rx) = unbounded();
            self.send(Input::StopTranslator(tx))?;
            Some(rx)
        } else {
            None
        };
        self.model.translation = if id == DOWNLOAD_MT {
            Translation::Downloading(0)
        } else {
            Translation::Checking
        };
        let handle = std::thread::spawn(move || {
            use crate::update::translator;
            let result = (|| -> Result<Translation> {
                if let Some(wait) = wait {
                    wait.recv()?;
                    translator::remove(&root)?;
                    return Ok(Translation::Missing);
                }
                if id == DOWNLOAD_MT {
                    let mut last = 0;
                    let place = translator::install(&root, &token, gpu, |n| {
                        if n != last {
                            last = n;
                            bus.post(UiEvent::Translation(if n == 100 {
                                Translation::Checking
                            } else {
                                Translation::Downloading(n)
                            }))
                        }
                    })?;
                    bus.post(UiEvent::TranslatorPlace(place));
                    return Ok(Translation::Ready);
                }
                Ok(if translator::ready(&root) {
                    Translation::Ready
                } else if translator::leftovers(&root) {
                    Translation::Failed(crate::text::mt_verify().into())
                } else {
                    Translation::Missing
                })
            })();
            bus.post(UiEvent::Translation(result.unwrap_or_else(|e| {
                Translation::Failed(if token.check().is_err() {
                    crate::text::mt_missing().into()
                } else {
                    format!("{e:#}")
                })
            })));
        });
        self.mt = Some(TranslationTask(cancel, Some(handle)));
        Ok(())
    }
    fn action(&mut self, id: u16, i: usize) -> Result<()> {
        if matches!(id, DOWNLOAD_MT | CANCEL_MT | DELETE_MT) {
            return self.translation(id);
        }
        if id == TERMS {
            return dictionary(
                &self.base.join("translations.txt"),
                "# 풀 리퀘스트 => pull request\r\n",
            );
        }

        if self.model.translation.busy() && matches!(id, 121 | 123..=127 | SIZE | DEVICE) {
            return Ok(());
        }
        if id == DEVICE && self.model.fixed_device.is_some() {
            return Ok(());
        }
        if (124..=127).contains(&id) {
            return self.manage(id);
        }
        if id == SIZE {
            if !self.plan.managed
                || (self.tx.is_none() && !self.plan.recovery)
                || self.plan.cancel.is_some()
                || self.model.restarting.is_some()
                || matches!(
                    self.model.update,
                    UpdateState::Downloading(_) | UpdateState::Installing
                )
            {
                return Ok(());
            }
            let choices = self.model.sizes();
            let (target, id) = if let Some(&target) = choices.get(i) {
                (target, None)
            } else if let Some(entry) = self.model.entries.get(i - choices.len()) {
                (ModelSize::Standard, Some(entry.id.clone()))
            } else {
                return Ok(());
            };
            self.model.selected_id = id;
            self.plan.pending = None;
            self.plan.confirmed_device = None;
            self.model.select_size(target, &self.plan.label);
            return Ok(());
        }
        if self.tx.is_none() && !matches!(id, CLOSE | tray::SETTINGS | tray::QUIT) {
            if !self.plan.recovery {
                return Ok(());
            }
            if id == DEVICE {
                if self.plan.cancel.is_none() {
                    self.model.gpu = i == 1;
                    self.prepare_device(if i == 0 { Device::Cpu } else { Device::Cuda }, false);
                }
                return Ok(());
            }
            if id != 123 {
                return Ok(());
            }
        }
        match id {
            123 => {
                if let Some(target) = self.model.selection {
                    if self.plan.cancel.is_none()
                        && !self
                            .view
                            .as_ref()
                            .is_some_and(|v| v.task_matches(&self.model.gpu_task))
                    {
                        return Ok(());
                    }
                    self.plan.target_id = self.model.selected_id.clone();
                    self.plan.pending = Some(target);
                    self.prepare_device(Device::Cpu, true);
                    return Ok(());
                }
                if self.plan.cancel.is_none()
                    && (self.plan.consent || self.plan.upgrade)
                    && !self
                        .view
                        .as_ref()
                        .is_some_and(|v| v.task_matches(&self.model.gpu_task))
                {
                    return Ok(());
                }
                self.prepare_device(
                    if self.plan.cpu {
                        Device::Cpu
                    } else {
                        Device::Cuda
                    },
                    true,
                );
                return Ok(());
            }
            128 => {
                use crate::output::{Desktop, utf16};
                let mut d = crate::win::Windows::new(Instant::now());
                let items = vec![(13, utf16(&self.model.diagnostic_text()))];
                ensure!(
                    d.open() && d.replace(&items),
                    crate::text::cannot_copy_diagnostics()
                );
                d.close();
                self.tray.balloon(crate::text::diagnostics_copied());
                return Ok(());
            }
            120 => {
                if let Some(u) = &self.updater {
                    u.check();
                }
                return Ok(());
            }
            121 => {
                ensure!(
                    self.plan.cancel.is_none() && self.model.restarting.is_none(),
                    crate::text::wait_for_the_device_change_to()
                );
                if let Some(u) = &self.updater {
                    u.install();
                }
                return Ok(());
            }
            122 => {
                if let Some(s) = &self.page {
                    unsafe {
                        ensure!(
                            windows_sys::Win32::UI::Shell::ShellExecuteW(
                                self.owner,
                                null(),
                                wide(s).as_ptr(),
                                null(),
                                null(),
                                SW_SHOWNORMAL
                            ) as usize
                                > 32,
                            crate::text::cannot_open_release_page()
                        );
                    }
                }
                return Ok(());
            }
            id if (tray::LANG_FIRST..tray::LANG_FIRST + 14).contains(&id) => {
                let l = crate::language::Language::all()
                    .nth((id - tray::LANG_FIRST) as usize)
                    .unwrap();
                if self.model.language_block().is_none() {
                    self.send(Input::Change(crate::control::Command::QuickLanguage(Some(
                        l,
                    ))))?;
                }
                return Ok(());
            }
            tray::SETTINGS => return self.show(None),
            tray::UPDATE => return self.show(Some(3)),
            tray::QUIT => {
                self.plan.quitting = true;
                self.model.restarting = None;
                self.send(Input::Quit)?;
                return Ok(());
            }
            _ => {}
        }
        if let Some(action) = self.model.change(id, i, self.now()) {
            match action {
                Action::Send(k) => self.send(k)?,
                Action::Startup(on) => {
                    let result = startup::autostart(Some(on));
                    self.model.auto = startup::autostart(None).unwrap_or(false);
                    result?;
                }
                Action::Dictionary => {
                    dictionary(&self.dict, crate::text::original_replacement_n())?
                }
                Action::Close => self.close(),
                Action::ModelLocked => {
                    if let Some(v) = self.view.as_mut() {
                        v.sync(&self.model, u64::MAX);
                    }
                    anyhow::bail!(crate::text::cannot_change_devices_with_model())
                }
                Action::Restart(on) => {
                    if self.plan.managed {
                        self.model.restarting = None;
                        if self.plan.cancel.is_none() {
                            self.plan.upgrade = false;
                            self.prepare_device(if on { Device::Cuda } else { Device::Cpu }, false);
                        }
                        return Ok(());
                    }
                    self.send(Input::Restart)?;
                    self.tray
                        .balloon(crate::text::restarting_after_dictation_and_typing_finish());
                }
            }
        }
        Ok(())
    }
    fn send(&self, e: Input) -> Result<()> {
        if matches!(e, Input::Quit) {
            if let Some(task) = &self.mt {
                task.0.stop()
            }
            self.stop.stop();
            if let Some(token) = &self.plan.cancel {
                token.stop();
            }
            let _ = self.resume.send(None);
            if self.tx.is_none() {
                return Ok(());
            }
        }
        self.tx
            .as_ref()
            .context(crate::text::preparing())?
            .send(e)
            .map_err(|_| anyhow::anyhow!(crate::text::control_thread_stopped()))
    }
    fn render(&mut self, reset: bool) -> Result<()> {
        let now = self.now();
        self.display.expire(now);
        unsafe {
            KillTimer(self.owner, 3);
            if let Some(t) = self.display.until {
                SetTimer(self.owner, 3, (t - now) as u32, None);
            }
        }
        let drawn = self.overlay.draw(&self.display, false);
        self.tray
            .update(tray::Menu::from(&self.model), self.display.icon(), reset)?;
        if self.tray.registered {
            if self.retrying {
                unsafe {
                    KillTimer(self.owner, 4);
                }
                self.retrying = false;
            }
            if !self.marked && self.tx.is_some() {
                self.wait.mark()?;
                self.marked = true;
                if self.plan.auto && !self.model.gpu && self.model.selection.is_none() {
                    self.plan.auto = false;
                    self.prepare_device(Device::Cuda, false);
                }
                #[cfg(feature = "measure")]
                crate::measure::mark("ready", if self.model.gpu { "cuda" } else { "cpu" });
            }
            if !self.warnings.is_empty() {
                self.tray.balloon(&self.warnings.join("\n"));
                self.warnings.clear();
            }
        } else if !self.retrying {
            self.retrying = unsafe { SetTimer(self.owner, 4, 1500, None) != 0 };
        }
        drawn
    }
    fn drain(&mut self) -> Result<()> {
        if self.rx.is_empty() {
            return Ok(());
        }
        while let Ok(event) = self.rx.try_recv() {
            let now = self.now();
            match event {
                UiEvent::Translation(state) => {
                    if !state.busy() {
                        self.mt = None
                    }
                    self.model.translation = state;
                    // The key was turned off at startup because the files did not match.
                    let saved = Settings::load(&self.settings).translate;
                    if self.model.translation == Translation::Ready
                        && self.model.values.translate.is_empty()
                        && !saved.is_empty()
                        && !self.model.values.translation_conflict(&saved)
                        && self.tx.is_some()
                    {
                        self.send(Input::RestoreTranslation(saved))?
                    }
                    if let Some(v) = &mut self.view {
                        v.sync(&self.model, now)
                    }
                }
                UiEvent::TranslatorPlace(place) => {
                    self.model.translator_place = Some(place);
                    if let Some(v) = &mut self.view {
                        v.sync(&self.model, now)
                    }
                }
                UiEvent::Recent(text) => self.recent.push(text),
                UiEvent::ListenTranslate(t, v, target) => {
                    self.display.listen_translate(t, v, target)
                }
                UiEvent::TranslationStatus(kind, target, info) => self.display.status_for(
                    kind,
                    &info,
                    now,
                    target.localized_name(crate::text::ko()),
                ),
                UiEvent::Planned(plan) => {
                    self.model.fixed_device =
                        if plan.driver.as_ref().is_some_and(|d| d.check().is_err()) {
                            Some(false)
                        } else {
                            plan.active_id.as_deref().and_then(|id| {
                                let (cpu, gpu) = crate::catalog::devices(&crate::catalog::root(
                                    &plan.library,
                                    Some(id),
                                ));
                                if !gpu {
                                    Some(false)
                                } else if !cpu {
                                    Some(true)
                                } else {
                                    None
                                }
                            })
                        };
                    self.plan = plan;
                    self.model.recovering = self.plan.recovery;
                    if self.plan.recovery && self.plan.managed {
                        self.model.explicit_model = false;
                    }
                    if self.plan.recovery && !self.plan.quitting {
                        self.model.gpu = !self.plan.cpu;
                        self.model.gpu_task = self.plan.label.clone();
                        self.tray
                            .balloon(&crate::text::model_recovery_needed_settings_models(
                                if self.plan.label.is_empty() {
                                    crate::text::choose_another_model()
                                } else {
                                    &self.plan.label
                                },
                            ));
                        if let Some(v) = &mut self.view {
                            self.model.tab = 4;
                            v.select(4);
                        }
                    } else {
                        self.model.gpu_task = crate::text::preparing_engine().into();
                    }
                }
                UiEvent::Ready(keys, s, mics, gpu) => {
                    if self.stop.check().is_err() {
                        let _ = keys.send(Input::Quit);
                        continue;
                    }
                    if self.plan.using_gpu && !gpu {
                        if let Some(driver) = &self.plan.driver {
                            let _ = crate::update::gpu::record(&self.base, driver, Some(5));
                        }
                        self.plan.label = crate::text::gpu_unavailable_retry().into();
                        self.plan.upgrade = false;
                    }
                    self.tx = Some(keys);
                    let update = crate::update::state::State::new(&s, self.model.installed);
                    self.model.update = update.phase.clone();
                    self.updater = Some(crate::update::state::Updater::start(
                        update,
                        self.base.clone(),
                        self.settings.clone(),
                        self.bus.clone(),
                    ));
                    self.model.values = s;
                    self.model.selected_id = self.model.values.custom_model.clone();
                    self.model.mics = mics;
                    self.model.engine_ready(gpu);
                    self.model.gpu_task = self.plan.label.clone();
                    if self.plan.managed && !gpu && self.plan.auto {
                        self.model.gpu_task = crate::text::waiting_for_gpu().into();
                    } else if !self.model.gpu_task.is_empty() {
                        self.warnings
                            .push(crate::text::settings_models(&self.model.gpu_task));
                    }
                    self.display
                        .status("ready", &tray::Menu::from(&self.model).ready(), now);
                    self.render(false)?;
                    if std::mem::take(&mut self.queued) {
                        self.show(None)?;
                    }
                }
                UiEvent::Mic(name) => self.model.values.mic = name,
                UiEvent::Edit(f, s) => {
                    if matches!(f, crate::config::Field::Updates)
                        && let Some(u) = &self.updater
                    {
                        u.enabled(s.update_check);
                    }
                    self.model.values.edit(f, &s);
                    if f == crate::config::Field::Language {
                        self.language_changed = true;
                    }
                    if f == crate::config::Field::Language
                        && s.language.korean() != crate::text::ko()
                    {
                        self.plan.switch_language(&mut self.model);
                        self.display.language_changed(&self.model, now);
                        if let Some(v) = &mut self.view {
                            let next = v.rebuild(&self.model)?;
                            *v = next;
                            v.show();
                            if self.model.tab == 1 {
                                unsafe {
                                    windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(
                                        v.controls[&LANGUAGE],
                                    );
                                }
                            }
                        }
                        self.render(true)?;
                    }
                }
                UiEvent::Confirm(bytes, reply) => {
                    let ok = !self.plan.quitting
                        && self.view.as_ref().is_some_and(|v| unsafe {
                            message_box(
                                v.win.0,
                                wide(&crate::text::download_about_mb_of_model_files(
                                    bytes.div_ceil(1_000_000),
                                ))
                                .as_ptr(),
                                wide(crate::text::add_a_model()).as_ptr(),
                                MB_YESNO | MB_DEFBUTTON2,
                            ) == IDYES
                        });
                    let _ = reply.send(ok);
                }
                UiEvent::Imported(r) => {
                    self.plan.cancel = None;
                    self.model.preparing = false;
                    self.model.gpu_task = self.plan.label.clone();
                    if self.plan.quitting {
                        continue;
                    }
                    match r {
                        Ok((e, checks)) => {
                            self.plan.import_checks = checks;
                            self.model.entries = crate::catalog::list(&self.plan.library);
                            self.model.selected_id = Some(e.id.clone());
                            self.plan.target_id = Some(e.id);
                            self.model
                                .select_size(ModelSize::Standard, &self.plan.label);
                            self.plan.pending = Some(ModelSize::Standard);
                            self.prepare_device(Device::Cpu, true);
                        }
                        Err(e) => {
                            self.model.import_test_failed = matches!(
                                e.downcast_ref::<crate::update::models::Failure>(),
                                Some(crate::update::models::Failure::Test(code)) if *code == i32::from(crate::answer::WRONG)
                            );
                            self.tray.balloon(&crate::text::cannot_add_model(&e));
                        }
                    }
                }
                UiEvent::Provisioning(s) => self.model.gpu_task = s,
                UiEvent::Prepared(device, r) => {
                    self.plan.current_offer =
                        r.as_ref().err().and_then(provision::Offer::from_error);
                    self.plan.cancel = None;
                    self.model.preparing = false;
                    if !self.plan.quitting {
                        match r {
                            Ok(()) => {
                                self.model.gpu_task.clear();
                                if let Some(target) = self.plan.pending.take() {
                                    let mut next = self.model.values.clone();
                                    next.model_size = target;
                                    next.custom_model = self.plan.target_id.clone();
                                    let saved = Settings::load(&self.settings);
                                    let previous = (saved.model_size, saved.custom_model);
                                    if let Err(e) = next
                                        .save_edit(&self.settings, crate::config::Field::ModelSize)
                                    {
                                        self.model.selection = None;
                                        self.model.gpu_task = self.plan.label.clone();
                                        self.tray.balloon(&e.to_string());
                                        continue;
                                    }
                                    self.plan.previous_saved = Some(previous);
                                    self.plan.size = target;
                                }
                                if self.plan.recovery {
                                    self.plan.recovery = false;
                                    self.plan.previous_saved = None;
                                    self.model.recovering = false;
                                    self.model.selection = None;
                                    let _ = self.resume.send(Some((device, self.plan.size)));
                                    continue;
                                }
                                self.model.restarting = Some(device == Device::Cuda);
                                self.send(Input::Restart)?;
                                self.tray.balloon(
                                    crate::text::ready_restarting_after_dictation_and_typing(),
                                );
                            }
                            Err(e) => {
                                if self.plan.pending.take().is_some() {
                                    if e.is::<provision::Offer>()
                                        || e.is::<crate::update::gpu::Download>()
                                    {
                                        self.plan.confirmed_device = Some(device);
                                        self.model.offered_gpu = Some(device == Device::Cuda);
                                        self.model.gpu_task = e.to_string();
                                    } else {
                                        self.model.selection = None;
                                        self.model.gpu_task = self.plan.label.clone();
                                        let message = if self.plan.recovery {
                                            crate::text::prepare_the_model_again()
                                        } else {
                                            crate::text::keeping_the_current_model()
                                        };
                                        self.tray.balloon(&format!("{message} {e}"));
                                    }
                                    continue;
                                }
                                self.plan.consent = e.is::<provision::Offer>()
                                    || e.is::<crate::update::gpu::Download>();
                                self.model.gpu_task = if self.plan.consent {
                                    e.to_string()
                                } else if device == Device::Cuda {
                                    crate::text::gpu_unavailable_retry().into()
                                } else {
                                    crate::text::cpu_unavailable_retry().into()
                                };
                                self.tray.balloon(&e.to_string());
                            }
                        }
                    }
                }
                UiEvent::Update(s) => {
                    self.model.installed = s.installed;
                    self.model.update = s.phase;
                    self.model.update_bytes = s.info.as_ref().map(|v| v.file.size);
                    self.model.version = s.info.as_ref().map(|i| i.version.clone());
                    self.page = s.info.map(|i| i.page);
                }
                UiEvent::Installed => {
                    self.plan.quitting = true;
                    self.model.restarting = None;
                    self.send(Input::Quit)?;
                }
                UiEvent::Listen(t, v, c) => self.display.listen(t, v, c),
                UiEvent::Status("switchrequest", _) => {
                    if let Some(reason) = self.model.language_block() {
                        self.display.status("languageinfo", reason, now);
                    } else {
                        self.send(Input::Change(crate::control::Command::QuickLanguage(None)))?;
                    }
                }
                UiEvent::Status("switched", _) => {
                    let l = self.model.values.language;
                    self.display.status(
                        "languageinfo",
                        &format!(
                            "{}: {}",
                            crate::text::dictation_language(),
                            l.localized_name(l.korean())
                        ),
                        now,
                    );
                }
                UiEvent::Status("capturetranslate", _) => {
                    self.model.capture_translation = true;
                    self.model.capture_language = false;
                    self.model.capture = Some(false);
                    self.display.status("capture", "hold", now);
                }
                UiEvent::Status("capturelanguage", _) => {
                    self.model.capture_translation = false;
                    self.model.capture_language = true;
                    self.model.capture = Some(true);
                    self.display.status("capture", "toggle", now);
                }
                UiEvent::Status("switchset", _) => {
                    self.model.capture = None;
                    self.model.capture_language = false;
                    self.display.status(
                        "languageinfo",
                        &format!(
                            "{}: {}",
                            crate::text::switch_label(),
                            crate::config::chord_name(&self.model.values.switch_language)
                        ),
                        now,
                    );
                }
                UiEvent::Status(k, info) => {
                    if matches!(k, "capturecancel" | "cancel") {
                        self.escape_cancel = Some(unsafe { GetMessageTime() } as u32);
                    }
                    match k {
                        "capture" => {
                            self.model.capture_translation = false;
                            self.model.capture_language = false;
                            self.model.capture = Some(info == "toggle");
                        }
                        "capturecancel" | "translatekeyset" | "keyset" | "chordset" | "error" => {
                            self.model.capture = None
                        }
                        _ => {}
                    }
                    let kind = if k == "capturesame" && self.model.capture.is_none() {
                        "shortcutconflict"
                    } else {
                        k
                    };
                    self.display.status(kind, &info, now)
                }
                UiEvent::Warning(msg) => {
                    if self.tray.registered {
                        self.tray.balloon(&msg)
                    } else {
                        self.warnings.push(msg)
                    }
                }
                UiEvent::End(r) => {
                    self.end = Some(r);
                    unsafe { PostQuitMessage(0) };
                    return Ok(());
                }
            }
        }
        self.render(false)?;
        Ok(())
    }
    fn handle(&mut self, h: HWND, msg: u32, w: usize, l: isize) -> Result<Option<isize>> {
        let now = self.now();
        unsafe {
            match msg {
                WM_TIMER if w == WAKE as usize || w == SHOW as usize => {
                    KillTimer(h, w);
                    PostMessageW(h, w as u32, 0, 0);
                }
                WAKE => self.drain()?,
                SHOW => self.show(None)?,
                TRAY if l as u32 == WM_LBUTTONUP => self.show(None)?,
                MENU => self.action(w as u16, 0)?,
                WM_COMMAND => {
                    let id = w as u16;
                    if id == IDCANCEL as u16 || id == IDOK as u16 {
                        // Escape belongs to shortcut capture, even if capturecancel arrived first.
                        return Ok(Some(0));
                    } else if (MT_TO..=DEVICE).contains(&id) {
                        if w >> 16 == CBN_SELCHANGE as usize {
                            self.action(id, SendMessageW(l as HWND, CB_GETCURSEL, 0, 0) as usize)?;
                        }
                    } else if w >> 16 == BN_CLICKED as usize {
                        self.action(
                            id,
                            if l != 0 {
                                SendMessageW(l as HWND, BM_GETCHECK, 0, 0) as usize
                            } else {
                                0
                            },
                        )?;
                    }
                }
                WM_CLOSE if h == self.owner => {
                    self.plan.quitting = true;
                    self.model.restarting = None;
                    self.send(Input::Quit)?;
                }
                WM_CLOSE => self.close(),
                WM_TIMER if h == self.owner && matches!(w, 3 | 4) => self.render(false)?,
                WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED if h == self.owner => {
                    if self.tx.is_some() {
                        self.render(false)?
                    }
                }
                _ if msg == self.created && h == self.owner => self.render(true)?,
                _ => {
                    let Some(v) = self.view.as_mut().filter(|v| v.win.0 == h) else {
                        return Ok(None);
                    };
                    match msg {
                        WM_TIMER if w == 1 => v.sync(&self.model, now),
                        WM_TIMER if w == 2 => {
                            KillTimer(h, 2);
                            SetWindowPos(
                                h,
                                HWND_NOTOPMOST,
                                0,
                                0,
                                0,
                                0,
                                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                            );
                        }
                        WM_VSCROLL => v.scroll(w),
                        WM_MOUSEWHEEL => v.scroll(if (w >> 16) as i16 > 0 { 0 } else { 1 }),
                        WM_NOTIFY if l != 0 && (*(l as *const NMHDR)).code == TCN_SELCHANGE => {
                            self.model.tab = SendMessageW(v.tabs, TCM_GETCURSEL, 0, 0) as usize;
                            v.select(self.model.tab)
                        }
                        WM_DPICHANGED if l != 0 => {
                            v.rescale((w & 65535) as _, *(l as *const RECT))?
                        }
                        _ => return Ok(None),
                    }
                }
            }
        }
        Ok(Some(0))
    }
}
unsafe extern "system" fn wndproc(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    let r = std::panic::catch_unwind(|| -> Result<Option<isize>> {
        if let Some(result) = view::paint_message(h, msg, w, l) {
            return Ok(Some(result));
        }
        if msg == TRAY && l as u32 == WM_RBUTTONUP {
            let menu = APP.with(|a| {
                a.try_borrow()
                    .ok()?
                    .as_ref()
                    .map(|a| (tray::Menu::from(&a.model), a.recent.clone()))
            });
            if let Some((m, recent)) = menu {
                let id = tray::popup(h, &m, &recent);
                if let Some(text) = recent.get(id) {
                    APP.with(|a| match a.try_borrow_mut().as_deref_mut() {
                        Ok(Some(app)) => app.copy_recent(text),
                        _ => Ok(()),
                    })?;
                } else if id != 0 {
                    unsafe {
                        PostMessageW(h, MENU, id as _, 0);
                    }
                }
            }
            return Ok(Some(0));
        }
        APP.with(|a| {
            let Ok(mut app) = a.try_borrow_mut() else {
                if msg == WAKE || msg == SHOW {
                    unsafe {
                        SetTimer(h, msg as usize, 100, None);
                    }
                    return Ok(Some(0));
                }
                return Ok(None);
            };
            match app.as_mut() {
                Some(a) => a.handle(h, msg, w, l),
                None => Ok(None),
            }
        })
    });
    match r {
        Ok(Ok(Some(v))) => v,
        Ok(Err(e)) => {
            APP.with(|a| {
                if let Some(app) = a.borrow_mut().as_mut() {
                    if app.display.listening {
                        app.tray.balloon(&e.to_string());
                        return;
                    }
                    app.display.status("error", &e.to_string(), app.now());
                    let _ = app.overlay.draw(&app.display, false);
                    unsafe {
                        SetTimer(app.owner, 3, 3000, None);
                        PostMessageW(app.owner, WAKE, 0, 0);
                    }
                }
            });
            0
        }
        Err(_) => {
            unsafe {
                PostQuitMessage(1);
            }
            0
        }
        _ => unsafe { DefWindowProcW(h, msg, w, l) },
    }
}
pub fn run(mut c: Cli, base: &Path) -> Result<()> {
    let Some(lock) = crate::win::Instance::claim(r"Local\voice_asr_dictate")? else {
        ensure!(
            (0..10).any(|n| {
                // The first process can still be creating its hidden window.
                if n > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(30));
                }
                instance::signal(REQUEST)
            }),
            crate::text::already_running_check_the_tray_icon()
        );
        return Ok(());
    };
    let (resume, start) = unbounded();
    let stop = crate::update::http::Cancel::default();
    init()?;
    let owner = window("", WS_POPUP, WS_EX_TOOLWINDOW, 0, 0)?;
    let wait = instance::Wait::register(owner.0, REQUEST, READY)?;
    let (tx, rx) = unbounded();
    let bus = Bus {
        tx,
        hwnd: owner.0 as usize,
    };
    if let Some(msg) = &c.language_warning {
        bus.post(UiEvent::Warning(msg.clone()));
    }
    if c.model.is_none()
        && let Err(e) = crate::catalog::startup(&mut c, base)
    {
        bus.post(UiEvent::Warning(e.to_string()));
    }
    c.resolve_size();
    let library = c.models.clone();
    let mut state = App {
        mt: None,
        resume,
        stop: stop.clone(),
        plan: Default::default(),
        updater: None,
        page: None,
        base: base.into(),
        settings: c.settings.clone(),
        bus: bus.clone(),
        owner: owner.0,
        rx,
        tx: None,
        model: SettingsModel {
            loading: true,
            entries: crate::catalog::list(&library),
            gpu_task: crate::text::checking_model().into(),
            installed: crate::update::install::installed(base),
            values: c.effective(&Settings::load(&c.settings)),
            explicit_model: c.model.is_some() || c.runtime.is_some(),
            ..Default::default()
        },
        view: None,
        tray: tray::Tray::new(owner.0, 1)?,
        recent: Default::default(),
        overlay: overlay::Overlay::new()?,
        display: Display::default(),
        wait,
        created: unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) },
        escape_cancel: None,
        epoch: Instant::now(),
        marked: false,
        retrying: false,
        language_changed: false,
        queued: c.show_settings,
        dict: c.replacements.clone(),
        warnings: vec![],
        end: None,
    };
    state.render(false)?;
    if state.queued {
        state.show(None)?;
        state.queued = false;
    }
    let base = base.to_owned();
    let worker = std::thread::Builder::new()
        .name("control".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut requested = c.device.clone();
                let (driver, audio) = loop {
                    c.device = requested.clone();
                    let (plan, audio) = std::thread::scope(|scope| -> Result<_> {
                        let core = base.join("runtime");
                        let managed = c.model.is_none() && c.runtime.is_none();
                        let plan =
                            scope.spawn(|| provision::Plan::startup(&mut c, &base, &bus, &stop));
                        // Initialize, use and terminate PortAudio on the control thread.
                        let audio = managed
                            .then(|| crate::audio::PortAudio::load(&core).ok())
                            .flatten();
                        Ok((
                            plan.join()
                                .map_err(|_| anyhow::anyhow!("provisioning panic"))?,
                            audio,
                        ))
                    })?;
                    if stop.check().is_err() {
                        return Ok(());
                    }
                    let plan = plan?;
                    let recover = plan.recovery;
                    let driver = if plan.using_gpu {
                        plan.driver.clone()
                    } else {
                        None
                    };
                    bus.post(UiEvent::Planned(plan));
                    if !recover {
                        break (driver, audio);
                    }
                    drop(audio);
                    let Some((dev, size)) = start.recv()? else {
                        return Ok(());
                    };
                    c.models = library.clone();
                    c.custom_model = Settings::load(&c.settings)
                        .custom_model
                        .filter(|id| crate::catalog::entry(&library, id).is_ok());
                    c.model_size = Some(size);
                    requested = Some(if dev == Device::Cuda { "cuda" } else { "cpu" }.into());
                    if stop.check().is_err() {
                        return Ok(());
                    }
                };
                let result = crate::console::drive(c, &base, |_| {}, Some(bus.clone()), audio);
                if result.is_err()
                    && let Some(d) = driver
                {
                    let _ = crate::update::gpu::record(&base, &d, Some(5));
                }
                result
            }))
            .unwrap_or_else(|_| Err(anyhow::anyhow!(crate::text::control_thread_error())));
            bus.post(UiEvent::End(result))
        })?;
    APP.with(|a| a.replace(Some(state)));
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN
                && matches!(msg.wParam, 9 | 27)
                && APP.with(|a| {
                    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
                        GetKeyState, VK_CONTROL, VK_SHIFT,
                    };
                    let mut state = a.borrow_mut();
                    let Some(app) = state.as_mut() else {
                        return false;
                    };
                    let cancel = if msg.wParam == 27 {
                        app.escape_cancel.take()
                    } else {
                        None
                    };
                    app.view.as_mut().is_some_and(|v| {
                        v.shortcut(
                            &mut app.model,
                            &msg,
                            GetKeyState(VK_CONTROL as _) < 0,
                            GetKeyState(VK_SHIFT as _) < 0,
                            view::Escape {
                                listening: app.display.listening,
                                cancel,
                            },
                        )
                    })
                })
            {
                continue;
            }
            let win = APP.with(|a| {
                a.borrow()
                    .as_ref()
                    .and_then(|a| a.view.as_ref().map(|v| v.win.0))
            });
            if win.is_some_and(|h| IsDialogMessageW(h, &msg) != 0) {
                APP.with(|a| {
                    if let Some(v) = a.borrow_mut().as_mut().and_then(|a| a.view.as_mut()) {
                        v.follow_focus(windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus());
                    }
                });
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    let mut app = APP.with(|a| a.take()).unwrap();
    if app.end.is_none() {
        let _ = app.send(Input::Quit);
    }
    worker
        .join()
        .map_err(|_| anyhow::anyhow!(crate::text::control_thread_stopped()))?;
    let result = app.end.take().context(crate::text::message_loop_ended())?;
    let changed_language = app.language_changed;
    let previous = app.model.gpu;
    let changed = app.plan.previous_saved.take();
    let settings_path = app.settings.clone();
    let restart = app
        .model
        .restarting
        .filter(|_| !crate::console::interrupted());
    let startup_failed = !app.marked && result.is_err();
    drop(app);
    drop(owner);
    drop(lock);
    if startup_failed
        && let Ok(back) = std::env::var("SORITYPE_RETURN_DEVICE")
        && (back == "cpu" || (back == "cuda" && crate::runtime::CUDA_SUPPORTED))
    {
        if let Some(size) = std::env::var("SORITYPE_RETURN_SIZE")
            .ok()
            .and_then(|s| ModelSize::parse(&s).ok())
        {
            let restored = Settings {
                model_size: size,
                custom_model: std::env::var("SORITYPE_RETURN_CUSTOM")
                    .ok()
                    .filter(|s| crate::catalog::valid_id(s)),
                ..Default::default()
            };
            restored.save_edit(&settings_path, crate::config::Field::ModelSize)?;
        }
        restart_on(back == "cuda", None, None, changed_language)?;
    }
    result?;
    if let Some(gpu) = restart {
        restart_on(gpu, Some(previous), changed, changed_language)?;
    }
    Ok(())
}
fn restart_on(
    gpu: bool,
    previous: Option<bool>,
    previous_size: Option<(ModelSize, Option<String>)>,
    changed_language: bool,
) -> Result<()> {
    let mut child = std::process::Command::new(std::env::current_exe()?);
    child.args(restart_args(
        std::env::args_os().skip(1),
        gpu,
        previous_size.is_some(),
        changed_language,
    ));
    child
        .env_remove("SORITYPE_RETURN_DEVICE")
        .env_remove("SORITYPE_RETURN_SIZE")
        .env_remove("SORITYPE_RETURN_CUSTOM");
    if let Some((prev, id)) = previous_size {
        if let Some(id) = id {
            child.env("SORITYPE_RETURN_CUSTOM", id);
        }
        child.env("SORITYPE_RETURN_SIZE", prev.key());
    }
    if let Some(prev) = previous {
        child.env("SORITYPE_RETURN_DEVICE", if prev { "cuda" } else { "cpu" });
    }
    child.spawn()?;
    Ok(())
}
#[cfg(feature = "measure")]
#[doc(hidden)]
pub mod diagnostics;

// A size switch must preserve the original device preference (including auto).
fn restart_args(
    mut args: impl Iterator<Item = std::ffi::OsString>,
    gpu: bool,
    changing_size: bool,
    changed_language: bool,
) -> Vec<std::ffi::OsString> {
    let replace = if changing_size {
        "--model-size"
    } else {
        "--device"
    };
    let inline = format!("{replace}=");
    let mut kept = vec![];
    while let Some(arg) = args.next() {
        if arg == replace || changed_language && arg == "--lang" {
            args.next();
        } else if !(changed_language && arg.to_string_lossy().starts_with("--lang="))
            && arg != "--show-settings"
            && !arg.to_string_lossy().starts_with(&inline)
        {
            kept.push(arg);
        }
    }
    if !changing_size {
        kept.extend(["--device".into(), if gpu { "cuda" } else { "cpu" }.into()]);
    }
    kept
}
#[test]
fn restart_preserves_other_overrides() {
    let args =
        |a: &str, change| restart_args(a.split_whitespace().map(Into::into), false, change, false);
    assert!(
        restart_args(
            ["--lang", "en", "--lang=fr"].into_iter().map(Into::into),
            false,
            true,
            true
        )
        .is_empty()
    );
    assert_eq!(args("--lang en", true), ["--lang", "en"]);
    assert_eq!(
        args("--device cuda --model-size=light --show-settings", true),
        ["--device", "cuda"]
    );
    assert!(args("--model-size tiny", true).is_empty());
    assert_eq!(
        args("--device=cuda --model-size tiny", false),
        ["--model-size", "tiny", "--device", "cpu"]
    );
}
