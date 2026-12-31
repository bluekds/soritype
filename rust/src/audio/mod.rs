//! PortAudio owns the callback thread. Control is the only consumer.
mod port;
use crate::{
    dsp,
    vad::{FRAME, Vad},
};
use anyhow::{Result, ensure};
pub use port::{PortAudio, Stream};
use std::{
    collections::HashSet,
    sync::atomic::{
        AtomicU32, AtomicUsize,
        Ordering::{Acquire, Relaxed, Release},
    },
    time::Instant,
};
pub fn rate(raw: f64) -> Result<usize> {
    ensure!(
        raw.is_finite() && (8000.0..=384000.0).contains(&raw),
        "unsupported input rate {raw}"
    );
    Ok(raw as usize)
}
#[derive(Debug, Clone)]
pub struct Device {
    pub index: i32,
    pub name: String,
    pub host: i32,
    pub inputs: i32,
    pub rate: f64,
}
pub fn names(devices: &[Device], default: i32) -> Vec<(i32, String)> {
    let Some(main) = devices.iter().find(|d| d.index == default && d.inputs > 0) else {
        return vec![];
    };
    let valid = devices.iter().filter(|d| {
        d.host == main.host
            && d.inputs > 0
            && !d.name.contains("Sound Mapper")
            && !d.name.contains("사운드 매퍼")
    });
    let mut taken: HashSet<_> = valid.clone().map(|d| d.name.clone()).collect();
    let mut seen = HashSet::new();
    valid
        .map(|d| {
            let mut n = d.name.clone();
            if !seen.insert(n.clone()) {
                for k in 2.. {
                    n = format!("{} ({k})", d.name);
                    if taken.insert(n.clone()) {
                        break;
                    }
                }
            }
            (d.index, n)
        })
        .collect()
}
#[derive(Default, Debug, Clone, PartialEq)]
pub struct Choice {
    pub index: Option<i32>,
    pub name: Option<String>,
}
impl Choice {
    pub fn resolve(devs: &[(i32, String)], index: Option<i32>, saved: Option<String>) -> Self {
        if let Some(i) = index {
            return Self {
                index,
                name: devs.iter().find(|d| d.0 == i).map(|d| d.1.clone()),
            };
        }
        Self {
            index: devs
                .iter()
                .find(|d| Some(&d.1) == saved.as_ref())
                .map(|d| d.0),
            name: saved,
        }
    }
}
#[derive(Default)]
pub struct Selection {
    pub shown: Choice,
    pub current: Choice,
    want: Option<Choice>,
    previous: Option<Choice>,
}
impl Selection {
    pub fn new(c: Choice) -> Self {
        Self {
            shown: c.clone(),
            current: if c.index.is_none() {
                Choice::default()
            } else {
                c
            },
            ..Self::default()
        }
    }
    pub fn request(
        &mut self,
        c: Choice,
        recording: bool,
        probe: impl FnOnce(Option<i32>) -> Result<()>,
    ) -> Result<()> {
        self.shown = c.clone();
        self.want = Some(c);
        if !recording {
            self.apply(probe)?
        }
        Ok(())
    }
    fn apply(&mut self, probe: impl FnOnce(Option<i32>) -> Result<()>) -> Result<()> {
        if let Some(c) = self.want.take() {
            if let Err(e) = probe(c.index) {
                self.shown = self.current.clone();
                return Err(e);
            }
            self.previous.get_or_insert_with(|| self.current.clone());
            self.current = c;
        }
        Ok(())
    }
    pub fn start<T>(
        &mut self,
        probe: impl FnOnce(Option<i32>) -> Result<()>,
        mut open: impl FnMut(Option<i32>) -> Result<T>,
        mut notice: impl FnMut(String),
    ) -> Result<T> {
        if let Err(e) = self.apply(probe) {
            notice(crate::text::cannot_open_microphone(&e))
        }
        match open(self.current.index) {
            Ok(s) => {
                self.previous = None;
                Ok(s)
            }
            Err(e) => {
                let Some(prev) = self.previous.take() else {
                    return Err(e);
                };
                self.shown = prev.clone();
                self.current = prev;
                notice(crate::text::using_the_previous_microphone(&e));
                open(self.current.index)
            }
        }
    }
}
pub struct Ring {
    slots: Box<[AtomicU32]>,
    read: AtomicUsize,
    write: AtomicUsize,
    total: AtomicUsize,
    first: AtomicUsize,
    lost: AtomicUsize,
    overflows: AtomicUsize,
    pub start: Instant,
    pub rate: usize,
}
impl Ring {
    pub fn new(hz: usize) -> Result<Self> {
        rate(hz as f64)?;
        Ok(Self {
            slots: (0..10 * hz).map(|_| AtomicU32::new(0)).collect(),
            read: 0.into(),
            write: 0.into(),
            total: 0.into(),
            first: usize::MAX.into(),
            lost: 0.into(),
            overflows: 0.into(),
            start: Instant::now(),
            rate: hz,
        })
    }
    fn reset(&mut self) {
        for v in [
            &mut self.read,
            &mut self.write,
            &mut self.total,
            &mut self.lost,
            &mut self.overflows,
        ] {
            *v.get_mut() = 0;
        }
        *self.first.get_mut() = usize::MAX;
        self.start = Instant::now();
    }
    /// One producer only. Release publishes a complete block to the reader.
    pub fn push(&self, x: &[f32], overflow: bool, us: usize) {
        if !x.is_empty() {
            let _ = self
                .first
                .compare_exchange(usize::MAX, us, Relaxed, Relaxed);
        }
        let pos = self.write.load(Relaxed);
        let n = self.slots.len();
        let count = x
            .len()
            .min(n.saturating_sub(pos.wrapping_sub(self.read.load(Acquire))));
        for (i, s) in x[..count].iter().enumerate() {
            self.slots[(pos + i) % n].store(s.to_bits(), Relaxed)
        }
        if count != x.len() || overflow {
            self.overflows.fetch_add(1, Relaxed);
            self.lost.fetch_add(x.len() - count, Relaxed);
        }
        self.write.store(pos + count, Release);
        self.total.fetch_add(x.len(), Release);
    }
    pub fn drain(&self, out: &mut Vec<f32>) {
        let end = self.write.load(Acquire);
        let start = self.read.load(Relaxed);
        out.extend(
            (start..end).map(|i| f32::from_bits(self.slots[i % self.slots.len()].load(Relaxed))),
        );
        self.read.store(end, Release);
    }
    pub fn first_us(&self) -> Option<usize> {
        let v = self.first.load(Relaxed);
        (v != usize::MAX).then_some(v)
    }
    pub fn loss(&self) -> (usize, usize) {
        (self.overflows.load(Relaxed), self.lost.load(Relaxed))
    }
    pub fn seconds(&self) -> f64 {
        self.total.load(Acquire) as f64 / self.rate as f64
    }
}
#[derive(Default)]
pub struct Recording {
    source: Vec<f32>,
    base: usize,
    fir: Option<dsp::Fir>,
    audio: Vec<f32>,
    probs: Option<Vec<f32>>,
    pub level: f32,
}
impl Recording {
    pub fn new(hz: usize) -> Self {
        Self {
            probs: Some(Vec::new()),
            fir: (hz != 16000).then(|| dsp::Fir::new(hz)),
            ..Self::default()
        }
    }
    pub fn drain(&mut self, ring: &Ring, mut vad: Option<&mut Vad>) {
        self.drain_with(ring, |frame| {
            vad.as_mut()
                .ok_or_else(|| anyhow::anyhow!("no streaming VAD"))?
                .step(frame)
        });
    }
    fn drain_with(&mut self, ring: &Ring, mut step: impl FnMut(&[f32]) -> Result<f32>) {
        let target = if ring.rate == 16000 {
            &mut self.audio
        } else {
            &mut self.source
        };
        let start = target.len();
        ring.drain(target);
        target.truncate(120 * ring.rate - self.base);
        if target.len() <= start {
            return;
        }
        let chunk = &target[start..];
        self.level = (chunk.iter().map(|x| x * x).sum::<f32>() / chunk.len() as f32).sqrt();
        if let Some(fir) = &self.fir {
            fir.convert(&self.source, self.base, &mut self.audio, false);
            // Next output still needs up to 48 past and 49 future samples.
            if self.source.len() > 65536 {
                let n = self.source.len() - 128;
                self.source.drain(..n);
                self.base += n;
            }
        }
        self.frames(&mut step);
    }
    fn frames(&mut self, mut step: impl FnMut(&[f32]) -> Result<f32>) {
        if let Some(p) = &mut self.probs {
            for frame in self.audio[p.len() * FRAME..].as_chunks::<FRAME>().0 {
                if let Ok(value) = step(frame) {
                    p.push(value)
                } else {
                    self.probs = None;
                    break;
                }
            }
        }
    }
    pub fn finish(mut self, ring: &Ring, vad: Option<&mut Vad>) -> (Vec<f32>, Option<Vec<f32>>) {
        let mut vad = vad;
        self.drain(ring, vad.as_deref_mut());
        if let Some(fir) = &self.fir {
            fir.convert(&self.source, self.base, &mut self.audio, true);
            self.frames(|frame| {
                vad.as_mut()
                    .ok_or_else(|| anyhow::anyhow!("no streaming VAD"))?
                    .step(frame)
            });
        }
        (self.audio, self.probs)
    }
}

#[test]
fn bounded_resample_tail_without_new_callbacks() -> Result<()> {
    for hz in [44100, 48000] {
        let ring = Ring::new(hz)?;
        let mut rec = Recording::new(hz);
        let block = vec![0.125; hz / 10];
        for _ in 0..20 {
            ring.push(&block, false, 100);
            rec.drain(&ring, None);
        }
        // Once the consumer is caught up, release handles only the filter tail.
        let before = rec.audio.len();
        let (audio, probs) = rec.finish(&ring, None);
        assert!(probs.is_none());
        assert_eq!(audio.len(), 32000);
        assert!((1..=19).contains(&(audio.len() - before)));
    }
    Ok(())
}

#[test]
fn partial_probabilities_are_discarded() -> Result<()> {
    let ring = Ring::new(16000)?;
    let mut rec = Recording::new(16000);
    ring.push(&[0.1; 4096], false, 0);
    let mut n = 0;
    rec.drain_with(&ring, |_| {
        n += 1;
        anyhow::ensure!(n != 2, "VAD failure");
        Ok(0.9)
    });
    assert_eq!(n, 2);
    ring.push(&[0.1; 512], false, 0);
    rec.drain_with(&ring, |_| panic!("streaming must stay off"));
    let (audio, probs) = rec.finish(&ring, None);
    assert!(probs.is_none());
    let j = crate::job::Job {
        translate: None,
        translate_skip: false,
        language: Default::default(),
        audio,
        probs,
        released: 0.,
        target: (0, 0),
        typing: false,
        space: false,
        clean: false,
    };
    let mut offline = false;
    j.speech(|x| {
        offline = true;
        assert_eq!(x.len(), 4608);
        Ok(vec![0.9; 9])
    })?;
    assert!(offline);
    Ok(())
}
