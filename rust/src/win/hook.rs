use super::{OWN_INPUT, focus, pressed};
use crate::{
    config::Settings,
    control::{Classifier, Key, Kind, MOUSE, Raw, Repeat, everyday},
};
use anyhow::{Result, ensure};
use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
use std::{
    cell::RefCell,
    ptr::null_mut,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{LibraryLoader::*, Threading::*},
    UI::WindowsAndMessaging::*,
};
pub enum Input {
    StopTranslator(Sender<()>),
    RestoreTranslation(Vec<u8>),
    Key(Key),
    Change(crate::control::Command),
    Mic(crate::audio::Choice),
    Recover,
    Restart,
    Quit,
}
struct Local {
    start: Instant,
    tx: Sender<Input>,
    updates: Receiver<Settings>,
    settings: Settings,
    keys: Classifier,
    mouse: Mouse,
}
/// Low-level mouse hook, installed only while a left modifier is the held key.
#[derive(Default)]
struct Mouse {
    hook: Option<HHOOK>,
    /// The key that installed it. The shortcut can change while this key is down.
    owner: u8,
}
impl Mouse {
    fn watch(&mut self, owner: u8) {
        self.stop();
        self.owner = owner;
        let hook = unsafe {
            SetWindowsHookExW(
                WH_MOUSE_LL,
                Some(mouse),
                GetModuleHandleW(std::ptr::null()),
                0,
            )
        };
        self.hook = (!hook.is_null()).then_some(hook);
    }
    fn stop(&mut self) {
        if let Some(hook) = self.hook.take() {
            unsafe {
                UnhookWindowsHookEx(hook);
            }
        }
    }
}
impl Drop for Mouse {
    fn drop(&mut self) {
        self.stop()
    }
}
impl Local {
    /// Ctrl+click, Ctrl+drag and Ctrl+wheel are not dictation. Report one event and stop.
    fn clicked(&mut self) {
        self.mouse.stop();
        let _ = self.tx.send(Input::Key(Key {
            k: MOUSE,
            kind: Kind::Down,
            t: self.start.elapsed().as_secs_f64(),
            focus: (0, 0),
            noup: false,
            repeat: Repeat::default(),
        }));
    }
    fn refresh(&mut self) {
        for s in self.updates.try_iter() {
            self.settings = s
        }
    }
}
fn mouse_action(message: u32) -> bool {
    matches!(
        message,
        WM_LBUTTONDOWN
            | WM_RBUTTONDOWN
            | WM_MBUTTONDOWN
            | WM_XBUTTONDOWN
            | WM_MOUSEWHEEL
            | WM_MOUSEHWHEEL
    )
}
/// AltGr arrives as a left Ctrl with this scan code, followed by right Alt.
fn alt_gr(k: u8, scan: u32) -> bool {
    k == 162 && scan == 0x21d
}
static ALT_GR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The key state also shows the left Ctrl that Windows adds to AltGr.
pub fn without_alt_gr(mut keys: std::collections::BTreeSet<u8>) -> std::collections::BTreeSet<u8> {
    if keys.contains(&165) && ALT_GR.load(std::sync::atomic::Ordering::Relaxed) {
        keys.remove(&162);
    }
    keys
}
unsafe extern "system" fn mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let _ = std::panic::catch_unwind(|| {
            LOCAL.with(|cell| {
                let Ok(mut slot) = cell.try_borrow_mut() else {
                    return;
                };
                let Some(h) = slot.as_mut() else { return };
                if !pressed(h.mouse.owner) {
                    // The release was lost to a lock screen or UAC prompt.
                    h.mouse.stop()
                } else if mouse_action(w as u32) {
                    h.clicked()
                }
            })
        });
    }
    unsafe { CallNextHookEx(null_mut(), code, w, l) }
}
fn valid_key(k: u32) -> Option<u8> {
    u8::try_from(k).ok().filter(|k| *k != 0)
}
thread_local! {static LOCAL:RefCell<Option<Local>>=const{RefCell::new(None)};}
fn repeat() -> Repeat {
    let (mut d, mut s) = (1u32, 31u32);
    unsafe {
        SystemParametersInfoW(SPI_GETKEYBOARDDELAY, 0, (&mut d as *mut u32).cast(), 0);
        SystemParametersInfoW(SPI_GETKEYBOARDSPEED, 0, (&mut s as *mut u32).cast(), 0);
    }
    Repeat::spi(d, s)
}
pub fn own(flags: u32, tag: usize) -> bool {
    flags & LLKHF_INJECTED != 0 && tag == OWN_INPUT
}
unsafe extern "system" fn callback(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let keep = std::panic::catch_unwind(|| {
        if code != HC_ACTION as i32 || l == 0 {
            return false;
        }
        // SAFETY: WH_KEYBOARD_LL supplies a KBDLLHOOKSTRUCT for HC_ACTION.
        let p = unsafe { &*(l as *const KBDLLHOOKSTRUCT) };
        if own(p.flags, p.dwExtraInfo) {
            return false;
        }
        let Some(k) = valid_key(p.vkCode) else {
            return false;
        };
        if k == 162 {
            // A real left Ctrl also clears a flag whose release was lost to a lock screen.
            let fake = alt_gr(k, p.scanCode);
            let down = matches!(w as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            ALT_GR.store(fake && down, std::sync::atomic::Ordering::Relaxed);
            if fake {
                return false;
            }
        }
        LOCAL.with(|cell| {
            let mut slot = cell.borrow_mut();
            let Some(h) = slot.as_mut() else { return false };
            let t = h.start.elapsed().as_secs_f64();
            h.refresh();
            let r = Raw {
                k,
                down: matches!(w as u32, WM_KEYDOWN | WM_SYSKEYDOWN),
                scan: p.scanCode,
                t,
            };
            let (key, block) = h.keys.classify(r, &h.settings, repeat, focus);
            let sent = h.tx.send(Input::Key(key)).is_ok();
            if !r.down {
                if k == h.mouse.owner {
                    h.mouse.stop()
                }
            } else if everyday(k) && h.settings.hold_key(k) && !pressed(k) {
                // The async key state is still up on the first press, not on repeats.
                if [1, 2, 4].into_iter().any(pressed) {
                    h.clicked()
                } else {
                    h.mouse.watch(k)
                }
            }
            sent && block
        })
    })
    .unwrap_or(false);
    if keep {
        1
    } else {
        unsafe { CallNextHookEx(null_mut(), code, w, l) }
    }
}
pub struct Hook {
    tid: u32,
    join: Option<JoinHandle<()>>,
    pub updates: Sender<Settings>,
}
impl Hook {
    pub fn start(start: Instant, settings: Settings, tx: Sender<Input>) -> Result<Self> {
        let (ready, rx) = bounded(1);
        let (updates, changes) = unbounded();
        let join = thread::Builder::new()
            .name("key-hook".into())
            .spawn(move || unsafe {
                LOCAL.set(Some(Local {
                    start,
                    tx,
                    updates: changes,
                    settings,
                    keys: Classifier::default(),
                    mouse: Mouse::default(),
                }));
                SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
                let mut msg = MSG::default();
                PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
                let h = SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(callback),
                    GetModuleHandleW(std::ptr::null()),
                    0,
                );
                if h.is_null() {
                    let _ = ready.send(Err(std::io::Error::last_os_error()));
                    return;
                }
                if ready.send(Ok(GetCurrentThreadId())).is_ok() {
                    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {}
                }
                UnhookWindowsHookEx(h);
                LOCAL.set(None);
            })?;
        let tid = rx.recv_timeout(Duration::from_secs(5))??;
        ensure!(tid != 0, "hook startup failed");
        Ok(Self {
            tid,
            join: Some(join),
            updates,
        })
    }
}
impl Drop for Hook {
    fn drop(&mut self) {
        if unsafe { PostThreadMessageW(self.tid, WM_QUIT, 0, 0) } != 0
            && let Some(j) = self.join.take()
        {
            let _ = j.join();
        }
    }
}

#[test]
fn mouse_and_alt_gr() {
    assert!(alt_gr(162, 0x21d) && !alt_gr(162, 0x1d) && !alt_gr(165, 0x21d));
    let flag = |v| ALT_GR.store(v, std::sync::atomic::Ordering::Relaxed);
    for (fake, keys, left) in [
        (false, [162, 165], [162, 165].into()),
        (true, [162, 165], [165].into()),
        (true, [162, 160], [160, 162].into()),
    ] {
        flag(fake);
        assert_eq!(without_alt_gr(keys.into()), left);
    }
    flag(false);
    for m in [
        WM_LBUTTONDOWN,
        WM_RBUTTONDOWN,
        WM_MBUTTONDOWN,
        WM_XBUTTONDOWN,
    ] {
        assert!(mouse_action(m));
    }
    assert!(mouse_action(WM_MOUSEWHEEL) && mouse_action(WM_MOUSEHWHEEL));
    assert!(!mouse_action(WM_MOUSEMOVE) && !mouse_action(WM_LBUTTONUP));
}
/// Real hooks on the unlocked desktop: a short left Shift and the wheel 1/120 notch up and
/// back down. Windows does not deliver a wheel event of zero distance.
#[test]
#[ignore]
fn mouse_hook_lives_only_while_a_left_modifier_is_held() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    assert_eq!(
        std::env::var("SORITYPE_INTERACTIVE").as_deref(),
        Ok("YES"),
        "needs an idle, unlocked desktop"
    );
    let wheel = || unsafe {
        let input = [1i32, -1].map(|delta| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: MOUSEEVENTF_WHEEL,
                    mouseData: delta as _,
                    ..Default::default()
                },
            },
        });
        // No assertion here: a panic would leave Shift down. Missing events fail below.
        SendInput(2, input.as_ptr(), size_of::<INPUT>() as i32);
        thread::sleep(Duration::from_millis(30));
    };
    let shift = |down| {
        let k = VK_LSHIFT;
        let stroke = if down {
            crate::output::Stroke::Down(k)
        } else {
            crate::output::Stroke::Up(k)
        };
        super::send_tagged(&[stroke], 0);
        thread::sleep(Duration::from_millis(30));
    };
    let (tx, rx) = unbounded();
    let held = Settings {
        keys: vec![160],
        ..Settings::default()
    };
    let hook = Hook::start(Instant::now(), held, tx).unwrap();
    let seen = || {
        rx.try_iter()
            .filter_map(|e| match e {
                Input::Key(k) if matches!(k.k, 160 | MOUSE) => Some((k.k, k.kind)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    wheel();
    let before = seen();
    shift(true);
    wheel();
    wheel();
    shift(true); // auto-repeat must not install the hook again
    wheel();
    let during = seen();
    shift(false);
    shift(true);
    shift(false);
    wheel();
    let after = seen();
    // The shortcut changes while the key is down. Its release still removes the hook.
    shift(true);
    hook.updates.send(Settings::default()).unwrap();
    shift(false);
    wheel();
    let changed = seen();
    drop(hook);
    assert_eq!(before, []);
    assert_eq!(
        during,
        [(160, Kind::Down), (MOUSE, Kind::Down), (160, Kind::Down)]
    );
    assert_eq!(after, [(160, Kind::Up), (160, Kind::Down), (160, Kind::Up)]);
    assert_eq!(changed, [(160, Kind::Down), (160, Kind::Up)]);
}
#[test]
fn updates_change_repeat_suppression() {
    assert_eq!(
        [0, 255, 256, 277].map(valid_key),
        [None, Some(255), None, None]
    );
    let (tx, _) = unbounded();
    let (changes, updates) = unbounded();
    let mut h = Local {
        tx,
        updates,
        start: Instant::now(),
        settings: Settings::default(),
        keys: Classifier::default(),
        mouse: Mouse::default(),
    };
    for (i, k) in [21, 25].into_iter().enumerate() {
        changes
            .send(Settings {
                keys: vec![k],
                ..Settings::default()
            })
            .unwrap();
        h.refresh();
        for j in [21, 25] {
            for n in 0..2 {
                let (_, block) = h.keys.classify(
                    Raw {
                        k: j,
                        down: true,
                        scan: 0,
                        t: 2. * i as f64 + n as f64 * 0.03,
                    },
                    &h.settings,
                    || Repeat::spi(1, 31),
                    || (0, 0),
                );
                assert_eq!(block, j == k && n == 1);
            }
        }
    }
}
