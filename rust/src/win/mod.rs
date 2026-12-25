pub mod hook;
use crate::{
    control::{Focus, MODS},
    output::{Desktop, Items, Stroke},
};
use anyhow::{Result, ensure};
use std::{
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{DataExchange::*, Memory::*, Power::*, ProcessStatus::*, Threading::*},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
pub const OWN_INPUT: usize = 0x534f5249;
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn focus() -> Focus {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return (0, 0);
        }
        let id = GetWindowThreadProcessId(fg, null_mut());
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        let child = if id != 0 && GetGUIThreadInfo(id, &mut info) != 0 {
            info.hwndFocus as usize
        } else {
            0
        };
        (fg as usize, child)
    }
}
pub fn pressed(k: u8) -> bool {
    unsafe { GetAsyncKeyState(k.into()) < 0 }
}
pub fn ac() -> bool {
    unsafe {
        let mut s = SYSTEM_POWER_STATUS::default();
        GetSystemPowerStatus(&mut s) == 0 || s.ACLineStatus != 0
    }
}
pub fn trim() {
    unsafe {
        EmptyWorkingSet(GetCurrentProcess());
    }
}
pub struct Instance(HANDLE);
impl Instance {
    pub fn acquire() -> Result<Self> {
        Self::claim(r"Local\voice_asr_dictate")?
            .ok_or_else(|| anyhow::anyhow!(crate::text::quit_the_running_instance_of_soritype()))
    }
    pub fn claim(name: &str) -> Result<Option<Self>> {
        unsafe {
            let name = wide(name);
            let h = CreateMutexW(null(), 0, name.as_ptr());
            let error = GetLastError();
            ensure!(!h.is_null(), "mutex: {error}");
            let guard = Self(h);
            Ok((error != ERROR_ALREADY_EXISTS).then_some(guard))
        }
    }
}
impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
pub fn send(events: &[Stroke]) -> bool {
    send_tagged(events, OWN_INPUT)
}
pub fn send_tagged(events: &[Stroke], tag: usize) -> bool {
    let mut v = Vec::with_capacity(events.len() * 2);
    let mut add = |vk, scan, flags| {
        v.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: tag,
                },
            },
        })
    };
    for e in events {
        match *e {
            Stroke::Down(vk) => add(vk, 0, 0),
            Stroke::Up(vk) => add(vk, 0, KEYEVENTF_KEYUP),
            Stroke::Char(u) => {
                add(0, u, KEYEVENTF_UNICODE);
                add(0, u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)
            }
        }
    }
    unsafe { SendInput(v.len() as u32, v.as_ptr(), size_of::<INPUT>() as i32) == v.len() as u32 }
}
pub struct Windows {
    start: Instant,
    owner: HWND,
    opened: bool,
}
impl Windows {
    pub fn new(start: Instant) -> Self {
        Self {
            start,
            owner: null_mut(),
            opened: false,
        }
    }
}
impl Drop for Windows {
    fn drop(&mut self) {
        self.close();
        if !self.owner.is_null() {
            unsafe {
                DestroyWindow(self.owner);
            }
        }
    }
}
struct Block(HGLOBAL);
impl Drop for Block {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                GlobalFree(self.0);
            }
        }
    }
}
impl Desktop for Windows {
    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }
    fn sleep(&mut self, t: f64) {
        std::thread::sleep(Duration::from_secs_f64(t))
    }
    fn focus(&self) -> Focus {
        focus()
    }
    fn modified(&self) -> bool {
        MODS.into_iter().any(pressed)
    }
    fn send(&mut self, events: &[Stroke]) -> bool {
        send(events)
    }
    fn open(&mut self) -> bool {
        // The owner is created, used and destroyed on the ASR thread.
        unsafe {
            if self.owner.is_null() {
                self.owner = CreateWindowExW(
                    0,
                    wide("STATIC").as_ptr(),
                    wide("voice_asr_clipboard").as_ptr(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    null_mut(),
                    null_mut(),
                    null(),
                )
            }
            if self.owner.is_null() {
                return false;
            }
            for _ in 0..25 {
                if OpenClipboard(self.owner) != 0 {
                    self.opened = true;
                    return true;
                }
                self.sleep(0.02)
            }
        }
        false
    }
    fn close(&mut self) {
        if self.opened {
            unsafe {
                CloseClipboard();
            }
            self.opened = false
        }
    }
    fn formats(&self) -> Option<Vec<(u32, String)>> {
        let mut f = 0;
        let mut out = vec![];
        unsafe {
            loop {
                SetLastError(0);
                f = EnumClipboardFormats(f);
                if f == 0 {
                    return (GetLastError() == 0).then_some(out);
                }
                let mut buf = [0; 128];
                let len = GetClipboardFormatNameW(f, buf.as_mut_ptr(), 128).max(0) as usize;
                out.push((f, String::from_utf16_lossy(&buf[..len])))
            }
        }
    }
    fn register(&self, name: &str) -> u32 {
        unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) }
    }
    fn ours(&self) -> bool {
        unsafe { GetClipboardOwner() == self.owner }
    }
    fn bytes(&self, id: u32, remaining: usize) -> Option<Vec<u8>> {
        if !self.opened {
            return None;
        }
        // Only HGLOBAL formats approved by snapshot() are read.
        if !crate::output::allowed(id, "") {
            let mut buf = [0; 128];
            let len = unsafe { GetClipboardFormatNameW(id, buf.as_mut_ptr(), 128) }.max(0) as usize;
            if !crate::output::allowed(id, &String::from_utf16_lossy(&buf[..len])) {
                return None;
            }
        }
        unsafe {
            let h = GetClipboardData(id);
            if h.is_null() {
                return None;
            }
            let len = GlobalSize(h);
            if len == 0 || len > remaining {
                return None;
            }
            let ptr = GlobalLock(h);
            if ptr.is_null() {
                return None;
            }
            let data = std::slice::from_raw_parts(ptr.cast::<u8>(), len).to_vec();
            GlobalUnlock(h);
            Some(data)
        }
    }
    fn replace(&mut self, items: &Items) -> bool {
        if !self.opened {
            return false;
        }
        let mut blocks = vec![];
        // Allocate before EmptyClipboard. Only successful sets transfer ownership.
        unsafe {
            for (id, data) in items {
                let b = Block(GlobalAlloc(
                    GMEM_MOVEABLE | GMEM_ZEROINIT,
                    data.len().max(1),
                ));
                if b.0.is_null() {
                    return false;
                }
                let ptr = GlobalLock(b.0);
                if ptr.is_null() {
                    return false;
                }
                std::ptr::copy_nonoverlapping(data.as_ptr(), ptr.cast(), data.len());
                GlobalUnlock(b.0);
                blocks.push((*id, b))
            }
            if EmptyClipboard() == 0 {
                return false;
            }
            let mut ok = true;
            for (id, mut block) in blocks {
                if SetClipboardData(id, block.0).is_null() {
                    ok = false
                } else {
                    block.0 = null_mut()
                }
            }
            ok
        }
    }
}
