//! Native controls stay on the message thread. Cross-thread notifications carry no pointers.
mod instance;
pub mod model;
mod overlay;
pub mod startup;
pub mod tray;
mod view;
use crate::{
    config::{Cli, Settings},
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
// WinUser.h static styles and UxTheme.h ETDT_ENABLE | ETDT_USETABTEXTURE.
const SS_BITMAP: u32 = 14;
const SS_NOPREFIX: u32 = 0x80;
const ETDT_ENABLETAB: u32 = 6;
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
struct Font(HFONT);
impl Font {
    fn new(pt: i32, dpi: i32) -> Result<Self> {
        let f = unsafe {
            CreateFontW(
                -(pt * dpi + 36) / 72,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                1,
                0,
                0,
                0,
                0,
                wide("Malgun Gothic").as_ptr(),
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
        "창 생성 오류 {}",
        std::io::Error::last_os_error()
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
    Ready(Sender<Input>, Settings, Vec<(i32, String)>, bool),
    Edit(crate::config::Field, Settings),
    Mic(Option<String>),
    Listen(f64, f32, Option<String>),
    Status(&'static str, String),
    Warning(String),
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
struct App {
    owner: HWND,
    rx: Receiver<UiEvent>,
    tx: Option<Sender<Input>>,
    model: SettingsModel,
    view: Option<view::View>,
    tray: tray::Tray,
    overlay: overlay::Overlay,
    display: Display,
    wait: instance::Wait,
    created: u32,
    epoch: Instant,
    marked: bool,
    retrying: bool,
    queued: bool,
    dict: std::path::PathBuf,
    warnings: Vec<String>,
    end: Option<Result<()>>,
}
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}
pub fn error(s: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(s).as_ptr(),
            wide("soritype 받아쓰기").as_ptr(),
            MB_ICONERROR | MB_TOPMOST,
        );
    }
}
fn dictionary(path: &Path) -> Result<()> {
    use std::{io::Write, os::windows::ffi::OsStrExt};
    if !path.exists() {
        std::fs::File::create_new(path)?.write_all("# 잘못 나온 말 => 바꿀 말\n".as_bytes())?;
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
    ensure!(r as usize > 32, "사전을 열 수 없습니다");
    Ok(())
}
impl App {
    fn now(&self) -> u64 {
        self.epoch.elapsed().as_millis() as _
    }
    fn show(&mut self, tab: Option<usize>) -> Result<()> {
        if self.tx.is_none() {
            self.queued = true;
            return Ok(());
        }
        self.model.show(tab);
        self.model.auto = startup::autostart(None).unwrap_or(false);
        if self.view.is_none() {
            self.view = Some(view::View::create(&self.model, primary()?.1, false)?);
        }
        if let Some(v) = &self.view {
            v.select(self.model.tab);
            v.show();
        }
        Ok(())
    }
    fn close(&mut self) {
        self.model.close();
        self.view.take();
    }
    fn action(&mut self, id: u16, i: usize) -> Result<()> {
        match id {
            tray::SETTINGS => return self.show(None),
            tray::UPDATE => return self.show(Some(3)),
            tray::QUIT => {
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
                Action::Dictionary => dictionary(&self.dict)?,
                Action::Close => self.close(),
                Action::ModelLocked => {
                    if let Some(v) = self.view.as_mut() {
                        v.sync(&self.model, u64::MAX);
                    }
                    anyhow::bail!("--model 지정 중에는 장치를 바꿀 수 없어요")
                }
                Action::Restart(_) => {
                    self.send(Input::Restart)?;
                    self.tray
                        .balloon("녹음과 글 입력이 끝나면 다시 시작합니다.");
                }
            }
        }
        Ok(())
    }
    fn send(&self, e: Input) -> Result<()> {
        self.tx
            .as_ref()
            .context("준비 중")?
            .send(e)
            .map_err(|_| anyhow::anyhow!("제어 스레드 종료"))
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
            if !self.marked {
                self.wait.mark()?;
                self.marked = true;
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
                UiEvent::Ready(keys, s, mics, gpu) => {
                    self.tx = Some(keys);
                    self.model.values = s;
                    self.model.mics = mics;
                    self.model.gpu = gpu;
                    self.display
                        .status("ready", &tray::Menu::from(&self.model).ready(), now);
                    self.render(false)?;
                    if std::mem::take(&mut self.queued) {
                        self.show(None)?;
                    }
                }
                UiEvent::Mic(name) => self.model.values.mic = name,
                UiEvent::Edit(f, s) => self.model.values.edit(f, &s),
                UiEvent::Listen(t, v, c) => self.display.listen(t, v, c),
                UiEvent::Status(k, info) => {
                    match k {
                        "capture" => self.model.capture = Some(info == "toggle"),
                        "capturecancel" | "keyset" | "chordset" | "error" => {
                            self.model.capture = None
                        }
                        _ => {}
                    }
                    self.display.status(k, &info, now)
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
        if self.tx.is_some() {
            self.render(false)?
        }
        Ok(())
    }
    fn handle(&mut self, h: HWND, msg: u32, w: usize, l: isize) -> Result<Option<isize>> {
        let now = self.now();
        unsafe {
            match msg {
                WAKE => self.drain()?,
                SHOW => self.show(None)?,
                TRAY if l as u32 == WM_LBUTTONUP => self.show(None)?,
                MENU => self.action(w as u16, 0)?,
                WM_COMMAND => {
                    let id = w as u16;
                    if id == IDCANCEL as u16 || id == IDOK as u16 {
                        // Escape belongs to shortcut capture, even if capturecancel arrived first.
                        return Ok(Some(0));
                    } else if (HOLD..=DEVICE).contains(&id) {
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
                _ if msg == self.created && h == self.owner && self.tx.is_some() => {
                    self.render(true)?
                }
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
        if msg == TRAY && l as u32 == WM_RBUTTONUP {
            let menu = APP.with(|a| {
                a.try_borrow()
                    .ok()?
                    .as_ref()
                    .map(|a| tray::Menu::from(&a.model))
            });
            if let Some(m) = menu {
                let id = tray::popup(h, m);
                if id != 0 {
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
                        PostMessageW(h, msg, w, l);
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
pub fn run(c: Cli, base: &Path) -> Result<()> {
    let Some(lock) = crate::win::Instance::claim(r"Local\voice_asr_dictate")? else {
        ensure!(
            (0..10).any(|n| {
                // The first process can still be creating its hidden window.
                if n > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(30));
                }
                instance::signal(REQUEST)
            }),
            "이미 실행 중입니다. 트레이 아이콘을 확인하세요."
        );
        return Ok(());
    };
    init()?;
    let owner = window("", WS_POPUP, WS_EX_TOOLWINDOW, 0, 0)?;
    let wait = instance::Wait::register(owner.0, REQUEST, READY)?;
    let (tx, rx) = unbounded();
    let bus = Bus {
        tx,
        hwnd: owner.0 as usize,
    };
    let state = App {
        owner: owner.0,
        rx,
        tx: None,
        model: SettingsModel {
            installed: startup::installed(base),
            explicit_model: c.model.is_some(),
            ..Default::default()
        },
        view: None,
        tray: tray::Tray::new(owner.0, 1)?,
        overlay: overlay::Overlay::new()?,
        display: Display::default(),
        wait,
        created: unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) },
        epoch: Instant::now(),
        marked: false,
        retrying: false,
        queued: c.show_settings,
        dict: c.replacements.clone(),
        warnings: vec![],
        end: None,
    };
    let base = base.to_owned();
    let worker = std::thread::Builder::new()
        .name("control".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                crate::console::drive(c, &base, |_| {}, Some(bus.clone()))
            }))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("제어 스레드 오류")));
            bus.post(UiEvent::End(result))
        })?;
    APP.with(|a| a.replace(Some(state)));
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let win = APP.with(|a| {
                a.borrow()
                    .as_ref()
                    .and_then(|a| a.view.as_ref().map(|v| v.win.0))
            });
            if win.is_some_and(|h| IsDialogMessageW(h, &msg) != 0) {
                APP.with(|a| {
                    if let Some(v) = a.borrow_mut().as_mut().and_then(|a| a.view.as_mut()) {
                        v.follow_focus();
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
        .map_err(|_| anyhow::anyhow!("제어 스레드 종료"))?;
    let result = app.end.take().context("메시지 루프 종료")?;
    let previous = app.model.gpu;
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
        && matches!(back.as_str(), "cpu" | "cuda")
    {
        restart_on(back == "cuda", None)?;
    }
    result?;
    if let Some(gpu) = restart {
        restart_on(gpu, Some(previous))?;
    }
    Ok(())
}
fn restart_on(gpu: bool, previous: Option<bool>) -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let mut child = std::process::Command::new(std::env::current_exe()?);
    while let Some(arg) = args.next() {
        if arg == "--show-settings" {
            continue;
        }
        if arg == "--device" {
            args.next();
        } else if !arg.to_string_lossy().starts_with("--device=") {
            child.arg(arg);
        }
    }
    child.env_remove("SORITYPE_RETURN_DEVICE");
    if let Some(prev) = previous {
        child.env("SORITYPE_RETURN_DEVICE", if prev { "cuda" } else { "cpu" });
    }
    child
        .args(["--device", if gpu { "cuda" } else { "cpu" }])
        .spawn()?;
    Ok(())
}
#[cfg(feature = "measure")]
#[doc(hidden)]
pub mod diagnostics;
