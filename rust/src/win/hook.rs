use super::{OWN_INPUT, focus};
use crate::{
    config::Settings,
    control::{Classifier, Key, Raw, Repeat},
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
}
impl Local {
    fn refresh(&mut self) {
        for s in self.updates.try_iter() {
            self.settings = s
        }
    }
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
            h.tx.send(Input::Key(key)).is_ok() && block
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
