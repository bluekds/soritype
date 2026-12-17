//! Opt-in harness for the full desktop benchmark. Not linked in normal builds.
use crate::{audio::Ring, console::Capture};
use anyhow::{Result, ensure};
use std::{cell::Cell, io::Write, path::PathBuf, sync::OnceLock, time::Instant};
fn root() -> Option<&'static PathBuf> {
    static ROOT: OnceLock<Option<PathBuf>> = OnceLock::new();
    ROOT.get_or_init(|| std::env::var_os("SORITYPE_BENCH").map(PathBuf::from))
        .as_ref()
}
pub fn active() -> bool {
    root().is_some()
}
pub fn no_warm() -> bool {
    active() && std::env::var_os("SORITYPE_NO_WARM").is_some()
}
pub fn trim_delay() -> f64 {
    if active() && std::env::var_os("SORITYPE_SHORT").is_some() {
        5.
    } else {
        60.
    }
}
pub fn mark(tag: &str, detail: impl std::fmt::Display) {
    if active() {
        let mut t = 0;
        let mut hz = 0;
        unsafe {
            windows_sys::Win32::System::Performance::QueryPerformanceCounter(&mut t);
            windows_sys::Win32::System::Performance::QueryPerformanceFrequency(&mut hz);
        }
        let _ = writeln!(
            std::io::stdout(),
            "@ {tag} {:.9} {detail}",
            t as f64 / hz as f64
        );
    }
}
pub fn stopping() -> bool {
    root().is_some_and(|p| p.join("stop").exists())
}
pub struct Replay {
    ring: Ring,
    samples: Vec<f32>,
    n: Cell<usize>,
    start: Instant,
}
impl Replay {
    pub fn open() -> Result<Self> {
        let path = root().unwrap().join("clip.pcm");
        let data = std::fs::read(path)?;
        ensure!(!data.is_empty() && data.len() % 4 == 0 && data.len() <= 16000 * 120 * 4);
        let samples = data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|v| f32::from_le_bytes(*v))
            .collect();
        let s = Self {
            ring: Ring::new(16000)?,
            samples,
            n: Cell::new(0),
            start: Instant::now(),
        };
        s.feed(160);
        mark("first", s.samples.len());
        Ok(s)
    }
    fn feed(&self, end: usize) {
        let end = end.min(self.samples.len());
        if end > self.n.get() {
            self.ring.push(&self.samples[self.n.get()..end], false, 0);
            self.n.set(end)
        }
    }
}
impl Capture for Replay {
    fn ring(&self) -> &Ring {
        self.feed((self.start.elapsed().as_millis() as usize / 10 + 1) * 160);
        &self.ring
    }
    fn stop(&mut self) -> Result<()> {
        self.feed(self.samples.len());
        Ok(())
    }
}
