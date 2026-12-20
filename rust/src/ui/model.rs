use crate::config::ModelSize;
use crate::{
    audio::Choice,
    config::{Keyboard, Settings, chord_name},
    control::Command,
    win::hook::Input,
};
fn model_name(size: ModelSize) -> &'static str {
    match size {
        ModelSize::Standard => "표준 · 원본",
        ModelSize::Light => "경량",
        ModelSize::Tiny => "초경량",
    }
}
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
const PRESETS: [(&[u8], &str); 5] = [
    (&[25, 163], "오른쪽 Ctrl (한자 키로 잡히는 경우 포함)"),
    (&[21, 165], "오른쪽 Alt (한/영 키로 잡히는 경우 포함)"),
    (&[161], "오른쪽 Shift"),
    (&[145], "Scroll Lock"),
    (&[19], "Pause"),
];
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
            self.tab = t.min(4)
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
                "내 모델 적용".into()
            } else {
                format!("{} 적용", model_name(target))
            }
        } else {
            original.to_owned()
        };
    }
    pub fn combo(&self, id: u16, now: u64) -> Option<(Vec<String>, usize)> {
        if id != SIZE && now < *self.picked.get(id.checked_sub(HOLD)? as usize)? {
            return None;
        }
        let s = &self.values;
        let (mut names, i, extra): (Vec<String>, _, _) = match id {
            SIZE => {
                let mut labels = [ModelSize::Standard, ModelSize::Light, ModelSize::Tiny]
                    .map(|size| model_name(size).to_owned())
                    .to_vec();
                labels.extend(self.entries.iter().map(|e| format!("내 모델 · {}", e.name)));
                let i = self
                    .entries
                    .iter()
                    .position(|e| Some(&e.id) == self.chosen())
                    .map_or(self.selection.unwrap_or(s.model_size) as usize, |i| i + 3);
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
            HOLD => (
                PRESETS.iter().map(|p| p.1.into()).collect(),
                PRESETS.iter().position(|p| p.0 == s.keys),
                format!("{} (직접 지정)", hold_name(s)),
            ),
            TOGGLE => {
                let d = Settings::default().toggle;
                (
                    vec![chord_name(&d), "쓰지 않음".into()],
                    if s.toggle == d {
                        Some(0)
                    } else if s.toggle.is_empty() {
                        Some(1)
                    } else {
                        None
                    },
                    format!("{} (직접 지정)", chord_name(&s.toggle)),
                )
            }
            KEYBOARD => (
                vec![
                    "자동 (추천)".into(),
                    "일반 키보드".into(),
                    "한/영·한자 키에서 뗌 신호가 없는 키보드".into(),
                ],
                MODES.iter().position(|x| *x == s.keyboard),
                String::new(),
            ),
            MIC => {
                let mut names = vec!["Windows 기본 마이크".into()];
                names.extend(self.mics.iter().map(|p| p.1.clone()));
                let name = s.mic.as_deref().unwrap_or_default();
                (
                    names,
                    if name.is_empty() {
                        Some(0)
                    } else {
                        self.mics.iter().position(|p| p.1 == name).map(|i| i + 1)
                    },
                    format!("{name} (연결 안 됨 · 기본 마이크로 듣는 중)"),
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
            SPACE => self.values.space,
            TYPE => self.values.typing,
            PASTE => !self.values.typing,
            _ => false,
        }
    }
    pub fn caption(&self, id: u16) -> &'static str {
        if self.capture == Some(id == CAP_TOGGLE) {
            "지금 키를 누르세요…"
        } else {
            "누르는 키로 지정…"
        }
    }
    pub fn change(&mut self, id: u16, i: usize, now: u64) -> Option<Action> {
        let on = i != 0;
        let cmd = |x| Action::Send(Input::Change(x));
        let a = match id {
            HOLD => cmd(Command::Keys(PRESETS.get(i)?.0.to_vec())),
            TOGGLE if i <= 1 => cmd(Command::Chord(if on {
                vec![]
            } else {
                Settings::default().toggle
            })),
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
            UpdateState::Idle(when) => when
                .as_ref()
                .map_or("아직 확인하지 않았습니다.".into(), |t| {
                    format!("마지막 확인: {t}")
                }),
            UpdateState::Checking => "확인하는 중…".into(),
            UpdateState::Latest(when) => format!(
                "없습니다. 지금 버전이 최신입니다{}.",
                when.as_ref()
                    .map_or(String::new(), |t| format!("({t} 확인)"))
            ),
            UpdateState::Available(error) => format!(
                "{ver} 이 나왔습니다.{}",
                error.as_ref().map_or(String::new(), |s| format!("\n{s}"))
            ),
            UpdateState::Downloading(p) => format!("{ver} 을 받는 중… {}%", p.min(&100)),
            UpdateState::Installing => {
                format!("{ver} 설치를 시작했습니다. soritype 이 잠깐 꺼졌다가 다시 켜집니다.")
            }
            UpdateState::Failed(error) => format!("확인하지 못했습니다: {error}"),
        }
    }
    pub fn update_buttons(&self, connected: bool) -> [bool; 3] {
        [
            connected
                && !matches!(
                    self.update,
                    UpdateState::Checking | UpdateState::Downloading(_) | UpdateState::Installing
                ),
            connected && self.installed && matches!(self.update, UpdateState::Available(_)),
            connected && self.version.is_some(),
        ]
    }
    pub fn update_hint(&self) -> String {
        if self.installed
            && let Some(n) = self.update_bytes
        {
            return format!(
                "약 {} MB를 받습니다. 업데이트 후 자동으로 다시 시작합니다. 설정·바꾸기 사전·모델은 유지합니다.",
                n.div_ceil(1_000_000)
            );
        }
        if self.installed {
            "업데이트 후 자동으로 다시 시작합니다. 설정·바꾸기 사전·모델은 유지합니다.".into()
        } else {
            "저장소에서 쓰고 있다면 git pull 후 setup.cmd를 실행하세요.".into()
        }
    }
    pub fn engine_ready(&mut self, gpu: bool) {
        self.gpu = gpu;
        self.loading = false;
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
            "명령줄 지정"
        } else if let Some(e) = self.current() {
            if e.source == "Local model" {
                "내 모델(폴더)"
            } else {
                "내 모델(Hugging Face)"
            }
        } else {
            self.values.model_size.label()
        };
        format!(
            "soritype {VERSION} · {} · {model} · 음성 인식: {}",
            std::env::consts::ARCH,
            self.device()
        )
    }
    pub fn description(&self) -> String {
        if self.explicit_model {
            "명령줄에서 지정한 모델".into()
        } else if let Some(e) = self.current() {
            format!("내 모델 · {}", e.name)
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
        match e.source.split_once(" @ ") {
            Some((repo, rev)) => format!("Hugging Face {repo} · {rev}"),
            None => "폴더 또는 ZIP에서 추가".into(),
        }
    }
    pub fn footer(&self) -> String {
        let device = if self.loading {
            "준비 중"
        } else {
            self.device()
        };
        format!(
            "soritype {VERSION} · {} · 음성 인식: {device}",
            self.description()
        )
    }
    pub fn device(&self) -> &'static str {
        if self.gpu { "GPU" } else { "CPU" }
    }
}

#[derive(Clone, Debug)]
pub enum UpdateState {
    Idle(Option<String>),
    Checking,
    Latest(Option<String>),
    Available(Option<String>),
    Downloading(u8),
    Installing,
    Failed(String),
}
impl Default for UpdateState {
    fn default() -> Self {
        Self::Idle(None)
    }
}
#[derive(Default, Debug)]
pub struct Display {
    pub listening: bool,
    pub busy: usize,
    pub text: String,
    pub bar: Option<f32>,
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
    pub fn listen(&mut self, seconds: f64, level: f32, chord: Option<String>) {
        self.listening = true;
        self.until = None;
        self.color = 0x4d48e5;
        self.text = format!(
            "듣는 중  {seconds:4.1}s{}",
            chord.map_or(String::new(), |c| format!("  · {c} 다시 누르면 끝"))
        );
        self.bar = Some((level * 12.).powf(0.6).min(1.));
    }
    pub fn expire(&mut self, now: u64) {
        if self.until.is_some_and(|t| t <= now) {
            self.status("cancel", "", now)
        }
    }
    pub fn status(&mut self, kind: &str, info: &str, now: u64) {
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
            return;
        }
        self.bar = None;
        let (text, color, ms): (String, u32, u64) =
            if kind == "busy" || (kind == "cancel" && self.busy > 0) {
                ("받아쓰는 중…".into(), GOLD, 0)
            } else {
                match kind {
                    "cancel" => (String::new(), 0, 0),
                    "ready" => (format!("받아쓰기 준비됨 · {info}"), BLUE, 4000),
                    "done" | "typed" | "pasted" => ("입력했습니다".into(), GREEN, 600),
                    "nospeech" => ("말소리가 없어요".into(), GRAY, 900),
                    "moved" => (
                        "창이 바뀌어 클립보드에 넣었어요 (Ctrl+V)".into(),
                        GOLD,
                        3000,
                    ),
                    "held" => (
                        "키가 눌려 있어 클립보드에 넣었어요 (Ctrl+V)".into(),
                        GOLD,
                        3000,
                    ),
                    "blocked" => (
                        "이 창에는 입력할 수 없어요 · 클립보드에 넣음".into(),
                        GOLD,
                        3000,
                    ),
                    "lost" => ("입력도 클립보드 저장도 못 했어요".into(), 0x4d48e5, 4000),
                    "capture" => (
                        if info == "toggle" {
                            "켜고 끄기에 쓸 키를 누르세요 (1~2개 함께)  (Esc 취소)"
                        } else {
                            "단축키로 쓸 키를 누르세요  (Esc 취소)"
                        }
                        .into(),
                        BLUE,
                        0,
                    ),
                    "capturebad" => (
                        format!("{info} 은(는) 글자가 입력돼 못 써요 · 다른 키"),
                        GOLD,
                        0,
                    ),
                    "capturesame" => (
                        format!("{info} 은(는) 다른 모드에서 쓰는 키예요 · 다른 키"),
                        GOLD,
                        0,
                    ),
                    "capturecancel" => ("단축키 변경 취소".into(), GRAY, 1200),
                    "keyset" => (format!("단축키: {info} 길게 누르고 말하기"), GREEN, 2500),
                    "chordset" => (
                        if info == "끔" {
                            "켜고 끄기 모드 끔".into()
                        } else {
                            format!("켜고 끄기: {info} 한 번 누르면 시작, 다시 누르면 끝")
                        },
                        GREEN,
                        3000,
                    ),
                    _ => (
                        format!("오류: {}", info.chars().take(26).collect::<String>()),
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
