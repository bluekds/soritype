//! Interactive Windows only. See STAGE2.md. Never run on an occupied desktop.
use anyhow::{Context, Result, ensure};
use soritype::{
    config::Settings,
    control::Kind,
    engine::Engine,
    job::Job,
    output::{self, Desktop, Stroke::*},
    runtime::{self, Device},
    vad::Vad,
    win::{self, hook::Hook, wide},
};
use std::{
    path::Path,
    ptr::{null, null_mut},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*},
};

struct Restore {
    desk: win::Windows,
    saved: Option<output::Items>,
}
impl Restore {
    fn restore(&mut self) -> bool {
        let Some(items) = &self.saved else {
            return true;
        };
        self.desk.close();
        let until = Instant::now() + Duration::from_secs(4);
        while Instant::now() < until {
            if self.desk.open() {
                let ok = self.desk.replace(items);
                self.desk.close();
                if ok {
                    self.saved = None;
                    return true;
                }
            }
            thread::sleep(Duration::from_millis(50));
        }
        false
    }
}
impl Drop for Restore {
    fn drop(&mut self) {
        if !self.restore() {
            eprintln!("clipboard restore failed")
        }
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
fn pump(ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    let mut msg = MSG::default();
    while Instant::now() < end {
        unsafe {
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        thread::sleep(Duration::from_millis(5))
    }
}
fn body(h: HWND) -> String {
    let mut buf = [0; 4096];
    let n = unsafe { GetWindowTextW(h, buf.as_mut_ptr(), 4096) };
    String::from_utf16_lossy(&buf[..n as usize])
}
#[test]
#[ignore = "REAL keyboard hook, injected keys and clipboard. Isolated interactive session only."]
fn interactive() -> Result<()> {
    ensure!(
        std::env::var("SORITYPE_INTERACTIVE").as_deref() == Ok("YES"),
        "manual opt-in required"
    );
    let _instance = win::Instance::acquire()?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()?;
    let models = root.join("dist/soritype/models");
    let env = runtime::load(&root.join(".cache/soritype-runtime/cpu"), Device::Cpu)?;
    let mut engine = Engine::new(&env, &models.join("int8"), Device::Cpu, 8)?;
    let mut vad = Vad::new(&env, &models)?;
    let audio = std::fs::read(root.join(".cache/tmp/parity/0.pcm"))?;
    let job = Job {
        translate: None,
        translate_skip: false,
        audio: audio[..320000]
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect(),
        probs: None,
        target: (0, 0),
        released: 0.,
        typing: false,
        language: Default::default(),
        clean: true,
        space: true,
    };
    let text = engine.transcribe(job.speech(|x| vad.probabilities(x))?.context("no speech")?)?;
    ensure!(!text.is_empty());
    let parent = Window(unsafe {
        CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            wide("soritype isolated test").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            150,
            150,
            660,
            240,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        )
    });
    ensure!(!parent.0.is_null());
    let edit = |y| unsafe {
        CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            null(),
            WS_CHILD | WS_VISIBLE | WS_BORDER | ES_AUTOHSCROLL as u32,
            10,
            y,
            600,
            55,
            parent.0,
            null_mut(),
            null_mut(),
            null(),
        )
    };
    let a = edit(10);
    let b = edit(90);
    ensure!(!a.is_null() && !b.is_null());
    // An injected key tap lifts the foreground lock (as in scripts/test_dictate.py). F24, not Alt:
    // a lone Alt tap enters menu mode and eats Ctrl+V. The hook is not installed yet.
    ensure!(win::send(&[Down(135), Up(135)]));
    unsafe {
        SetForegroundWindow(parent.0);
        SetFocus(a);
    }
    pump(250);
    let target = (parent.0 as usize, a as usize);
    let start = Instant::now();
    let mut desk = win::Windows::new(start);
    ensure!(
        win::focus() == target && !desk.modified(),
        "focus unavailable"
    );
    let (tx, rx) = crossbeam_channel::unbounded();
    let _hook = Hook::start(start, Settings::default(), tx)?;
    ensure!(win::send(&[Down(135), Up(135)])); // F24, own marker
    ensure!(win::send_tagged(&[Down(134), Up(134)], 0)); // F23 remote-style
    pump(100);
    let keys: Vec<_> = rx
        .try_iter()
        .filter_map(|e| match e {
            win::hook::Input::Key(k) => Some(k),
            _ => None,
        })
        .filter(|k| matches!(k.k, 134 | 135))
        .map(|k| (k.k, k.kind))
        .collect();
    ensure!(keys == [(134, Kind::Down), (134, Kind::Up)]);
    ensure!(desk.open());
    let Some(saved) = output::snapshot(&desk) else {
        desk.close();
        anyhow::bail!("cannot safely snapshot clipboard")
    };
    let mut guard = Restore {
        desk,
        saved: Some(saved),
    };
    let result = (|| -> Result<()> {
        let desk = &mut guard.desk;
        let sentinel = output::text_items(desk, "CLIP-SENTINEL").context("clipboard markers")?;
        ensure!(desk.replace(&sentinel));
        desk.close();
        // Pump the Edit's message queue while the ASR-side thread waits to restore.
        let run = |typing: bool| -> Result<&'static str> {
            ensure!(win::focus() == target);
            thread::scope(|scope| {
                let h = scope.spawn(|| {
                    let mut d = win::Windows::new(start);
                    output::deliver(&mut d, &text, target, typing, 0.45).0
                });
                while !h.is_finished() {
                    pump(10)
                }
                pump(100);
                h.join().map_err(|_| anyhow::anyhow!("worker panic"))
            })
        };
        ensure!(run(false)? == "pasted" && body(a) == text);
        ensure!(desk.open());
        ensure!(
            desk.bytes(13, output::MAX)
                .is_some_and(|s| s.starts_with(&sentinel[0].1))
        );
        let private = desk.register("soritype-test-private");
        ensure!(private != 0 && desk.replace(&vec![(private, vec![1, 2, 3, 4])]));
        ensure!(output::snapshot(desk).is_none());
        desk.close();
        ensure!(run(false)? == "typed" && body(a) == text.repeat(2));
        ensure!(run(true)? == "typed" && body(a) == text.repeat(3));
        unsafe {
            SetFocus(b);
        }
        pump(50);
        ensure!(win::focus() == (target.0, b as usize));
        ensure!(
            output::deliver(desk, &text, target, false, 0.45).0 == "moved" && body(b).is_empty()
        );
        Ok(())
    })();
    ensure!(guard.restore(), "clipboard restore failed");
    result
}
