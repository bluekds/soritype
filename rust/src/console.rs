//! Development control loop and command channel shared with future UI.
use crate::{
    audio::{self, Choice, PortAudio, Recording, Selection, Stream},
    config::{Cli, Field, Settings},
    control::{Control, Effect, World},
    engine::Engine,
    job::{self, Job, Work},
    output::Stroke,
    runtime::{self, Device},
    vad::Vad,
    win::{
        self,
        hook::{Hook, Input},
    },
};
use anyhow::{Context, Result, ensure};
use crossbeam_channel::{Sender, unbounded};
use std::{
    io::Write,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Console::*;
pub(crate) fn interrupted() -> bool {
    STOP.load(Ordering::Acquire)
}
static INTERRUPT: std::sync::LazyLock<(Sender<()>, crossbeam_channel::Receiver<()>)> =
    std::sync::LazyLock::new(|| crossbeam_channel::bounded(1));
static STOP: AtomicBool = AtomicBool::new(false);
unsafe extern "system" fn interrupt(kind: u32) -> i32 {
    if kind == CTRL_C_EVENT || kind == CTRL_BREAK_EVENT {
        STOP.store(true, Ordering::Release);
        let _ = INTERRUPT.0.try_send(());
        1
    } else {
        0
    }
}
use crate::ui::{Bus, UiEvent as Ui};
use crate::{audio::Ring, notice::Reporter};
macro_rules! status {($log:expr,$($arg:tt)*)=>{ if $log.enabled {$log.send(true,format!($($arg)*))} }}
pub(crate) trait Capture {
    fn ring(&self) -> &Ring;
    fn stop(&mut self) -> Result<()>;
}
impl Capture for Box<dyn Capture + '_> {
    fn ring(&self) -> &Ring {
        self.as_ref().ring()
    }
    fn stop(&mut self) -> Result<()> {
        self.as_mut().stop()
    }
}
impl Capture for Stream<'_> {
    fn ring(&self) -> &Ring {
        self.ring()
    }
    fn stop(&mut self) -> Result<()> {
        self.stop()
    }
}
struct Mic<'a, S> {
    log: Reporter,
    probe: Box<dyn Fn(Option<i32>) -> Result<()> + 'a>,
    open: Box<dyn Fn(Option<i32>) -> Result<S> + 'a>,
    selection: Selection,
    active: Option<(S, Recording)>,
    vad: Option<Vad>,
    listening: Arc<AtomicBool>,
    gpu: bool,
    tx: Sender<Work>,
    saved: Settings,
    file: &'a Path,
    updates: Sender<Settings>,
    verbose: bool,
    capture_toggle: bool,
    epoch: Instant,
    pressed_at: f64,
}
impl<S: Capture> Mic<'_, S> {
    fn request(&mut self, choice: Choice, recording: bool) {
        if let Err(e) = self.selection.request(choice, recording, &self.probe) {
            self.log
                .emit(Ui::Warning(crate::text::cannot_open_microphone(&e)));
            status!(self.log, "{}", crate::text::cannot_open_microphone(&e))
        }
        self.save_mic();
    }
    fn reset(&mut self, ctrl: &mut Control) {
        self.listening.store(false, Ordering::Release);
        self.active.take();
        *ctrl = Control::new(ctrl.settings.clone(), ctrl.hold, ctrl.gpu);
    }
    fn iteration(
        &mut self,
        ctrl: &mut Control,
        f: impl FnOnce(&mut Control, &mut Self) -> Result<bool>,
    ) -> bool {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(ctrl, self))) {
            Ok(Ok(more)) => return more,
            Ok(Err(e)) => {
                self.listening.store(false, Ordering::Release);
                self.active.take();
                ctrl.state = crate::control::State::Combo;
                self.log.emit(Ui::Status("error", format!("{e:#}")));
                status!(self.log, "error: {e:#}");
            }
            Err(_) => {
                self.reset(ctrl);
                self.log.emit(Ui::Status("error", "panic".into()));
                status!(self.log, "{}", crate::text::error_panic_resetting_audio());
            }
        }
        true
    }
    fn persist(&self, field: Field) {
        if let Err(e) = self.saved.save_edit(self.file, field) {
            self.log
                .emit(Ui::Warning(crate::text::cannot_save_settings(&e)));
            status!(self.log, "{}", crate::text::cannot_save_settings(&e))
        }
    }
    fn save_mic(&mut self) {
        self.saved.mic = self.selection.shown.name.clone();
        self.log.emit(Ui::Mic(self.saved.mic.clone()));
        self.persist(Field::Mic)
    }
    fn drain(&mut self) -> f64 {
        if let Some((s, rec)) = self.active.as_mut() {
            rec.drain(s.ring(), self.vad.as_mut());
            s.ring().seconds()
        } else {
            0.
        }
    }
    fn stop(&mut self) -> Result<(Vec<f32>, Option<Vec<f32>>)> {
        self.listening.store(false, Ordering::Release);
        let (mut stream, rec) = self.active.take().context("not recording")?;
        if let Err(e) = stream.stop() {
            self.log
                .emit(Ui::Warning(crate::text::cannot_stop_microphone(&e)));
            status!(self.log, "{}", crate::text::cannot_stop_microphone(&e));
        }
        if self.verbose
            && let Some(first) = stream.ring().first_us()
        {
            let elapsed = stream.ring().start.duration_since(self.epoch).as_secs_f64()
                + first as f64 / 1e6
                - self.pressed_at;
            status!(self.log, "첫 샘플 {:.1}ms", elapsed * 1000.);
        }
        let (n, lost) = stream.ring().loss();
        if n > 0 {
            status!(self.log, "입력 넘침 {n}회, 링버퍼 손실 {lost} 샘플")
        }
        Ok(rec.finish(stream.ring(), self.vad.as_mut()))
    }
    fn apply(&mut self, effects: Vec<Effect>, settings: &Settings) -> Result<()> {
        for effect in effects {
            match effect {
                Effect::Start => {
                    let before = self.selection.shown.clone();
                    let opened = self.selection.start(&self.probe, &self.open, |msg| {
                        self.log.emit(Ui::Warning(msg.clone()));
                        status!(self.log, "{msg}")
                    });
                    if self.selection.shown != before {
                        self.save_mic()
                    }
                    let s = opened?;
                    if let Some(v) = &mut self.vad {
                        v.reset();
                    }
                    let rate = s.ring().rate;
                    self.active = Some((s, Recording::new(rate)));
                    let warm = self.gpu && win::ac();
                    #[cfg(feature = "measure")]
                    let warm = warm && !crate::measure::no_warm();
                    if warm {
                        self.listening.store(true, Ordering::Release);
                        self.tx.send(Work::Wake)?;
                    }
                }
                Effect::Stop => {
                    if self.active.is_some() {
                        self.stop()?;
                    }
                }
                Effect::Preload => self.tx.send(Work::Preload)?,
                Effect::ListenTranslate => {
                    if let Some((s, rec)) = &self.active {
                        self.log.emit(Ui::ListenTranslate(
                            s.ring().seconds(),
                            rec.level,
                            settings.translate_target(),
                        ))
                    }
                }
                Effect::Submit(released, target) | Effect::Translate(released, target) => {
                    let (audio, probs) = self.stop()?;
                    let requested = matches!(effect, Effect::Translate(..));
                    let translate = if requested {
                        settings.translate_target()
                    } else {
                        None
                    };
                    self.tx.send(Work::Submit(Job {
                        translate,
                        translate_skip: requested && translate.is_none(),
                        audio,
                        probs,
                        released,
                        target,
                        typing: settings.typing,
                        language: settings.language,
                        clean: settings.clean,
                        space: settings.space,
                    }))?;
                }
                Effect::Tap(k) => {
                    win::send(&[Stroke::Down(k.into()), Stroke::Up(k.into())]);
                }
                Effect::Trim => {
                    #[cfg(feature = "measure")]
                    crate::measure::mark("trim", 0);
                    win::trim();
                    self.tx.send(Work::Trim)?;
                }
                Effect::Rejected(kind, name) => {
                    status!(self.log, "{kind}: {name}");
                    self.log.emit(Ui::Status(kind, name));
                }
                Effect::Status(s) => {
                    let info = match s {
                        "capture" if self.capture_toggle => "toggle".into(),
                        "translatekeyset" => {
                            if settings.translate.is_empty() {
                                crate::text::mt_off().into()
                            } else {
                                crate::config::chord_name(&vec![settings.translate.clone()])
                            }
                        }
                        "keyset" => crate::ui::model::hold_name(settings),
                        "chordset" => crate::config::chord_name(&settings.toggle),
                        _ => String::new(),
                    };
                    self.log.emit(Ui::Status(s, info));
                    status!(self.log, "{s}");
                }
                Effect::Listen(chord) => {
                    if let Some((s, rec)) = &self.active {
                        self.log
                            .emit(Ui::Listen(s.ring().seconds(), rec.level, chord.clone()));
                        status!(
                            self.log,
                            "listen {:.1}s RMS {:.3} {}",
                            s.ring().seconds(),
                            rec.level,
                            chord.unwrap_or_default()
                        )
                    }
                }
                Effect::Save(field) => {
                    self.saved.edit(field, settings);
                    self.log.emit(Ui::Edit(field, settings.clone()));
                    let _ = self.updates.send(settings.clone());
                    self.persist(field)
                }
            }
        }
        Ok(())
    }
}
fn cpu_notice() -> &'static str {
    crate::text::using_cpu_run_soritype_once_without()
}

pub(crate) fn custom_runtime(c: &mut Cli, base: &Path) -> Result<Option<&'static str>> {
    select_runtime(
        c,
        base,
        |dir| crate::update::verify::cached_gpu(dir, crate::update::archive::manifest()),
        crate::update::gpu::available,
    )
}

fn select_runtime(
    c: &mut Cli,
    base: &Path,
    ready: impl FnOnce(&Path) -> bool,
    driver: impl FnOnce() -> crate::update::gpu::Driver,
) -> Result<Option<&'static str>> {
    if (c.model.is_some() || c.custom_model.is_some())
        && c.runtime.is_none()
        && !c.list
        && wants_cuda(c)
    {
        let dir = crate::update::gpu::target(base);
        if ready(&dir) {
            c.runtime = Some(dir);
        } else if c.device.is_none() {
            c.device = Some("cpu".into());
            return Ok(driver().check().is_ok().then_some(cpu_notice()));
        } else {
            anyhow::bail!(crate::text::run_soritype_without_arguments_to_prepare());
        }
    }
    Ok(None)
}

fn wants_cuda(c: &Cli) -> bool {
    c.size() == crate::config::ModelSize::Standard
        && crate::runtime::CUDA_SUPPORTED
        && !matches!(c.device.as_deref(), Some("cpu" | "dml"))
}

fn model_path(c: &Cli, dev: Device) -> std::path::PathBuf {
    c.model.clone().unwrap_or_else(|| {
        let p = c.models.join(c.size().folder(dev));
        if dev == Device::Cuda && c.size() == crate::config::ModelSize::Standard && !p.is_dir() {
            c.models.join("fp16")
        } else {
            p
        }
    })
}
fn prepare(c: &Cli, dir: &Path, log: &Reporter) -> Result<(Engine, Vad)> {
    let gpu = wants_cuda(c);
    if c.device.as_deref() == Some("dml") {
        status!(log, "{}", crate::text::directml_unavailable_using_cpu())
    }
    let (env, device) = if gpu {
        match runtime::load_threads(dir, Device::Cuda, c.threads) {
            Ok(env) => (env, Device::Cuda),
            Err(e) if c.model.is_some() => {
                return Err(e).context(crate::text::cannot_load_model_with_cuda());
            }
            Err(e) => {
                log.emit(Ui::Warning(crate::text::gpu_unavailable_using_cpu(&e)));
                status!(log, "{}", crate::text::gpu_unavailable_using_cpu(&e));
                (runtime::load(dir, Device::Cpu)?, Device::Cpu)
            }
        }
    } else {
        (runtime::load(dir, Device::Cpu)?, Device::Cpu)
    };
    std::thread::scope(|scope| {
        let pending = scope.spawn(|| Vad::new(&env, &c.models));
        let open = |dev: Device| -> Result<Engine> {
            let model = model_path(c, dev);
            let mut e = Engine::new(&env, &model, dev, c.threads)?;
            for _ in 0..2 {
                e.warm_up()?;
            }
            if dev == Device::Cuda {
                win::trim();
                e.warm_up()?;
            }
            // Always test the actual session before installing the input hook,
            // including portable, custom paths and CPU fallback after GPU failure.
            crate::answer::validate(crate::answer::measure_pack(&mut e, &model)?)?;
            Ok(e)
        };
        let engine = match open(device) {
            Err(e) if device == Device::Cuda && c.model.is_some() => {
                return Err(e).context(crate::text::cannot_prepare_model_for_cuda());
            }
            Err(e) if device == Device::Cuda => {
                log.emit(Ui::Warning(crate::text::cuda_unavailable_using_cpu(&e)));
                status!(log, "{}", crate::text::cuda_unavailable_using_cpu(&e));
                open(Device::Cpu)?
            }
            result => result?,
        };
        Ok((
            engine,
            pending
                .join()
                .map_err(|_| anyhow::anyhow!("VAD initialization panic"))??,
        ))
    })
}
pub fn run(c: Cli, base: &Path) -> Result<()> {
    run_with(c, base, |_| {})
}
pub fn run_with(c: Cli, base: &Path, connect: impl FnOnce(Sender<Input>)) -> Result<()> {
    drive(c, base, connect, None, None)
}
pub(crate) fn drive(
    mut c: Cli,
    base: &Path,
    connect: impl FnOnce(Sender<Input>),
    ui: Option<Bus>,
    prepared: Option<PortAudio>,
) -> Result<()> {
    STOP.store(false, Ordering::Release);
    let _ = INTERRUPT.1.try_recv();
    c.validate_mode()?;
    let _instance = if ui.is_none() && !c.list {
        Some(win::Instance::acquire()?)
    } else {
        None
    };
    if _instance.is_some()
        && c.model.is_none()
        && let Err(e) = crate::catalog::startup(&mut c, base)
    {
        let _ = writeln!(std::io::stderr(), "{e}");
    }
    c.resolve_size();
    if ui.is_none() && c.custom_model.is_some() {
        c.models = crate::catalog::root(&c.models, c.custom_model.as_deref());
        if !c.list {
            crate::catalog::select_device(&mut c.device, &c.models)?;
        }
    }
    if let Some(message) = custom_runtime(&mut c, base)? {
        let _ = writeln!(std::io::stderr(), "{message}");
    }
    let dir = c.runtime.clone().unwrap_or_else(|| base.join("runtime"));
    if c.list {
        let pa = PortAudio::load(&dir)?;
        for d in pa.devices() {
            let _ = writeln!(
                std::io::stdout(),
                "{} {} (host {}, {} in, {} Hz)",
                d.index,
                d.name,
                d.host,
                d.inputs,
                d.rate
            );
        }
        return Ok(());
    }
    let mut log = Reporter::start()?;
    log.ui = ui.clone();
    if let Some(msg) = &c.language_warning {
        log.send(true, msg.clone());
    }
    let start = Instant::now();
    let saved = Settings::load(&c.settings);
    let mut settings = c.effective(&saved);
    if !settings.translate.is_empty() && !crate::update::translator::ready(&base.join("translator"))
    {
        settings.translate.clear();
        log.emit(Ui::Warning(crate::text::mt_off_warning().into()));
        status!(log, "{}", crate::text::mt_off_warning())
    }
    let ((engine, vad), pa) = std::thread::scope(|scope| -> Result<_> {
        let engine = scope.spawn(|| prepare(&c, &dir, &log));
        let audio = prepared.map_or_else(|| PortAudio::load(&dir), Ok);
        Ok((
            engine
                .join()
                .map_err(|_| anyhow::anyhow!("engine initialization panic"))??,
            audio?,
        ))
    })?;
    let gpu = engine.device() == Device::Cuda;
    let stream_vad = vad.clone();
    let default = pa.default_index();
    let devices = pa.devices();
    let names = audio::names(&devices, default);
    let choice = Choice::resolve(&names, c.mic, settings.mic.clone());
    if default < 0 || !devices.iter().any(|d| d.index == default && d.inputs > 0) {
        log.emit(Ui::Warning(
            crate::text::connect_a_microphone_and_restart().into(),
        ));
        status!(log, "{}", crate::text::connect_a_microphone_and_restart())
    } else if choice.name.is_some() && choice.index.is_none() {
        log.emit(Ui::Warning(
            crate::text::saved_microphone_unavailable_using_the_default().into(),
        ));
        status!(
            log,
            "{}",
            crate::text::saved_microphone_unavailable_using_the_default()
        )
    }
    let c = Arc::new(c);
    let (tx, rx) = unbounded();
    let listening = Arc::new(AtomicBool::new(false));
    let (keys, events) = unbounded();
    let hook = Hook::start(start, settings.clone(), keys.clone())?;
    let feedback = job::Feedback {
        events: keys.clone(),
        log: log.clone(),
    };
    connect(keys.clone());
    let mut mic = Mic {
        saved,
        file: &c.settings,
        updates: hook.updates.clone(),
        verbose: c.verbose,
        capture_toggle: false,
        epoch: start,
        pressed_at: 0.,
        probe: Box::new(|i| pa.probe(i)),
        open: Box::new(|i| -> Result<Box<dyn Capture + '_>> {
            #[cfg(feature = "measure")]
            if crate::measure::active() {
                return Ok(Box::new(crate::measure::Replay::open()?));
            }
            Ok(Box::new(pa.start(i)?))
        }),
        log: log.clone(),
        selection: Selection::new(choice.clone()),
        active: None,
        vad: Some(stream_vad),
        listening: listening.clone(),
        gpu,
        tx,
    };
    let mut ctrl = Control::new(settings.clone(), c.hold, gpu);

    let opts = c.clone();
    let halt = crate::update::http::Cancel::default();
    let token = halt.clone();
    let worker = std::thread::Builder::new()
        .name("asr-output".into())
        .spawn(move || job::worker(feedback, engine, vad, opts, start, rx, listening, token))?;
    unsafe {
        SetConsoleCtrlHandler(Some(interrupt), 1);
    }
    let mut initial = settings.clone();
    initial.mic = choice.name;
    log.emit(Ui::Ready(keys, initial, names, gpu));
    let mut restart = false;
    let mut restore = None;
    status!(
        log,
        "준비됨 {} · {} (종료 Ctrl+C)",
        c.size().label(),
        if gpu { "CUDA" } else { "CPU" }
    );
    // The default panic hook writes synchronously even for caught panics.
    let previous = std::panic::take_hook();
    let errors = log.clone();
    std::panic::set_hook(Box::new(move |p| errors.send(true, p.to_string())));
    while !STOP.load(Ordering::Acquire) && !worker.is_finished() && (!restart || ctrl.listening()) {
        #[cfg(feature = "measure")]
        if crate::measure::stopping() {
            break;
        }
        if !mic.iteration(&mut ctrl, |ctrl, mic| {
            let now = start.elapsed().as_secs_f64();
            let mut deadline = ctrl.deadline(now);
            let watch = ctrl.watch_keys();
            #[cfg(feature = "measure")]
            let watch = watch || crate::measure::active();
            if ctrl.listening() || watch {
                let next = now + if ctrl.listening() { 0.1 } else { 0.25 };
                deadline = Some(next.min(deadline.unwrap_or(next)));
            }
            let timer = deadline.map_or_else(crossbeam_channel::never, |d| {
                crossbeam_channel::after(Duration::from_secs_f64((d - now).max(0.)))
            });
            let key = crossbeam_channel::select_biased! {
                recv(events)->k=>match k {Ok(v)=>Some(v),Err(_)=>return Ok(false)},
                recv(INTERRUPT.1)->_=>return Ok(false),
                recv(timer)->_=>None,
            };
            if matches!(key, Some(Input::Quit)) {
                return Ok(false);
            }
            let world = |ctrl: &Control, seconds| World {
                now: start.elapsed().as_secs_f64(),
                focus: win::focus(),
                pressed: win::hook::without_alt_gr(
                    ctrl.tracked().filter(|&k| win::pressed(k)).collect(),
                ),
                queued: !events.is_empty(),
                seconds,
            };

            if let Some(k) = key {
                let w = world(ctrl, 0.);
                let effects = match k {
                    Input::Key(k) => {
                        let effects = ctrl.event(k, &w);
                        if effects.contains(&Effect::Start) {
                            mic.pressed_at = if ctrl.state == crate::control::State::Pending {
                                ctrl.start
                            } else {
                                k.t
                            }
                        }
                        effects
                    }
                    Input::StopTranslator(done) => {
                        let effects =
                            ctrl.command(crate::control::Command::TranslateKeys(vec![]), w.now);
                        mic.apply(effects, &ctrl.settings)?;
                        mic.tx.send(Work::StopTranslator(done))?;
                        vec![]
                    }
                    Input::RestoreTranslation(keys) => {
                        restore = Some(keys);
                        vec![]
                    }
                    Input::Restart => {
                        restart = true;
                        vec![]
                    }
                    Input::Change(cmd) => {
                        if matches!(cmd, crate::control::Command::CaptureTranslate) {
                            mic.capture_toggle = false;
                        }
                        if let crate::control::Command::Capture(toggle) = &cmd {
                            mic.capture_toggle = *toggle
                        }
                        ctrl.command(cmd, w.now)
                    }
                    Input::Mic(choice) => {
                        mic.request(choice, ctrl.listening());
                        vec![]
                    }
                    Input::Recover => {
                        mic.reset(ctrl);
                        mic.log.emit(Ui::Status("error", "ASR panic".into()));
                        return Ok(true);
                    }
                    Input::Quit => unreachable!(),
                };
                mic.apply(effects, &ctrl.settings)?;
            }
            let w = world(ctrl, mic.drain());
            let effects = ctrl.tick(&w);
            if effects.contains(&Effect::Start) {
                mic.pressed_at = ctrl.start
            }
            mic.apply(effects, &ctrl.settings)?;
            // Setting a key cancels a recording, so wait for it to end.
            if ctrl.state == crate::control::State::Idle
                && let Some(keys) = restore.take()
            {
                let effects = ctrl.command(crate::control::Command::TranslateKeys(keys), w.now);
                mic.apply(effects, &ctrl.settings)?;
            }
            Ok(true)
        }) {
            break;
        }
    }
    if mic.active.is_some() {
        let _ = mic.stop();
    }
    drop(mic);
    if !restart {
        // Quitting leaves the original text on the clipboard instead of waiting.
        halt.stop()
    }
    // The user can still quit while a restart waits for the last text.
    while !worker.is_finished() {
        match events.recv_timeout(Duration::from_millis(20)) {
            Ok(Input::Quit) => halt.stop(),
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
            _ => {}
        }
    }
    let joined = worker.join();
    drop(hook);
    std::panic::set_hook(previous);
    unsafe {
        SetConsoleCtrlHandler(Some(interrupt), 0);
    }
    ensure!(joined.is_ok(), "ASR worker stopped");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::{Effect::*, State};
    struct Fake(Ring);
    impl Capture for Fake {
        fn ring(&self) -> &Ring {
            &self.0
        }
        fn stop(&mut self) -> Result<()> {
            anyhow::bail!("stop failure")
        }
    }
    #[test]
    fn recover_and_persist() -> Result<()> {
        let file = std::env::temp_dir().join(format!("mic-{}.json", std::process::id()));
        let (tx, rx) = unbounded();
        let (updates, changes) = unbounded();
        let (log, lines) = Reporter::channel();
        let mut mic = Mic {
            log,
            probe: Box::new(|_| Ok(())),
            open: Box::new(|_| {
                let ring = Ring::new(16000)?;
                ring.push(&[0.1; 4096], false, 0);
                Ok(Fake(ring))
            }),
            selection: Selection::default(),
            active: None,
            vad: None,
            listening: Arc::default(),
            gpu: false,
            tx,
            saved: Settings::default(),
            file: &file,
            updates,
            verbose: false,
            capture_toggle: false,
            epoch: Instant::now(),
            pressed_at: 0.,
        };
        let mut ctrl = Control::new(
            Settings {
                space: false,
                ..Settings::default()
            },
            0.3,
            false,
        );
        Settings {
            update_checked: 123.,
            ..Settings::default()
        }
        .save(&file)?;
        let choice = |i| Choice {
            index: Some(i),
            name: Some(format!("mic {i}")),
        };
        mic.request(choice(7), false);
        assert_eq!(Settings::load(&file).mic, choice(7).name);
        mic.apply(vec![Start], &ctrl.settings)?;
        ctrl.state = State::Recording;
        mic.request(choice(8), ctrl.listening());
        assert_eq!(mic.selection.current, choice(7));
        assert_eq!(Settings::load(&file).mic, choice(8).name);
        assert!(mic.active.is_some());
        mic.apply(vec![Stop, Start], &ctrl.settings)?;
        assert_eq!(mic.selection.current, choice(8));
        mic.apply(vec![Status("busy"), Submit(1., (1, 2))], &ctrl.settings)?;
        let Work::Submit(job) = rx.try_recv()? else {
            panic!()
        };
        assert_eq!(job.audio, vec![0.1; 4096]);
        assert_eq!(
            lines
                .try_iter()
                .filter(|(_, s)| s.contains("stop failure"))
                .count(),
            2
        );
        ctrl.settings.typing = true;
        mic.apply(vec![Save(Field::Typing)], &ctrl.settings)?;
        assert_eq!(changes.try_recv()?, ctrl.settings);
        let saved = Settings::load(&file);
        assert!(
            saved.space
                && saved.typing
                && saved.update_checked == 123.
                && saved.mic == choice(8).name
        );
        std::fs::remove_file(&file)?;
        let start = |c: &mut Control, m: &mut Mic<'_, Fake>| {
            m.apply(vec![Start], &c.settings)?;
            Ok(true)
        };
        let good = std::mem::replace(&mut mic.open, Box::new(|_| anyhow::bail!("open failure")));
        assert!(mic.iteration(&mut ctrl, start));
        assert_eq!(ctrl.state, State::Combo);
        mic.open = good;
        assert!(mic.iteration(&mut ctrl, start));
        mic.listening.store(true, Ordering::Release);
        ctrl.state = State::Recording;
        mic.probe = Box::new(|_| panic!("adapter panic"));
        assert!(mic.iteration(&mut ctrl, |_, m| {
            m.request(choice(9), false);
            Ok(true)
        }));
        assert!(mic.active.is_none() && !mic.listening.load(Ordering::Acquire));
        assert_eq!(ctrl.state, State::Idle);
        assert!(lines.try_iter().any(|(_, s)| s.contains("panic")));
        mic.probe = Box::new(|_| Ok(()));
        assert!(mic.iteration(&mut ctrl, start) && mic.active.is_some());
        Ok(())
    }
    #[test]
    fn migrated_gpu_model() -> Result<()> {
        let base = Path::new("test-root");
        let mut c = Cli::parse(["--model".into(), "custom gpu".into()], base)?;
        if crate::runtime::CUDA_SUPPORTED {
            let manifest = crate::update::archive::manifest();
            let supported = || crate::update::gpu::Driver {
                version: manifest.driver_min,
                sm: manifest.sm_min,
                build: 0,
            };
            for driver in [
                Default::default(),
                crate::update::gpu::Driver {
                    version: manifest.driver_min - 1,
                    ..supported()
                },
                crate::update::gpu::Driver {
                    sm: manifest.sm_min - 1,
                    ..supported()
                },
            ] {
                assert_eq!(select_runtime(&mut c, base, |_| false, || driver)?, None);
                assert_eq!(c.device.as_deref(), Some("cpu"));
                c.device = None;
            }
            assert_eq!(
                select_runtime(&mut c, base, |_| false, supported)?,
                Some(cpu_notice())
            );
            assert_eq!(c.device.as_deref(), Some("cpu"));
            assert!(c.runtime.is_none());
            assert_eq!(
                select_runtime(&mut c, base, |_| unreachable!(), || unreachable!())?,
                None
            );
            c.device = Some("cuda".into());
            let error = select_runtime(&mut c, base, |_| false, || unreachable!())
                .unwrap_err()
                .to_string();
            for hint in ["인자 없이", "--runtime", "--device cpu"] {
                assert!(error.contains(hint));
            }
            for device in [None, Some("cuda".into())] {
                c.device = device;
                select_runtime(&mut c, base, |_| true, || unreachable!())?;
                assert_eq!(c.runtime.take(), Some(crate::update::gpu::target(base)));
            }
            c.runtime = Some("explicit".into());
            select_runtime(&mut c, base, |_| unreachable!(), || unreachable!())?;
            assert_eq!(c.runtime.take(), Some("explicit".into()));
        }
        c.device = Some("cpu".into());
        select_runtime(&mut c, base, |_| unreachable!(), || unreachable!())?;
        assert!(c.runtime.is_none());
        Ok(())
    }

    #[test]
    fn model_selection() -> Result<()> {
        for (size, id) in [("light", "int4"), ("tiny", "moonshine_tiny")] {
            let c = Cli::parse(
                [
                    "--model-size".into(),
                    size.into(),
                    "--device".into(),
                    "cuda".into(),
                ],
                Path::new("."),
            )?;
            assert!(!wants_cuda(&c));
            assert_eq!(model_path(&c, Device::Cpu), c.models.join(id));
        }
        let mut c = Cli::parse([], Path::new("missing-test-root"))?;
        assert_eq!(model_path(&c, Device::Cuda), c.models.join("fp16"));
        c.model = Some("custom".into());
        assert_eq!(model_path(&c, Device::Cuda), Path::new("custom"));
        Ok(())
    }
}
