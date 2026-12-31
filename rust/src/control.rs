//! Deterministic hook classification and control. All times are monotonic seconds.
use crate::config::{Chord, Keyboard, Settings, chord_name, group, hotkey};
use std::collections::{BTreeMap, BTreeSet};
pub type Focus = (usize, usize);
pub const MODS: [u8; 8] = [160, 161, 162, 163, 164, 165, 91, 92];
fn menu(v: u8) -> bool {
    matches!(v, 18 | 164 | 165 | 91 | 92)
}
fn special(v: u8) -> bool {
    matches!(v, 21 | 25)
}
/// Any mouse button or wheel while a left modifier is the hold key (VK_LBUTTON).
pub const MOUSE: u8 = 1;
/// Everyday shortcuts and Ctrl+click start with these keys, so holding one to talk
/// must not open the microphone at once and must give way to the mouse.
pub fn everyday(k: u8) -> bool {
    matches!(k, 160 | 162 | 164)
}
/// Longer than the gap in a normal Ctrl+C, shorter than the hold time.
const OPEN: f64 = 0.15;
#[derive(Clone, Copy, Debug)]
pub struct Repeat {
    pub delay: f64,
    pub every: f64,
}
impl Default for Repeat {
    fn default() -> Self {
        Self::spi(1, 31)
    }
}
impl Repeat {
    pub fn spi(d: u32, s: u32) -> Self {
        Self {
            delay: 0.25 * (d.min(3) + 1) as f64,
            every: 1. / (2.5 + s.min(31) as f64 * 27.5 / 31.),
        }
    }
    fn gap(self) -> f64 {
        (3. * self.every).clamp(0.08, 0.15)
    }
    fn wait(self) -> f64 {
        1.2 * self.delay + 0.15
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Down,
    Up,
    First,
    Repeat,
}
#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub k: u8,
    pub kind: Kind,
    pub t: f64,
    pub focus: Focus,
    pub noup: bool,
    pub repeat: Repeat,
}
#[derive(Default)]
pub struct Classifier {
    seen: BTreeSet<(u8, u32)>,
    last: BTreeMap<u8, (f64, Kind)>,
    repeat: Repeat,
}
#[derive(Clone, Copy)]
pub struct Raw {
    pub k: u8,
    pub down: bool,
    pub scan: u32,
    pub t: f64,
}
impl Classifier {
    pub fn classify(
        &mut self,
        r: Raw,
        s: &Settings,
        spi: impl FnOnce() -> Repeat,
        focus: impl FnOnce() -> Focus,
    ) -> (Key, bool) {
        let Raw { k, down, scan, t } = r;
        let mut kind = if down { Kind::Down } else { Kind::Up };
        let mut suppress = false;
        let mut noup = false;
        if special(k) {
            if !down {
                self.seen.insert((k, scan));
                self.last.remove(&k);
            } else {
                noup = match s.keyboard {
                    Keyboard::Normal => false,
                    Keyboard::NoUp => true,
                    Keyboard::Auto => matches!(scan, 241 | 242) && !self.seen.contains(&(k, scan)),
                };
                let mut what = Kind::Down;
                if let Some(&(prev, pk)) = self
                    .last
                    .get(&k)
                    .filter(|(prev, _)| t - prev <= self.repeat.wait())
                {
                    if !noup
                        || (t - prev <= self.repeat.gap()
                            && matches!(pk, Kind::First | Kind::Repeat))
                    {
                        what = Kind::Repeat;
                        suppress = s.hold_key(k);
                        if noup {
                            kind = what
                        }
                    } else if pk != Kind::Repeat && t - prev >= 0.6 * self.repeat.delay {
                        what = Kind::First;
                        kind = what;
                    }
                } else {
                    self.repeat = spi()
                }
                self.last.insert(k, (t, what));
            }
        }
        (
            Key {
                k,
                kind,
                t,
                noup,
                focus: if noup { focus() } else { (0, 0) },
                repeat: self.repeat,
            },
            suppress,
        )
    }
}
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    #[default]
    Idle,
    Pending,
    Recording,
    Toggled,
    Combo,
    Maxed,
    Capture,
}
use crate::config::Field;
use State::*;
#[derive(PartialEq, Debug, Clone)]
pub enum Effect {
    Start,
    Stop,
    Preload,
    Translate(f64, Focus),
    ListenTranslate,
    Submit(f64, Focus),
    Tap(u8),
    Rejected(&'static str, String),
    Status(&'static str),
    Listen(Option<String>),
    Save(Field),
    Trim,
}
use Effect::*;
#[derive(Default)]
pub struct World {
    pub now: f64,
    pub focus: Focus,
    pub pressed: BTreeSet<u8>,
    pub queued: bool,
    pub seconds: f64,
}
pub enum Command {
    CancelCapture,
    Capture(bool),
    CaptureLanguage,
    CaptureTranslate,
    TranslateKeys(Vec<u8>),
    TranslateTo(crate::language::Language),
    DisableLanguage,
    QuickLanguage(Option<crate::language::Language>),
    Keys(Vec<u8>),
    Chord(Chord),
    Keyboard(Keyboard),
    Typing(bool),
    Language(crate::language::Language),
    Clean(bool),
    Space(bool),
    Updates(bool),
}
#[derive(Default)]
pub struct Control {
    pub state: State,
    pub settings: Settings,
    pub hold: f64,
    pub start: f64,
    pub gpu: bool,
    /// The microphone is not open yet although a hold key is down.
    waiting: bool,
    down: BTreeMap<u8, f64>,
    nu: BTreeSet<u8>,
    train: BTreeSet<u8>,
    last: BTreeMap<u8, f64>,
    pending: BTreeMap<u8, (f64, Vec<u8>)>,
    active: u8,
    focus: Option<Focus>,
    candidate: Option<f64>,
    repeat: Repeat,
    next: f64,
    trim: Option<f64>,
    language_capture: bool,
    switching: bool,
    translate_capture: bool,
    toggle_capture: bool,
    cap: Vec<u8>,
    until: f64,
}
impl Control {
    pub fn new(settings: Settings, hold: f64, gpu: bool) -> Self {
        Self {
            settings,
            hold,
            gpu,
            ..Self::default()
        }
    }
    pub fn listening(&self) -> bool {
        matches!(self.state, Pending | Recording | Toggled)
    }
    fn held(&self, k: u8, t: f64) -> bool {
        self.down.get(&k).is_some_and(|at| {
            !self.nu.contains(&k)
                || t - self.last.get(&k).unwrap_or(at)
                    <= if self.train.contains(&k) {
                        self.repeat.gap()
                    } else {
                        self.repeat.wait()
                    }
        })
    }
    fn translating(&self) -> bool {
        self.state != Toggled && self.settings.translate.contains(&self.active)
    }
    fn active_keys(&self) -> &[u8] {
        if self.translating() {
            &self.settings.translate
        } else {
            &self.settings.keys
        }
    }
    fn unseen(&self, w: &World) -> bool {
        let seen = |&k: &u8| {
            if special(k) {
                self.held(k, w.now)
            } else {
                w.pressed.contains(&k)
            }
        };
        let s = &self.settings;
        !w.queued
            && !if matches!(self.state, Combo | Maxed) {
                s.keys.iter().chain(&s.translate).any(seen)
            } else {
                self.active_keys().iter().any(seen)
            }
    }
    /// Another dictation or translation key is still down after a finished press.
    /// Its repeats must not start a recording.
    fn rest(&self, k: u8, t: f64) -> State {
        let s = &self.settings;
        if !s.translate.is_empty()
            && matches!(self.state, Combo | Maxed)
            && s.keys
                .iter()
                .chain(&s.translate)
                .any(|&x| x != k && self.held(x, t))
        {
            Combo
        } else {
            Idle
        }
    }
    fn other_mod(&self, w: &World, chord: bool) -> bool {
        MODS.iter().any(|k| {
            w.pressed.contains(k)
                && !self.active_keys().contains(k)
                && !(chord && self.settings.toggle.iter().flatten().any(|x| x == k))
        })
    }
    fn cancel(&self, out: &mut Vec<Effect>) {
        out.push(Stop);
        if matches!(self.state, Recording | Toggled) {
            out.push(Status("cancel"))
        }
    }
    fn submit(&mut self, t: f64, target: Focus, out: &mut Vec<Effect>) {
        out.push(Status("busy"));
        out.push(if self.translating() {
            Translate(t, target)
        } else {
            Submit(t, target)
        });
        if self.gpu {
            #[cfg(feature = "measure")]
            let delay = crate::measure::trim_delay();
            #[cfg(not(feature = "measure"))]
            let delay = 60.;
            self.trim = Some(t + delay)
        }
    }
    fn release(&mut self, w: &World, out: &mut Vec<Effect>) {
        if self.state == Recording {
            self.submit(
                self.last.get(&self.active).copied().unwrap_or(w.now),
                self.focus.unwrap_or(w.focus),
                out,
            )
        } else {
            self.cancel(out)
        }
        self.down.remove(&self.active);
        self.train.remove(&self.active);
        self.candidate = None;
        self.state = Idle;
    }
    fn resolve(&mut self, w: &World, out: &mut Vec<Effect>) {
        self.candidate = None;
        self.start = self.last.get(&self.active).copied().unwrap_or(w.now);
        self.down.insert(self.active, self.start);
        out.extend([Stop, Start]);
    }
    fn shortcut_conflict(&self, keys: &[u8], toggle: &Chord) -> bool {
        (toggle.len() == 1
            && toggle[0]
                .iter()
                .any(|k| keys.contains(k) || self.settings.translate.contains(k)))
            || crate::config::conflicts(&self.settings.switch_language, keys, toggle)
    }
    pub fn command(&mut self, cmd: Command, now: f64) -> Vec<Effect> {
        let mut out = vec![];
        let edit = match cmd {
            Command::CancelCapture => {
                if self.state == Capture {
                    self.cap.clear();
                    self.state = Idle;
                    out.push(Status("capturecancel"));
                }
                return out;
            }
            Command::TranslateTo(l) => {
                self.settings.translate_to = l;
                Some(Field::TranslateTo)
            }
            Command::Keyboard(k) => {
                self.settings.keyboard = k;
                Some(Field::Keyboard)
            }
            Command::Typing(v) => {
                self.settings.typing = v;
                Some(Field::Typing)
            }
            Command::QuickLanguage(target) => {
                let Some(l) = target
                    .or(self.settings.previous_language)
                    .filter(|l| *l != self.settings.language)
                else {
                    return if target.is_none() {
                        vec![Status("nohistory")]
                    } else {
                        vec![]
                    };
                };
                let mut effects = self.command(Command::Language(l), now);
                effects.push(Status("switched"));
                return effects;
            }
            Command::Language(l) => {
                if self.settings.language != l {
                    self.settings.previous_language = Some(self.settings.language);
                }
                self.settings.language = l;
                Some(Field::Language)
            }
            Command::Clean(v) => {
                self.settings.clean = v;
                Some(Field::Clean)
            }
            Command::Updates(v) => {
                self.settings.update_check = v;
                Some(Field::Updates)
            }
            Command::Space(v) => {
                self.settings.space = v;
                Some(Field::Space)
            }
            Command::DisableLanguage => {
                self.settings.switch_language.clear();
                Some(Field::SwitchLanguage)
            }
            Command::TranslateKeys(ref keys) if self.settings.translation_conflict(keys) => {
                return vec![Rejected("capturesame", chord_name(&vec![keys.clone()]))];
            }
            Command::Keys(ref keys)
                if keys.iter().any(|k| self.settings.translate.contains(k))
                    || self.shortcut_conflict(keys, &self.settings.toggle) =>
            {
                return vec![Rejected("capturesame", chord_name(&vec![keys.clone()]))];
            }
            Command::Chord(ref chord) if self.shortcut_conflict(&self.settings.keys, chord) => {
                return vec![Rejected("capturesame", chord_name(chord))];
            }
            _ => None,
        };
        if let Some(field) = edit {
            return vec![Save(field)];
        }
        self.pending.clear();
        if self.listening() {
            self.cancel(&mut out)
        }
        self.state = Idle;
        match cmd {
            Command::Capture(_) | Command::CaptureLanguage | Command::CaptureTranslate => {
                self.translate_capture = matches!(cmd, Command::CaptureTranslate);
                self.language_capture = matches!(cmd, Command::CaptureLanguage);
                self.state = Capture;
                self.cap.clear();
                self.toggle_capture =
                    !matches!(cmd, Command::Capture(false) | Command::CaptureTranslate);
                self.until = now + 10.;
                out.push(Status(if self.translate_capture {
                    "capturetranslate"
                } else if self.language_capture {
                    "capturelanguage"
                } else {
                    "capture"
                }))
            }
            Command::TranslateKeys(keys) => {
                self.settings.translate = crate::config::sorted(keys);
                out.extend([Status("translatekeyset"), Save(Field::Translate)])
            }
            Command::Keys(keys) => {
                self.settings.keys = crate::config::sorted(keys);
                out.extend([Status("keyset"), Save(Field::Keys)])
            }
            Command::Chord(c) => {
                self.settings.toggle = c.into_iter().map(crate::config::sorted).collect();
                out.extend([Status("chordset"), Save(Field::Toggle)])
            }
            _ => unreachable!(),
        }
        out
    }
    fn capture(&mut self, k: u8, down: bool, fresh: bool, out: &mut Vec<Effect>) {
        if down {
            if !fresh {
                return;
            }
            if k == 27 && self.cap.is_empty() {
                self.state = Idle;
                out.push(Status("capturecancel"));
                return;
            }
            if !hotkey(k) {
                out.push(Rejected("capturebad", chord_name(&vec![vec![k]])));
                return;
            }
            if !self.toggle_capture {
                if self.translate_capture {
                    if self.settings.translation_conflict(&[k]) {
                        out.push(Rejected("capturesame", chord_name(&vec![vec![k]])));
                        return;
                    }
                    self.settings.translate = vec![k];
                    self.state = Combo;
                    out.extend([Status("translatekeyset"), Save(Field::Translate)]);
                    return;
                }
                if self.settings.translate.contains(&k)
                    || self.shortcut_conflict(&[k], &self.settings.toggle)
                {
                    out.push(Rejected("capturesame", chord_name(&vec![vec![k]])));
                    return;
                }
                self.settings.keys = vec![k];
                self.state = Combo;
                out.extend([Status("keyset"), Save(Field::Keys)]);
            } else {
                if menu(k) {
                    out.push(Tap(232))
                }
                if self.cap.len() < 2 && !self.cap.contains(&k) {
                    self.cap.push(k)
                }
            }
        } else if self.toggle_capture && self.cap.contains(&k) {
            let mut chord = Chord::new();
            for key in self.cap.drain(..) {
                let g = group(key);
                if !chord.contains(&g) {
                    chord.push(g)
                }
            }
            if self.language_capture {
                if (chord.len() == 1
                    && chord[0].iter().any(|k| self.settings.translate.contains(k)))
                    || crate::config::conflicts(&chord, &self.settings.keys, &self.settings.toggle)
                {
                    out.push(Rejected("capturesame", chord_name(&chord)));
                } else {
                    self.settings.switch_language = chord;
                    self.state = Combo;
                    out.extend([Save(Field::SwitchLanguage), Status("switchset")]);
                }
                return;
            }
            if self.shortcut_conflict(&self.settings.keys, &chord) {
                out.push(Rejected("capturesame", chord_name(&chord)));
                return;
            }
            self.settings.toggle = chord;
            self.state = Combo;
            out.extend([Status("chordset"), Save(Field::Toggle)]);
        }
    }
    pub fn event(&mut self, key: Key, w: &World) -> Vec<Effect> {
        let mut out = vec![];
        self.handle(key, w, &mut out);
        out
    }
    fn handle(&mut self, key: Key, w: &World, out: &mut Vec<Effect>) {
        let Key {
            k,
            kind,
            t,
            focus,
            noup,
            repeat,
        } = key;
        if k == MOUSE {
            if matches!(self.state, Pending | Recording) && everyday(self.active) {
                self.cancel(out);
                self.state = Combo;
            }
            return;
        }
        self.repeat = repeat;
        let down = kind != Kind::Up;
        if down {
            if noup {
                self.nu.insert(k);
            } else {
                self.nu.remove(&k);
            }
        }
        if self.state == Pending && self.candidate.is_some_and(|c| t > c + repeat.gap()) {
            self.resolve(w, out)
        }
        if noup && down {
            if kind == Kind::First
                && k == self.active
                && self.state == Pending
                && !self.train.contains(&k)
            {
                self.candidate = Some(t);
                self.last.insert(k, t);
                return;
            }
            if kind == Kind::First && self.held(k, t) {
                self.last.insert(k, t);
                let held = self
                    .down
                    .keys()
                    .copied()
                    .filter(|&x| x != k && self.held(x, t))
                    .collect();
                self.pending.insert(k, (t, held));
                return;
            }
            if kind == Kind::Repeat {
                self.pending.remove(&k);
                if !self.down.contains_key(&k) {
                    return;
                }
                self.train.insert(k);
                if self.active == k {
                    self.candidate = None;
                    self.focus = Some(focus);
                }
            } else {
                if k == self.active && matches!(self.state, Pending | Recording) {
                    self.release(w, out)
                }
                self.down.remove(&k);
                self.train.remove(&k);
            }
            self.last.insert(k, t);
        }
        let switch = &self.settings.switch_language;
        let member = |x| switch.iter().flatten().any(|&v| v == x);
        if self.switching && !switch.iter().flatten().any(|&x| self.held(x, t)) {
            self.switching = false;
        }
        let fresh = down && !self.down.contains_key(&k);
        if down {
            self.down.entry(k).or_insert(t);
        } else {
            self.down.remove(&k);
        }
        if self.state == Capture {
            self.capture(k, down, fresh, out);
            return;
        }
        if self.switching {
            if !switch.iter().flatten().any(|&x| self.held(x, t)) {
                self.switching = false;
            }
            return;
        }
        // A chord can use one key from each group.
        let completes = |c: &Chord| {
            fresh
                && c.iter().flatten().any(|&x| x == k)
                && c.iter().all(|g| g.iter().any(|&x| self.held(x, t)))
        };
        if matches!(self.state, Pending | Recording | Combo | Maxed)
            && self.settings.hold_key(k)
            && !self.active_keys().contains(&k)
            && !completes(switch)
            && !completes(&self.settings.toggle)
        {
            if !down {
                if matches!(self.state, Combo | Maxed) {
                    self.state = self.rest(k, t);
                }
                return;
            }
            if matches!(self.state, Pending | Recording) {
                // A Hangul tap has no release and looks held for a while.
                let tapped = self.state == Pending
                    && self.nu.contains(&self.active)
                    && !self.train.contains(&self.active);
                self.cancel(out);
                self.candidate = None;
                self.state = if tapped { Idle } else { Combo };
            }
            if self.state != Idle {
                return;
            }
        }
        if self.state == Idle && !self.settings.translate.is_empty() && self.settings.hold_key(k) {
            self.active = k;
        }
        let switch_hit =
            fresh && member(k) && switch.iter().all(|g| g.iter().any(|&x| self.held(x, t)));
        let recording = matches!(self.state, Recording | Toggled);
        if switch_hit
            && (recording
                || (matches!(self.state, Idle | Pending)
                    && !MODS.iter().any(|x| {
                        w.pressed.contains(x) && !member(*x) && !self.active_keys().contains(x)
                    })))
        {
            // Suppress menu activation and restore Hangul even when dictation continues.
            let mut held = switch
                .iter()
                .flatten()
                .copied()
                .filter(|&x| self.held(x, t));
            if held.clone().any(menu) {
                out.push(Tap(232));
            }
            if held.any(|x| x == 21) {
                out.push(Tap(21));
            }
            if recording {
                return;
            }
            if self.state == Pending {
                out.push(Stop);
            }
            self.state = Idle;
            self.candidate = None;
            self.switching = true;
            out.push(Status("switchrequest"));
            return;
        }
        let chord = &self.settings.toggle;
        let hit = fresh
            && chord.iter().flatten().any(|&x| x == k)
            && chord.iter().all(|g| g.iter().any(|&x| self.held(x, t)));
        if hit
            && (self.state == Toggled
                || (matches!(self.state, Idle | Pending | Recording) && !self.other_mod(w, true)))
        {
            if self.state == Idle || (self.state == Pending && self.waiting) {
                out.push(Start)
            }
            let held = chord
                .iter()
                .flatten()
                .copied()
                .filter(|&x| self.held(x, w.now));
            if held.clone().any(menu) {
                out.push(Tap(232))
            }
            if held.into_iter().any(|x| x == 21) {
                out.push(Tap(21))
            }
            if self.state == Toggled {
                self.submit(t, w.focus, out);
                self.state = Combo
            } else {
                self.state = Toggled;
                self.next = t
            }
            return;
        }
        // A switch key may also complete the toggle chord. Give that chord priority
        // during a recording and leave the active hold key's release intact.
        if down && member(k) && matches!(self.state, Pending | Recording | Toggled) {
            return;
        }
        if self.state == Toggled {
            // Ctrl+Win+arrow and the like: the chord began a Windows shortcut.
            let shortcut = fresh
                && !MODS.contains(&k)
                && !special(k)
                && chord.len() > 1
                && chord.iter().all(|g| {
                    g.iter()
                        .any(|x| MODS.contains(x) && self.down.contains_key(x))
                });
            if shortcut || (fresh && k == 27) {
                self.cancel(out);
                self.state = if shortcut { Combo } else { Idle }
            }
        } else if self.settings.hold_key(k) {
            if down {
                if self.state == Idle {
                    if self.other_mod(w, false)
                        && !(member(k)
                            && MODS.iter().all(|x| {
                                !w.pressed.contains(x)
                                    || member(*x)
                                    || self.active_keys().contains(x)
                            }))
                    {
                        self.state = Combo
                    } else {
                        self.start = t;
                        self.active = k;
                        self.focus = None;
                        if !noup {
                            self.last.remove(&k);
                        }
                        self.candidate = None;
                        self.state = Pending;
                        self.waiting = everyday(k);
                        if !self.waiting {
                            out.push(Start)
                        }
                    }
                }
            } else {
                if self.state == Recording
                    || (self.state == Pending && !self.waiting && t - self.start >= self.hold)
                {
                    self.submit(t, w.focus, out)
                } else if self.state == Pending {
                    self.cancel(out)
                }
                self.state = self.rest(k, t);
            }
        } else if down && matches!(self.state, Pending | Recording) {
            self.cancel(out);
            self.state = Combo
        }
    }
    pub fn deadline(&self, now: f64) -> Option<f64> {
        let gap = self.repeat.gap() + 0.005;
        let d = match self.state {
            Pending => Some(
                self.candidate
                    .map(|t| t + gap)
                    .unwrap_or_else(|| {
                        if self.nu.contains(&self.active)
                            && !self.train.contains(&self.active)
                            && self.start + self.hold <= now
                        {
                            self.start + self.repeat.wait() + 0.005
                        } else if self.waiting && now < self.start + OPEN {
                            self.start + OPEN.min(self.hold)
                        } else {
                            self.start + self.hold
                        }
                    })
                    .min(now + 0.1),
            ),
            Recording if self.nu.contains(&self.active) => Some(
                self.next
                    .min(self.last.get(&self.active).copied().unwrap_or(now) + gap),
            ),
            Recording | Toggled => Some(self.next),
            Capture => Some(if self.cap.iter().any(|k| self.nu.contains(k)) {
                self.until.min(now + 0.05)
            } else {
                self.until
            }),
            Combo | Maxed => Some(now + 0.25),
            Idle => self.trim,
        };
        d.into_iter()
            .chain(self.pending.values().map(|(t, _)| t + gap))
            .min_by(f64::total_cmp)
    }
    pub fn tick(&mut self, w: &World) -> Vec<Effect> {
        let now = w.now;
        let mut out = vec![];
        if !w.queued {
            let expired: Vec<_> = self
                .pending
                .iter()
                .filter_map(|(&k, (t, _))| (now > t + self.repeat.gap()).then_some(k))
                .collect();
            for k in expired {
                let Some((t, held)) = self.pending.remove(&k) else {
                    continue;
                };
                let gone: Vec<_> = held
                    .into_iter()
                    .filter(|x| !self.down.contains_key(x))
                    .collect();
                for &x in &gone {
                    self.down.insert(x, t);
                }
                self.handle(
                    Key {
                        k,
                        t,
                        kind: Kind::Down,
                        noup: self.nu.contains(&k),
                        focus: w.focus,
                        repeat: self.repeat,
                    },
                    w,
                    &mut out,
                );
                for x in gone {
                    if self.down.get(&x) == Some(&t) {
                        self.down.remove(&x);
                    }
                }
            }
        }
        if self.state == Idle && self.trim.is_some_and(|t| now >= t) {
            self.trim = None;
            out.push(Trim)
        }
        if !w.queued {
            let gone: Vec<_> = self
                .down
                .iter()
                .filter_map(|(&k, &t)| {
                    let release = if self.nu.contains(&k) {
                        !self.held(k, now)
                    } else {
                        now - t > 0.5 && !w.pressed.contains(&k)
                    };
                    release.then_some(k)
                })
                .collect();
            for k in gone {
                self.down.remove(&k);
                self.train.remove(&k);
            }
        }
        if self.state == Capture {
            if now >= self.until {
                self.state = Idle;
                out.push(Status("capturecancel"))
            } else if self.toggle_capture
                && !w.queued
                && let Some(&k) = self
                    .cap
                    .iter()
                    .find(|&&k| self.nu.contains(&k) && !self.held(k, now))
            {
                self.capture(k, false, false, &mut out)
            }
            return out;
        }
        if self.state == Pending {
            if !w.queued && self.candidate.is_some_and(|t| now > t + self.repeat.gap()) {
                self.resolve(w, &mut out)
            }
            if self.waiting
                && !w.queued
                && !self.unseen(w)
                && now >= self.start + OPEN.min(self.hold)
            {
                self.waiting = false;
                out.push(Start)
            }
            if now >= self.start + self.hold
                && (!w.queued || self.settings.switch_language.is_empty())
            {
                if self.unseen(w) {
                    self.cancel(&mut out);
                    self.state = Idle
                } else if !self.waiting
                    && (!self.nu.contains(&self.active)
                        || (self.train.contains(&self.active) && self.candidate.is_none()))
                {
                    self.state = Recording;
                    self.next = now;
                    // Not at the key press: Hangul and Ctrl shortcuts would load the model.
                    if self.translating() && self.settings.translate_target().is_some() {
                        out.push(Preload)
                    }
                    if menu(self.active) {
                        out.push(Tap(232))
                    } else if self.active == 21 && !self.nu.contains(&21) {
                        out.push(Tap(21))
                    }
                }
            }
        }
        if self.state == Recording
            && self.nu.contains(&self.active)
            && !w.queued
            && !self.held(self.active, now)
        {
            self.release(w, &mut out);
            return out;
        }
        if matches!(self.state, Toggled | Recording) && now >= self.next {
            self.next = now + 0.1;
            let toggle = self.state == Toggled;
            if !toggle && self.unseen(w) {
                self.cancel(&mut out);
                self.state = Idle
            } else if w.seconds >= 120. {
                self.submit(now, w.focus, &mut out);
                self.state = if toggle { Idle } else { Maxed }
            } else {
                out.push(if self.translating() {
                    ListenTranslate
                } else {
                    Listen(toggle.then(|| chord_name(&self.settings.toggle)))
                })
            }
        } else if matches!(self.state, Combo | Maxed) && self.unseen(w) {
            self.state = Idle
        }
        out
    }
    pub(crate) fn watch_keys(&self) -> bool {
        !self.down.is_empty()
    }
    pub fn tracked(&self) -> impl Iterator<Item = u8> + '_ {
        self.down
            .keys()
            .copied()
            .chain(
                self.settings
                    .keys
                    .iter()
                    .chain(&self.settings.translate)
                    .copied(),
            )
            .chain(MODS)
    }
}

#[test]
fn cancel_only_shortcut_capture() {
    let mut c = Control::default();
    c.command(Command::Capture(true), 0.);
    assert_eq!(
        c.command(Command::CancelCapture, 0.),
        vec![Status("capturecancel")]
    );
    assert_eq!(c.state, Idle);
    c.state = Recording;
    assert!(c.command(Command::CancelCapture, 0.).is_empty());
    assert_eq!(c.state, Recording);
}

#[cfg(test)]
mod language_tests {
    use super::*;
    use crate::language::Language;
    fn press(c: &mut Control, k: u8, kind: Kind, t: f64) -> Vec<Effect> {
        c.event(
            Key {
                k,
                kind,
                t,
                noup: special(k),
                focus: (0, 0),
                repeat: Repeat::default(),
            },
            &World {
                now: t,
                ..Default::default()
            },
        )
    }
    fn control(keys: &[u8]) -> Control {
        Control::new(
            Settings {
                switch_language: keys.iter().map(|&k| group(k)).collect(),
                ..Settings::right_ctrl()
            },
            0.3,
            false,
        )
    }
    #[test]
    fn missed_releases_after_lock() {
        let mut c = control(&[163, 161]);
        assert_eq!(press(&mut c, 163, Kind::Down, 0.), [Start]);
        assert_eq!(
            press(&mut c, 161, Kind::Down, 0.1),
            [Stop, Status("switchrequest")]
        );
        // Neither key-up arrives while the screen is locked.
        c.tick(&World {
            now: 5.,
            ..Default::default()
        });
        assert_eq!(press(&mut c, 163, Kind::Down, 5.1), [Start]);
        assert_eq!(c.state, Pending);
        assert!(press(&mut c, 163, Kind::Up, 5.6).contains(&Submit(5.6, (0, 0))));
    }
    #[test]
    fn recording_masks_switch_keys_without_switching() {
        for state in [Recording, Toggled] {
            for (key, tap) in [(91, 232), (164, 232), (21, 21)] {
                let mut c = control(&[key]);
                c.settings.toggle = vec![group(145)];
                let trigger = if state == Recording { 163 } else { 145 };
                press(&mut c, trigger, Kind::Down, 0.);
                c.tick(&World {
                    now: 0.4,
                    pressed: [trigger].into(),
                    ..Default::default()
                });
                assert_eq!(c.state, state);
                assert_eq!(press(&mut c, key, Kind::Down, 0.5), [Tap(tap)]);
                assert!(press(&mut c, key, Kind::Up, 0.6).is_empty());
                assert_eq!(c.state, state);
                let mut end = press(&mut c, trigger, Kind::Up, 0.7);
                if state == Toggled {
                    end = press(&mut c, trigger, Kind::Down, 0.8);
                }
                assert!(matches!(end.as_slice(), [Status("busy"), Submit(..)]));
            }
        }
    }
    #[test]
    fn preset_conflict_is_not_a_load_error() {
        let old = Settings::parse(r#"{"keys":[145],"toggle":[[145]]}"#);
        assert_eq!(old.keys, [145]);
        assert_eq!(old.toggle, [vec![145]]);
        for cmd in [Command::Keys(vec![145]), Command::Chord(vec![group(145)])] {
            let mut c = control(&[]);
            if matches!(cmd, Command::Keys(_)) {
                c.settings.toggle = old.toggle.clone();
            } else {
                c.settings.keys = old.keys.clone();
            }
            let before = c.settings.clone();
            assert!(matches!(
                c.command(cmd, 0.).as_slice(),
                [Rejected("capturesame", _)]
            ));
            assert_eq!(c.settings, before);
        }
    }
    #[test]
    fn hold_combo_and_queue() {
        let mut c = control(&[163, 161]);
        assert_eq!(press(&mut c, 163, Kind::Down, 0.), [Start]);
        c.tick(&World {
            now: 1.,
            queued: true,
            ..Default::default()
        });
        assert_eq!(c.state, Pending);
        assert_eq!(
            press(&mut c, 161, Kind::Down, 0.1),
            [Stop, Status("switchrequest")]
        );
        for (k, kind) in [
            (161, Kind::Down),
            (163, Kind::Up),
            (163, Kind::Down),
            (161, Kind::Up),
            (163, Kind::Up),
        ] {
            assert!(press(&mut c, k, kind, 1.).is_empty());
        }
        assert_eq!(press(&mut c, 163, Kind::Down, 2.), [Start]);
        c.tick(&World {
            now: 2.4,
            pressed: [163].into(),
            ..Default::default()
        });
        assert_eq!(c.state, Recording);
        assert!(press(&mut c, 161, Kind::Down, 2.5).is_empty());
        assert!(press(&mut c, 161, Kind::Up, 2.6).is_empty());
        assert!(press(&mut c, 163, Kind::Up, 2.7).contains(&Submit(2.7, (0, 0))));
    }
    #[test]
    fn one_shot_and_capture() {
        let mut c = control(&[165]);
        assert_eq!(
            press(&mut c, 21, Kind::Down, 0.),
            [Tap(21), Status("switchrequest")]
        );
        assert!(press(&mut c, 21, Kind::First, 0.5).is_empty());
        assert!(press(&mut c, 21, Kind::Repeat, 0.54).is_empty());
        assert!(
            c.tick(&World {
                now: 1.,
                ..Default::default()
            })
            .is_empty()
        );
        assert_eq!(
            press(&mut c, 165, Kind::Down, 1.1),
            [Tap(232), Status("switchrequest")]
        );
        assert!(press(&mut c, 165, Kind::Down, 1.2).is_empty());
        press(&mut c, 165, Kind::Up, 1.3);
        c.command(Command::CaptureLanguage, 2.);
        press(&mut c, 163, Kind::Down, 2.1);
        assert!(matches!(
            press(&mut c, 163, Kind::Up, 2.2).as_slice(),
            [Rejected("capturesame", _)]
        ));
        assert_eq!(c.state, Capture);
        press(&mut c, 161, Kind::Down, 2.3);
        assert!(press(&mut c, 161, Kind::Up, 2.4).contains(&Save(Field::SwitchLanguage)));
        for cmd in [
            Command::Keys(vec![161]),
            Command::Chord(vec![group(161), group(91)]),
        ] {
            assert!(matches!(
                c.command(cmd, 3.).as_slice(),
                [Rejected("capturesame", _)]
            ));
        }
        assert!(crate::config::conflicts(
            &vec![group(91), group(161)],
            &[],
            &vec![group(92)]
        ));
    }
    #[test]
    fn toggled_and_history() {
        let mut c = control(&[161]);
        assert_eq!(
            c.command(Command::QuickLanguage(None), 0.),
            [Status("nohistory")]
        );
        let ko = c.settings.language;
        let en = Language::parse("en").unwrap();
        c.command(Command::Language(en), 0.);
        for expected in [ko, en] {
            c.command(Command::QuickLanguage(None), 0.);
            assert_eq!(c.settings.language, expected);
        }
        press(&mut c, 163, Kind::Down, 0.);
        press(&mut c, 91, Kind::Down, 0.1);
        press(&mut c, 91, Kind::Up, 0.2);
        assert_eq!(c.state, Toggled);
        assert!(press(&mut c, 161, Kind::Down, 0.3).is_empty());
        press(&mut c, 161, Kind::Up, 0.4);
        assert!(press(&mut c, 91, Kind::Down, 0.5).contains(&Submit(0.5, (0, 0))));
    }
    #[test]
    fn saved_pair_and_overrides() {
        use crate::config::Cli;
        let old = Settings::parse(r#"{"language":"en"}"#);
        assert!(old.previous_language.is_none() && old.switch_language.is_empty());
        for v in [
            "false",
            "[[161],[]]",
            "[[91,92]]",
            "[[25,163]]",
            "[[161],[161]]",
            "[[65]]",
        ] {
            let parsed = Settings::parse(&format!(
                r#"{{"language":"en","previous_language":42,"switch_language":{v}}}"#
            ));
            assert_eq!(parsed, old);
        }
        let dir = std::env::temp_dir();
        let path = dir.join(format!("switch-language-{}.json", std::process::id()));
        let mut saved = old.clone();
        saved.switch_language = vec![group(161)];
        saved.save(&path).unwrap();
        let cli = Cli::parse(["--lang=ja".into()], &dir).unwrap();
        let mut c = Control::new(cli.effective(&saved), 0.3, false);
        c.settings.save_edit(&path, Field::Typing).unwrap();
        assert_eq!(Settings::load(&path), saved);
        c.command(Command::Language(Language::default()), 0.);
        c.settings.save_edit(&path, Field::Language).unwrap();
        let read = Settings::load(&path);
        assert_eq!(read.previous_language, Language::parse("ja"));
        assert_eq!(read.language.code(), "ko");
        assert_eq!(read.switch_language, saved.switch_language);
        assert_eq!(cli.effective(&read).previous_language, Some(read.language));
        assert!(
            Cli::parse(["--console".into()], &dir)
                .unwrap()
                .effective(&saved)
                .switch_language
                .is_empty()
        );
        std::fs::remove_file(path).unwrap();
    }
}
