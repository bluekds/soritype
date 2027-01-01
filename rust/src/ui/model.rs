use crate::config::ModelSize;
use crate::{
    audio::Choice,
    config::{Keyboard, Settings, chord_name},
    control::Command,
    win::hook::Input,
};
fn model_name(size: ModelSize) -> &'static str {
    match size {
        ModelSize::Standard => crate::text::standard_original(),
        ModelSize::Light => crate::text::light(),
        ModelSize::Tiny => crate::text::tiny(),
    }
}
pub const MT_TO: u16 = 96;
pub const MT: u16 = 97;
pub const CAP_MT: u16 = 131;
pub const DOWNLOAD_MT: u16 = 132;
pub const CANCEL_MT: u16 = 133;
pub const DELETE_MT: u16 = 134;
pub const TERMS: u16 = 135;
#[derive(Default, PartialEq)]
pub enum Translation {
    #[default]
    Missing,
    Checking,
    Downloading(u64),
    Ready,
    Failed(String),
}
impl Translation {
    pub fn busy(&self) -> bool {
        matches!(self, Self::Checking | Self::Downloading(_))
    }
    pub fn label(&self) -> String {
        use crate::text::*;
        if cfg!(target_arch = "aarch64") {
            return mt_arm().into();
        }
        match self {
            Self::Missing => mt_missing().into(),
            Self::Ready => mt_ready().into(),
            Self::Checking => mt_check().into(),
            Self::Downloading(n) => mt_progress(*n),
            Self::Failed(e) => cached(e).into(),
        }
    }
}
pub const SWITCH: u16 = 98;
pub const CAP_SWITCH: u16 = 130;
pub const LANGUAGE: u16 = 99;
pub const SIZE: u16 = 100;
pub const HOLD: u16 = 101;
pub const TOGGLE: u16 = 102;
pub const KEYBOARD: u16 = 103;
pub const MIC: u16 = 104;
pub const DEVICE: u16 = 105;
pub const CAP_HOLD: u16 = 106;
pub const CAP_TOGGLE: u16 = 107;
pub const CLEAN: u16 = 108;
pub const SPACE: u16 = 109;
pub const PASTE: u16 = 110;
pub const TYPE: u16 = 111;
pub const DICT: u16 = 112;
pub const AUTO: u16 = 113;
pub const UPDATES: u16 = 114;
pub const CLOSE: u16 = 115;
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
fn presets() -> [(&'static [u8], &'static str); 6] {
    [
        (&[162], crate::text::left_ctrl()),
        (&[25, 163], crate::text::right_ctrl_including_hanja()),
        (&[21, 165], crate::text::right_alt_including_hangul()),
        (&[161], crate::text::right_shift()),
        (&[145], "Scroll Lock"),
        (&[19], "Pause"),
    ]
}
/// The current default, then the default through 1.12.1.
fn toggles() -> [crate::config::Chord; 2] {
    [Settings::default().toggle, Settings::right_ctrl().toggle]
}
const MODES: [Keyboard; 3] = [Keyboard::Auto, Keyboard::Normal, Keyboard::NoUp];
pub fn hold_name(s: &Settings) -> String {
    chord_name(&vec![s.keys.clone()])
}
pub enum Action {
    Send(Input),
    Dictionary,
    Startup(bool),
    Restart(bool),
    ModelLocked,
    Close,
}
#[derive(Default)]
pub struct SettingsModel {
    pub translation: Translation,
    pub translator_place: Option<crate::translate::Place>,
    pub capture_translation: bool,
    pub values: Settings,
    pub entries: Vec<crate::catalog::Entry>,
    pub selected_id: Option<String>,
    pub offered_gpu: Option<bool>,
    pub fixed_device: Option<bool>,
    pub selection: Option<crate::config::ModelSize>,
    pub preparing: bool,
    pub import_test_failed: bool,
    pub mics: Vec<(i32, String)>,
    pub gpu: bool,
    pub auto: bool,
    pub capture: Option<bool>,
    pub capture_language: bool,
    pub version: Option<String>,
    pub installed: bool,
    pub update: UpdateState,
    pub explicit_model: bool,
    pub gpu_task: String,
    pub loading: bool,
    pub recovering: bool,
    pub update_bytes: Option<u64>,
    pub open: bool,
    pub tab: usize,
    pub(super) picked: [u64; 14],
    pub restarting: Option<bool>,
}
impl SettingsModel {
    pub fn show(&mut self, tab: Option<usize>) {
        if !self.open {
            self.picked = [0; 14];
            self.tab = 0;
        }
        self.open = true;
        if let Some(t) = tab {
            self.tab = t.min(5)
        }
    }
    pub fn close(&mut self) {
        self.open = false;
    }
    pub(super) fn discard_selection(&mut self, original: &str) -> bool {
        if self.preparing || self.restarting.is_some() || self.selection.is_none() {
            return false;
        }
        self.selected_id = self.values.custom_model.clone();
        self.select_size(self.values.model_size, original);
        true
    }
    pub(super) fn select_size(&mut self, target: crate::config::ModelSize, original: &str) {
        self.offered_gpu = None;
        self.selection = (target != self.values.model_size
            || self.selected_id != self.values.custom_model)
            .then_some(target);
        self.gpu_task = if self.selection.is_some() {
            if self.selected_id.is_some() {
                crate::text::apply_custom_model().into()
            } else {
                crate::text::apply(model_name(target))
            }
        } else {
            original.to_owned()
        };
    }
    pub fn language_block(&self) -> Option<&'static str> {
        if self.restarting.is_some() {
            Some(crate::text::restart_language())
        } else if self.loading || self.preparing {
            Some(crate::text::wait_language())
        } else if self.values.model_size == ModelSize::Tiny
            || self.selection == Some(ModelSize::Tiny)
        {
            Some(crate::text::tiny_language())
        } else {
            None
        }
    }
    pub fn sizes(&self) -> &'static [ModelSize] {
        use ModelSize::*;
        if self.values.language.korean() {
            &[Standard, Light, Tiny]
        } else {
            &[Standard, Light]
        }
    }
    pub fn combo(&self, id: u16, now: u64) -> Option<(Vec<String>, usize)> {
        if matches!(id, MT_TO | LANGUAGE) {
            let selected = if id == MT_TO {
                self.values.translate_to
            } else {
                self.values.language
            };
            let choices = crate::language::Language::choices(self.values.language.korean());
            return Some((
                choices
                    .iter()
                    .map(|l| l.name(self.values.language.korean()))
                    .collect(),
                choices.into_iter().position(|l| l == selected)?,
            ));
        }
        if id != MT
            && id != SWITCH
            && id != SIZE
            && now < *self.picked.get(id.checked_sub(HOLD)? as usize)?
        {
            return None;
        }
        let s = &self.values;
        let (mut names, i, extra): (Vec<String>, _, _) = match id {
            SIZE => {
                let mut labels = self
                    .sizes()
                    .iter()
                    .map(|&size| model_name(size).to_owned())
                    .collect::<Vec<_>>();
                let offset = labels.len();
                labels.extend(
                    self.entries
                        .iter()
                        .map(|e| crate::text::custom_name(&e.name)),
                );
                let i = self
                    .entries
                    .iter()
                    .position(|e| Some(&e.id) == self.chosen())
                    .map_or(self.selection.unwrap_or(s.model_size) as usize, |i| {
                        i + offset
                    });
                (labels, Some(i), String::new())
            }
            DEVICE if self.selection.is_some() && self.offered_gpu.is_some() => (
                vec![if self.offered_gpu == Some(true) {
                    "GPU (CUDA)".into()
                } else {
                    "CPU".into()
                }],
                Some(0),
                String::new(),
            ),
            DEVICE if self.fixed_device.is_some() => (
                vec![if self.fixed_device == Some(true) {
                    "GPU (CUDA)".into()
                } else {
                    "CPU".into()
                }],
                Some(0),
                String::new(),
            ),
            MT => (
                std::iter::once(crate::text::mt_off().into())
                    .chain(presets().iter().map(|p| p.1.into()))
                    .collect(),
                if s.translate.is_empty() {
                    Some(0)
                } else {
                    presets()
                        .iter()
                        .position(|p| p.0 == s.translate)
                        .map(|i| i + 1)
                },
                crate::text::custom(chord_name(&vec![s.translate.clone()])),
            ),
            HOLD => (
                presets().iter().map(|p| p.1.into()).collect(),
                presets().iter().position(|p| p.0 == s.keys),
                crate::text::custom(hold_name(s)),
            ),
            SWITCH => (
                vec![crate::text::disabled().into()],
                s.switch_language.is_empty().then_some(0),
                crate::text::custom(chord_name(&s.switch_language)),
            ),
            TOGGLE => {
                let choices = toggles();
                let mut names: Vec<_> = choices.iter().map(chord_name).collect();
                names.push(crate::text::disabled().into());
                (
                    names,
                    if s.toggle.is_empty() {
                        Some(choices.len())
                    } else {
                        choices.iter().position(|c| *c == s.toggle)
                    },
                    crate::text::custom(chord_name(&s.toggle)),
                )
            }
            KEYBOARD => (
                vec![
                    crate::text::automatic_recommended().into(),
                    crate::text::standard_keyboard().into(),
                    crate::text::no_release_signal_for_hangul_or().into(),
                ],
                MODES.iter().position(|x| *x == s.keyboard),
                String::new(),
            ),
            MIC => {
                let mut names = vec![crate::text::windows_default_microphone().into()];
                names.extend(self.mics.iter().map(|p| p.1.clone()));
                let name = s.mic.as_deref().unwrap_or_default();
                (
                    names,
                    if name.is_empty() {
                        Some(0)
                    } else {
                        self.mics.iter().position(|p| p.1 == name).map(|i| i + 1)
                    },
                    crate::text::offline_using_default(name),
                )
            }
            DEVICE => (
                if crate::runtime::CUDA_SUPPORTED
                    && s.model_size == crate::config::ModelSize::Standard
                {
                    vec!["CPU".into(), "GPU (CUDA)".into()]
                } else {
                    vec!["CPU".into()]
                },
                Some(if s.model_size == crate::config::ModelSize::Standard {
                    self.restarting.unwrap_or(self.gpu) as usize
                } else {
                    0
                }),
                String::new(),
            ),
            _ => return None,
        };
        let i = i.unwrap_or_else(|| {
            names.push(extra);
            names.len() - 1
        });
        Some((names, i))
    }
    pub fn sync_check(&self, id: u16, now: u64) -> Option<bool> {
        (now >= *self.picked.get(id.checked_sub(HOLD)? as usize)?).then(|| self.checked(id))
    }
    pub fn checked(&self, id: u16) -> bool {
        match id {
            AUTO => self.auto,
            UPDATES => self.values.update_check,
            CLEAN => self.values.clean,
            SPACE => self.values.space && !self.values.language.separator().is_empty(),
            TYPE => self.values.typing,
            PASTE => !self.values.typing,
            _ => false,
        }
    }
    pub fn caption(&self, id: u16) -> &'static str {
        if self.capture.is_some()
            && (if self.capture_translation {
                id == CAP_MT
            } else if self.capture_language {
                id == CAP_SWITCH
            } else {
                id != CAP_MT && id != CAP_SWITCH && self.capture == Some(id == CAP_TOGGLE)
            })
        {
            crate::text::press_keys_now()
        } else {
            crate::text::set_shortcut()
        }
    }
    pub fn change(&mut self, id: u16, i: usize, now: u64) -> Option<Action> {
        let on = i != 0;
        let cmd = |x| Action::Send(Input::Change(x));
        let a = match id {
            SWITCH if i == 0 => cmd(Command::DisableLanguage),
            MT_TO if self.translation == Translation::Ready => cmd(Command::TranslateTo(
                *crate::language::Language::choices(self.values.language.korean()).get(i)?,
            )),
            MT if self.translation == Translation::Ready => {
                cmd(Command::TranslateKeys(if i == 0 {
                    vec![]
                } else {
                    presets().get(i - 1)?.0.to_vec()
                }))
            }
            CAP_MT if self.translation == Translation::Ready => cmd(Command::CaptureTranslate),
            CAP_SWITCH => cmd(Command::CaptureLanguage),
            LANGUAGE if self.language_block().is_none() => cmd(Command::Language(
                *crate::language::Language::choices(self.values.language.korean()).get(i)?,
            )),
            HOLD => cmd(Command::Keys(presets().get(i)?.0.to_vec())),
            TOGGLE if i <= toggles().len() => cmd(Command::Chord(
                toggles().into_iter().nth(i).unwrap_or_default(),
            )),
            KEYBOARD => cmd(Command::Keyboard(*MODES.get(i)?)),
            MIC => {
                let c = if i == 0 {
                    Choice::default()
                } else {
                    let (index, name) = self.mics.get(i - 1)?;
                    Choice {
                        index: Some(*index),
                        name: Some(name.clone()),
                    }
                };
                Action::Send(Input::Mic(c))
            }
            DEVICE
                if crate::runtime::CUDA_SUPPORTED
                    && i < 2
                    && self.fixed_device.is_none()
                    && on != self.gpu
                    && self.restarting.is_none() =>
            {
                if self.explicit_model {
                    return Some(Action::ModelLocked);
                }
                self.restarting = Some(on);
                Action::Restart(on)
            }
            CAP_HOLD | CAP_TOGGLE => cmd(Command::Capture(id == CAP_TOGGLE)),
            CLEAN => cmd(Command::Clean(on)),
            SPACE => cmd(Command::Space(on)),
            TYPE | PASTE => cmd(Command::Typing(id == TYPE)),
            UPDATES => cmd(Command::Updates(on)),
            AUTO => Action::Startup(on),
            DICT => Action::Dictionary,
            CLOSE => Action::Close,
            _ => return None,
        };
        if id == TYPE || id == PASTE {
            for radio in [TYPE, PASTE] {
                self.picked[(radio - HOLD) as usize] = now + 600;
            }
        }
        if (HOLD..=UPDATES).contains(&id) {
            self.picked[(id - HOLD) as usize] = now + 600
        }
        Some(a)
    }
    pub fn update_text(&self) -> String {
        let ver = self.version.as_deref().unwrap_or_default();
        match &self.update {
            UpdateState::Idle(when) => crate::update::state::when(*when)
                .map_or(crate::text::no_checks_yet().into(), |t| {
                    crate::text::last_checked(t)
                }),
            UpdateState::Checking => crate::text::checking().into(),
            UpdateState::Latest(when) => crate::text::up_to_date(
                crate::update::state::when(*when).map_or(String::new(), crate::text::checked),
            ),
            UpdateState::Available(error) => crate::text::is_available(
                ver,
                error.as_ref().map_or(String::new(), |s| format!("\n{s}")),
            ),
            UpdateState::Downloading(p) => crate::text::downloading(ver, p.min(&100)),
            UpdateState::Installing => crate::text::installing_soritype_will_restart_shortly(ver),
            UpdateState::Failed(error) => crate::text::check_failed(error),
        }
    }
    pub fn update_buttons(&self, connected: bool) -> [bool; 3] {
        [
            connected
                && !matches!(
                    self.update,
                    UpdateState::Checking | UpdateState::Downloading(_) | UpdateState::Installing
                ),
            connected
                && self.installed
                && !self.translation.busy()
                && matches!(self.update, UpdateState::Available(_)),
            connected && self.version.is_some(),
        ]
    }
    pub fn update_hint(&self) -> String {
        if self.installed
            && let Some(n) = self.update_bytes
        {
            return crate::text::about_mb_the_app_restarts_automatically(n.div_ceil(1_000_000));
        }
        if self.installed {
            crate::text::the_app_restarts_automatically_and_keeps().into()
        } else {
            crate::text::for_a_source_checkout_run_git().into()
        }
    }
    pub fn engine_ready(&mut self, gpu: bool) {
        self.gpu = gpu;
        self.loading = false;
        self.translator_place = None;
    }
    pub fn translation_label(&self) -> String {
        use crate::{text::*, translate::Place};
        match (&self.translation, self.translator_place) {
            (Translation::Ready, Some(place)) => match place {
                Place::Gpu => mt_on_gpu(),
                Place::Cpu => mt_on_cpu(),
                Place::LowMemory => mt_low_memory(),
            }
            .into(),
            _ => self.translation.label(),
        }
    }
    pub fn chosen(&self) -> Option<&String> {
        if self.selection.is_some() {
            self.selected_id.as_ref()
        } else {
            self.values.custom_model.as_ref()
        }
    }
    pub fn current(&self) -> Option<&crate::catalog::Entry> {
        self.entries
            .iter()
            .find(|e| Some(&e.id) == self.values.custom_model.as_ref())
    }
    pub fn diagnostic_text(&self) -> String {
        let model = if self.explicit_model {
            crate::text::command_line()
        } else if let Some(e) = self.current() {
            if e.source == "Local model" {
                crate::text::custom_folder()
            } else {
                crate::text::custom_hugging_face()
            }
        } else {
            self.values.model_size.label()
        };
        crate::text::diagnostics(
            VERSION,
            model,
            std::env::consts::ARCH,
            self.device(),
            self.values.language.code(),
            self.values.language.ui(),
        )
    }
    pub fn description(&self) -> String {
        if self.explicit_model {
            crate::text::command_line_model().into()
        } else if let Some(e) = self.current() {
            crate::text::custom_name(&e.name)
        } else {
            model_name(self.values.model_size).into()
        }
    }
    pub fn source_label(&self) -> String {
        if self.explicit_model {
            return String::new();
        }
        let Some(e) = self.current() else {
            return String::new();
        };
        let origin = e.source.split_once(" @ ");
        let Some(lang) = e.language else {
            return match origin {
                Some((repo, rev)) => format!("Hugging Face {repo} · {rev}"),
                None => crate::text::added_from_folder_or_zip().into(),
            };
        };
        let ko = crate::text::ko();
        let label = if ko {
            "학습 언어"
        } else {
            "Training language"
        };
        let name = lang.localized_name(ko);
        match origin {
            Some((repo, rev)) => {
                let suffix = if rev.chars().count() > 12 { "…" } else { "" };
                format!("{label}: {name} · {rev:.12}{suffix}\r\nHugging Face {repo}")
            }
            None => format!(
                "{label}: {name}\r\n{}",
                crate::text::added_from_folder_or_zip()
            ),
        }
    }
    pub fn footer(&self) -> String {
        let device = if self.loading {
            crate::text::preparing()
        } else {
            self.device()
        };
        crate::text::footer(VERSION, device, self.description())
    }
    pub fn device(&self) -> &'static str {
        if self.gpu { "GPU" } else { "CPU" }
    }
}

#[derive(Clone, Debug)]
pub enum UpdateState {
    Idle(f64),
    Checking,
    Latest(f64),
    Available(Option<crate::update::state::UpdateError>),
    Downloading(u8),
    Installing,
    Failed(crate::update::state::UpdateError),
}
impl Default for UpdateState {
    fn default() -> Self {
        Self::Idle(0.)
    }
}
#[derive(Default, Debug)]
pub struct Display {
    pub listening: bool,
    pub busy: usize,
    pub text: String,
    pub bar: Option<f32>,
    pub(super) bar_width_text: String,
    listening_seconds: f64,
    toggle_active: bool,
    translation_active: Option<crate::language::Language>,
    language_notice: Option<(String, u64)>,
    pub color: u32,
    pub until: Option<u64>,
}
impl Display {
    pub fn icon(&self) -> usize {
        if self.listening {
            1
        } else if self.busy > 0 {
            2
        } else {
            0
        }
    }
    pub fn listen_translate(
        &mut self,
        seconds: f64,
        level: f32,
        target: Option<crate::language::Language>,
    ) {
        self.listen(seconds, level, None);
        self.translation_active = target;
        let Some(target) = target else { return };
        let lang = target.localized_name(crate::text::ko());
        self.text = crate::text::mt_listen(lang, seconds);
        self.bar_width_text = crate::text::mt_listen(lang, 120.);
    }
    pub fn listen(&mut self, seconds: f64, level: f32, chord: Option<String>) {
        self.listening = true;
        self.translation_active = None;
        self.until = None;
        self.color = 0x4d48e5;
        self.listening_seconds = seconds;
        self.toggle_active = chord.is_some();
        let suffix = chord.map_or(String::new(), crate::text::press_to_stop);
        self.text = crate::text::listening_s(seconds, &suffix);
        self.bar_width_text = crate::text::listening_width(suffix);
        self.bar = Some((level * 12.).powf(0.6).min(1.));
    }
    pub(super) fn language_changed(&mut self, m: &SettingsModel, now: u64) {
        if let Some(toggle) = m.capture {
            self.status("capture", if toggle { "toggle" } else { "hold" }, now);
        } else if self.listening {
            let bar = self.bar;
            if self.translation_active.is_some() {
                self.listen_translate(self.listening_seconds, 0., self.translation_active)
            } else {
                self.listen(
                    self.listening_seconds,
                    0.,
                    self.toggle_active.then(|| chord_name(&m.values.toggle)),
                );
            }
            self.bar = bar;
        } else if self.busy > 0 {
            self.status("cancel", "", now)
        } else {
            self.status("ready", &super::tray::Menu::from(m).ready(), now)
        }
    }
    pub fn expire(&mut self, now: u64) {
        // Keep the recording meter and icon active during a tray change.
        if let Some((text, until)) = &self.language_notice {
            if self.listening && now < *until {
                self.text.clone_from(text);
                self.bar_width_text.clone_from(text);
            } else {
                self.language_notice = None;
            }
        }
        if self.until.is_some_and(|t| t <= now) {
            self.status("cancel", "", now)
        }
    }
    pub fn status(&mut self, kind: &str, info: &str, now: u64) {
        self.status_for(kind, info, now, "")
    }
    pub fn status_for(&mut self, kind: &str, info: &str, now: u64, lang: &str) {
        const GOLD: u32 = 0x24a5f5;
        const BLUE: u32 = 0xea663d;
        const GREEN: u32 = 0x8ac34c;
        const GRAY: u32 = 0x8b8b8b;
        if matches!(
            kind,
            "done"
                | "pasted"
                | "typed"
                | "nospeech"
                | "moved"
                | "held"
                | "lost"
                | "blocked"
                | "jobfail"
                | "translated"
                | "translatefail"
                | "translateskip"
        ) {
            self.busy = self.busy.saturating_sub(1);
        }
        if kind == "busy" {
            self.busy += 1;
        }
        if matches!(kind, "busy" | "cancel" | "error" | "capture") {
            self.listening = false
        }
        if self.listening {
            if kind == "languageinfo" {
                self.language_notice = Some((info.into(), now + 2000));
            }
            return;
        }
        self.bar = None;
        let (text, color, ms): (String, u32, u64) = if kind == "busy"
            || (kind == "cancel" && self.busy > 0)
        {
            (crate::text::transcribing().into(), GOLD, 0)
        } else {
            match kind {
                "translating" => (crate::text::mt_busy(lang), GOLD, 0),
                "translated" => {
                    let mut short = info.chars().take(40).collect::<String>();
                    if info.chars().nth(40).is_some() {
                        short.push('…')
                    }
                    (crate::text::mt_done(lang, &short), GREEN, 4000)
                }
                "translatefail" => (crate::text::mt_failed().into(), GOLD, 4000),
                "translateskip" => (crate::text::mt_skip().into(), GOLD, 4000),
                "translatekeyset" => (format!("{} · {info}", crate::text::mt_key()), GREEN, 2500),
                "cancel" => (String::new(), 0, 0),
                "ready" => (crate::text::ready(info), BLUE, 4000),
                "done" | "typed" | "pasted" => (crate::text::text_inserted().into(), GREEN, 600),
                "nospeech" => (crate::text::no_speech_detected().into(), GRAY, 900),
                "moved" => (
                    crate::text::window_changed_paste_with_ctrl_v().into(),
                    GOLD,
                    3000,
                ),
                "held" => (
                    crate::text::key_held_down_paste_with_ctrl().into(),
                    GOLD,
                    3000,
                ),
                "blocked" => (
                    crate::text::cannot_type_here_copied_to_clipboard().into(),
                    GOLD,
                    3000,
                ),
                "lost" => (
                    crate::text::cannot_type_or_copy_text().into(),
                    0x4d48e5,
                    4000,
                ),
                "languageinfo" => (info.into(), GREEN, 2000),
                "nohistory" => (crate::text::no_history().into(), GOLD, 2200),
                "recentcopied" => (crate::text::recent_copied().into(), GREEN, 2500),
                "capture" => (
                    if info == "toggle" {
                        crate::text::press_one_or_two_keys_to()
                    } else {
                        crate::text::press_a_shortcut_key_esc_cancels()
                    }
                    .into(),
                    BLUE,
                    0,
                ),
                "capturebad" => (crate::text::types_text_choose_another_key(info), GOLD, 0),
                "shortcutconflict" => (crate::text::is_in_use_choose_another_key(info), GOLD, 3000),
                "capturesame" => (crate::text::is_in_use_choose_another_key(info), GOLD, 0),
                "capturecancel" => (crate::text::shortcut_change_canceled().into(), GRAY, 1200),
                "keyset" => (crate::text::hold_to_talk(info), GREEN, 2500),
                "chordset" => (
                    if info == crate::text::off() {
                        crate::text::toggle_disabled().into()
                    } else {
                        crate::text::press_to_start_or_stop(info)
                    },
                    GREEN,
                    3000,
                ),
                _ => (
                    crate::text::error(info.chars().take(26).collect::<String>()),
                    GRAY,
                    3000,
                ),
            }
        };
        self.text = text;
        self.color = color;
        self.until = (ms > 0).then_some(now + ms)
    }
}
