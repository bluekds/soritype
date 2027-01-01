use crate::{
    clean::Cleaner,
    config::Cli,
    control::Focus,
    engine::Engine,
    notice::Reporter,
    output::{self, Desktop},
    vad::{self, Vad},
    win,
};
use anyhow::Result;
use crossbeam_channel::{Receiver, RecvTimeoutError};
use std::{
    fs::OpenOptions,
    io::Write,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

pub struct Job {
    pub translate: Option<crate::language::Language>,
    pub translate_skip: bool,
    pub audio: Vec<f32>,
    pub probs: Option<Vec<f32>>,
    pub target: Focus,
    pub released: f64,
    pub typing: bool,
    pub language: crate::language::Language,
    pub clean: bool,
    pub space: bool,
}
impl Job {
    pub fn speech(
        &self,
        offline: impl FnOnce(&[f32]) -> Result<Vec<f32>>,
    ) -> Result<Option<&[f32]>> {
        if self.audio.len() < 3200 {
            return Ok(None);
        }
        let fallback;
        let p = if let Some(p) = self
            .probs
            .as_ref()
            .filter(|p| p.len() == self.audio.len() / 512)
        {
            p
        } else {
            fallback = offline(&self.audio)?;
            &fallback
        };
        let idx = vad::indices(&vad::regions(p, self.audio.len()));
        Ok(idx
            .first()
            .zip(idx.last())
            .map(|(a, b)| &self.audio[a[0]..b[1]]))
    }
    pub fn finish(
        &self,
        desk: &mut impl Desktop,
        cleaner: &mut Cleaner,
        delay: f64,
        offline: impl FnOnce(&[f32]) -> Result<Vec<f32>>,
        transcribe: impl FnOnce(&[f32]) -> Result<String>,
    ) -> Result<Record> {
        self.finish_with(desk, cleaner, delay, offline, transcribe, |_| {
            anyhow::bail!("translator unavailable")
        })
    }
    pub fn finish_with(
        &self,
        desk: &mut impl Desktop,
        cleaner: &mut Cleaner,
        delay: f64,
        offline: impl FnOnce(&[f32]) -> Result<Vec<f32>>,
        transcribe: impl FnOnce(&[f32]) -> Result<String>,
        translate: impl FnOnce(&str) -> Result<String>,
    ) -> Result<Record> {
        let mut result = Record {
            audio_s: seconds(self.audio.len()),
            how: "nospeech",
            ..Record::default()
        };
        let Some(x) = self.speech(offline)? else {
            return Ok(result);
        };
        let t = desk.now();
        #[cfg(feature = "measure")]
        crate::measure::mark("asr", x.len());
        let raw = transcribe(x)?;
        #[cfg(feature = "measure")]
        crate::measure::mark("decoded", 0);
        let elapsed = desk.now() - t;
        let mut text = cleaner.localized(&raw, self.clean, self.language);
        if text.is_empty() {
            return Ok(result);
        }
        result.raw = raw;
        result.speech_s = seconds(x.len());
        result.asr_ms = (elapsed * 1000.).round_ties_even() as u64;
        let mut lang = self.language;
        if let Some(target) = self.translate {
            let begin = desk.now();
            let translated = translate(&text);
            result.translate_ms = ((desk.now() - begin) * 1000.).round_ties_even() as u64;
            result.original = text;
            let Ok(value) = translated else {
                result.how = output::leave(desk, &result.original, "translatefail");
                result.release_ms = ((desk.now() - self.released) * 1000.).round_ties_even() as u64;
                return Ok(result);
            };
            text = value;
            lang = target;
        }
        let mut out = text.clone();
        if self.space && !lang.separator().is_empty() {
            out.push(' ')
        }
        let (how, sent) = output::deliver(desk, &out, self.target, self.typing, delay);
        #[cfg(feature = "measure")]
        crate::measure::mark("result", format!("{how} {}", sent - self.released));
        result.text = text;
        result.how = if (self.translate.is_some() || self.translate_skip)
            && matches!(how, "pasted" | "typed")
        {
            if self.translate_skip {
                "translateskip"
            } else {
                "translated"
            }
        } else {
            how
        };
        result.release_ms = ((sent - self.released) * 1000.).round_ties_even() as u64;
        Ok(result)
    }
}
fn seconds(n: usize) -> f64 {
    (n as f64 / 160.).round_ties_even() / 100.
}
#[derive(Default, Debug)]
pub struct Record {
    pub original: String,
    pub translate_ms: u64,
    pub text: String,
    pub raw: String,
    pub how: &'static str,
    pub audio_s: f64,
    pub speech_s: f64,
    pub asr_ms: u64,
    pub release_ms: u64,
}
impl Record {
    /// What the user can copy again. A failed translation leaves only the original.
    pub fn into_text(self) -> String {
        if self.text.is_empty() {
            self.original
        } else {
            self.text
        }
    }
    pub fn line(&self, verbose: bool) -> String {
        let mut s = format!(
            "{}: {:.1}s 음성, 인식 {}ms, 뗀 뒤 {}ms",
            self.how, self.speech_s, self.asr_ms, self.release_ms
        );
        if !self.original.is_empty() {
            s += &format!(", 번역 {}ms", self.translate_ms);
            if verbose {
                s += &format!(" (원문: {})", self.original)
            }
        }
        if verbose {
            s += &format!("  | {}", self.text);
            if self.raw != self.text && self.original.is_empty() {
                s += &format!("  (원문: {})", self.raw)
            }
        }
        s
    }
    fn report(&self, c: &Cli, log: &Reporter) -> Result<()> {
        if self.text.is_empty() {
            log.send(
                false,
                if self.original.is_empty() {
                    "nospeech".into()
                } else {
                    self.line(c.verbose)
                },
            );
            return Ok(());
        }
        log.send(false, self.line(c.verbose));
        if let Some(path) = &c.log {
            let mut file = OpenOptions::new().create(true).append(true).open(path)?;
            let mut t = Default::default();
            unsafe { GetLocalTime(&mut t) }
            writeln!(
                file,
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02}\t{}",
                t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, self.text
            )?;
        }
        Ok(())
    }
}
pub enum Work {
    Preload,
    StopTranslator(crossbeam_channel::Sender<()>),
    Submit(Job),
    Wake,
    Trim,
}
pub(crate) struct Feedback {
    pub log: Reporter,
    pub events: crossbeam_channel::Sender<win::hook::Input>,
}
impl Feedback {
    fn guarded(&self, submitted: bool, task: impl FnOnce() -> Result<()>) -> bool {
        let reason = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(task)) {
            Ok(Ok(())) => return true,
            Ok(Err(e)) => format!("{e:#}"),
            Err(_) => {
                let _ = self.events.send(win::hook::Input::Recover);
                crate::text::audio_reset_after_an_error().to_string()
            }
        };
        self.log.send(true, format!("jobfail: {reason}"));
        if submitted {
            self.log.emit(crate::ui::UiEvent::Status("jobfail", reason));
        }
        false
    }
}
/// Bound the idle interval even on Windows with a coarse default timer.
/// A job wakes the channel immediately. Release the resolution request before ASR.
pub fn warm_pause<T>(rx: &Receiver<T>) -> Result<T, RecvTimeoutError> {
    use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod};
    struct Timer(bool);
    impl Drop for Timer {
        fn drop(&mut self) {
            if self.0 {
                unsafe {
                    timeEndPeriod(1);
                }
            }
        }
    }
    let _timer = Timer(unsafe { timeBeginPeriod(1) } == 0);
    let until = Instant::now() + Duration::from_millis(10);
    loop {
        match rx.recv_timeout(Duration::from_millis(1)) {
            Err(RecvTimeoutError::Timeout) if Instant::now() < until => continue,
            other => return other,
        }
    }
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn worker(
    feedback: Feedback,
    mut engine: Engine,
    mut vad: Vad,
    settings: Arc<Cli>,
    start: Instant,
    rx: Receiver<Work>,
    listening: Arc<AtomicBool>,
    halt: crate::update::http::Cancel,
) {
    let mut desk = win::Windows::new(start);
    let mut cleaner = Cleaner::new(&settings.replacements);
    let mut marked = false;
    let mut translator: Option<Box<crate::translate::Translator>> = None;
    let mut gpu = engine.device() == crate::runtime::Device::Cuda;
    let create = |gpu| -> Result<_> {
        let mut mt = crate::translate::Translator::new(
            std::env::current_exe()?.with_file_name("translator"),
            gpu,
            settings.threads,
        );
        mt.cancel = halt.clone();
        Ok(Box::new(mt))
    };
    loop {
        if let Some(mt) = translator.take_if(|t| t.last.elapsed() >= Duration::from_secs(600)) {
            gpu = mt.close();
        }
        let work = if listening.load(Ordering::Acquire) {
            match rx.recv_timeout(Duration::ZERO) {
                Ok(w) => w,
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    #[cfg(feature = "measure")]
                    let begin = Instant::now();
                    if !feedback.guarded(false, || {
                        engine.warm_until(|| !rx.is_empty() || !listening.load(Ordering::Acquire))
                    }) {
                        listening.store(false, Ordering::Release)
                    }
                    #[cfg(feature = "measure")]
                    crate::measure::mark("warm", begin.elapsed().as_secs_f64());
                    match warm_pause(&rx) {
                        Ok(work) => work,
                        Err(RecvTimeoutError::Timeout) => continue,
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            }
        } else if let Some(mt) = &translator {
            match rx.recv_timeout(Duration::from_secs(600).saturating_sub(mt.last.elapsed())) {
                Ok(w) => w,
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => continue,
            }
        } else {
            let Ok(w) = rx.recv() else { break };
            w
        };
        let submitted = matches!(work, Work::Submit(_));
        if !feedback.guarded(submitted, || match work {
            Work::Wake => Ok(()),
            Work::StopTranslator(done) => {
                if let Some(mt) = translator.take() {
                    gpu = mt.close();
                }
                let _ = done.send(());
                Ok(())
            }
            Work::Preload => {
                if translator.is_none() {
                    translator = Some(create(gpu)?)
                }
                translator.as_mut().unwrap().preload();
                Ok(())
            }
            Work::Trim => engine.warm_up(),
            Work::Submit(job) => job
                .finish_with(
                    &mut desk,
                    &mut cleaner,
                    settings.restore,
                    |x| vad.probabilities(x),
                    |x| engine.dictate(x, job.language, job.clean),
                    |text| {
                        let target = job.translate.unwrap();
                        feedback.log.emit(crate::ui::UiEvent::TranslationStatus(
                            "translating",
                            target,
                            String::new(),
                        ));
                        if translator.is_none() {
                            translator = Some(create(gpu)?)
                        }
                        let mt = translator.as_mut().unwrap();
                        let answer = mt.translate(text, target);
                        gpu = mt.gpu_allowed();
                        if answer.is_ok() {
                            let place = crate::ui::UiEvent::TranslatorPlace(mt.place());
                            feedback.log.emit(place)
                        }
                        answer.inspect_err(|e| feedback.log.send(true, format!("translate: {e:#}")))
                    },
                )
                .map(|item| {
                    feedback.log.emit(if let Some(target) = job.translate {
                        crate::ui::UiEvent::TranslationStatus(
                            item.how,
                            target,
                            item.original.clone(),
                        )
                    } else {
                        crate::ui::UiEvent::Status(item.how, String::new())
                    });
                    if let Err(e) = item.report(&settings, &feedback.log) {
                        feedback
                            .log
                            .emit(crate::ui::UiEvent::Warning(e.to_string()));
                        feedback.log.send(true, e.to_string());
                    }
                    if !marked
                        && !item.text.is_empty()
                        && matches!(
                            item.how,
                            "pasted" | "typed" | "translated" | "translateskip"
                        )
                        && let Ok(exe) = std::env::current_exe()
                        && let Some(dir) = exe.parent()
                        && dir.join("soritype.install").is_file()
                    {
                        let flag = dir
                            .join("runtime")
                            .join(env!("CARGO_PKG_VERSION"))
                            .join("dictation-ok");
                        marked = std::fs::create_dir_all(flag.parent().unwrap()).is_ok()
                            && (flag.is_file() || std::fs::File::create_new(flag).is_ok());
                        if marked && crate::runtime::CUDA_SUPPORTED {
                            crate::update::gpu::schedule_prune(dir.to_owned());
                        }
                    }
                    let text = item.into_text();
                    if !text.is_empty() {
                        feedback.log.emit(crate::ui::UiEvent::Recent(text))
                    }
                }),
        }) {
            desk.close();
        }
    }
}

#[test]
fn worker_recovers_after_panic() {
    let (log, lines) = Reporter::channel();
    let (events, rx) = crossbeam_channel::unbounded();
    let feedback = Feedback { events, log };
    assert!(!feedback.guarded(false, || panic!("fake ASR")));
    assert!(matches!(rx.try_recv(), Ok(win::hook::Input::Recover)));
    assert!(lines.try_recv().unwrap().1.contains("jobfail"));
    assert!(feedback.guarded(false, || Ok(())));
}
