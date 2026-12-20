use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

static SAVE_LOCK: Mutex<()> = Mutex::new(());
pub type Chord = Vec<Vec<u8>>;
pub fn hotkey(k: u8) -> bool {
    !matches!(k,0..=2|4..=6|8|9|13|27|32|46|0x25..=0x28|0x30..=0x5a|0x60..=0x6f|0xba..=0xe2)
}
pub fn group(k: u8) -> Vec<u8> {
    match k {
        0xa3 | 25 => vec![25, 0xa3],
        0xa5 | 21 => vec![21, 0xa5],
        91 | 92 => vec![91, 92],
        _ => vec![k],
    }
}
pub fn chord_name(c: &Chord) -> String {
    if c.is_empty() {
        return "끔".into();
    }
    c.iter()
        .map(|g| match g.as_slice() {
            [25, 163] => "오른쪽 Ctrl".into(),
            [21, 165] => "오른쪽 Alt".into(),
            [91, 92] => "Win".into(),
            _ => g
                .iter()
                .map(|k| match *k {
                    160 => "왼쪽 Shift".into(),
                    162 => "왼쪽 Ctrl".into(),
                    164 => "왼쪽 Alt".into(),
                    91 => "왼쪽 Win".into(),
                    92 => "오른쪽 Win".into(),
                    20 => "Caps Lock".into(),
                    145 => "Scroll Lock".into(),
                    45 => "Insert".into(),
                    36 => "Home".into(),
                    35 => "End".into(),
                    33 => "Page Up".into(),
                    34 => "Page Down".into(),
                    93 => "메뉴 키".into(),
                    44 => "Print Screen".into(),
                    161 => "오른쪽 Shift".into(),
                    163 => "오른쪽 Ctrl".into(),
                    165 => "오른쪽 Alt".into(),
                    19 => "Pause".into(),
                    21 => "한/영".into(),
                    25 => "한자".into(),
                    112..=135 => format!("F{}", k - 111),
                    _ => format!("키 0x{k:02X}"),
                })
                .collect::<Vec<String>>()
                .join(" / "),
        })
        .collect::<Vec<String>>()
        .join(" + ")
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Keyboard {
    #[default]
    Auto,
    Normal,
    NoUp,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelSize {
    #[default]
    Standard,
    Light,
    Tiny,
}
impl ModelSize {
    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "standard" => Ok(Self::Standard),
            "light" => Ok(Self::Light),
            "tiny" => Ok(Self::Tiny),
            _ => bail!("expected standard, light or tiny"),
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Light => "light",
            Self::Tiny => "tiny",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => "Cohere 표준",
            Self::Light => "Cohere 경량 · CPU 전용",
            Self::Tiny => "초경량(Moonshine tiny-ko) · CPU 전용",
        }
    }
    pub fn folder(self, d: crate::runtime::Device) -> &'static str {
        match self {
            Self::Standard => d.folder(),
            Self::Light => "int4",
            Self::Tiny => "moonshine_tiny",
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub model_size: ModelSize,
    pub custom_model: Option<String>,
    pub keys: Vec<u8>,
    pub toggle: Chord,
    pub keyboard: Keyboard,
    pub typing: bool,
    pub clean: bool,
    pub space: bool,
    pub mic: Option<String>,
    pub update_check: bool,
    pub update_checked: f64,
    pub update_notified: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            model_size: ModelSize::Standard,
            custom_model: None,
            keys: group(163),
            toggle: vec![group(163), group(91)],
            keyboard: Keyboard::Auto,
            typing: false,
            clean: true,
            space: true,
            mic: None,
            update_check: true,
            update_checked: 0.,
            update_notified: String::new(),
        }
    }
}
pub(crate) fn sorted(mut v: Vec<u8>) -> Vec<u8> {
    v.sort_unstable();
    v.dedup();
    v
}
fn vks(xs: &Value) -> Option<Vec<u8>> {
    let mut keys = vec![];
    for x in xs.as_array()? {
        let v = match x {
            Value::Bool(_) => continue,
            Value::String(s) => {
                let s = s.trim();
                let digits = s.strip_prefix(['+', '-']).unwrap_or(s);
                if !digits
                    .split('_')
                    .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
                {
                    return None;
                }
                s.replace('_', "").parse::<u8>().unwrap_or_default()
            }
            Value::Number(n) => {
                let Some(v) = n.as_f64().filter(|x| x.is_finite()) else {
                    if n.as_str().contains(['e', 'E', '.']) {
                        return None;
                    } else {
                        continue;
                    }
                };
                if !(1.0..256.).contains(&v) {
                    continue;
                }
                v as u8
            }
            _ => return None,
        };
        if hotkey(v) {
            keys.push(v)
        }
    }
    Some(sorted(keys))
}

// Python accepts these nonstandard numbers. Preserve adjacent valid fields.
// Preserve valid escapes and substitute U+FFFD only for unpaired UTF-16 units.
fn escape_unit(bytes: &[u8]) -> Option<u16> {
    let digits = bytes.get(..6)?.strip_prefix(br"\u")?;
    u16::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()
}
fn parse_json(s: &str) -> Option<Value> {
    if let Ok(v) = serde_json::from_str(s) {
        return Some(v);
    }
    let mut bytes = s.as_bytes().to_vec();
    let mut i = 0;
    let mut quoted = false;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if quoted => match escape_unit(&bytes[i..]) {
                Some(0xd800..=0xdbff)
                    if matches!(escape_unit(&bytes[i + 6..]), Some(0xdc00..=0xdfff)) =>
                {
                    i += 11
                }
                Some(0xd800..=0xdfff) => {
                    bytes[i..i + 6].copy_from_slice(br"\uFFFD");
                    i += 5;
                }
                _ => i += 1,
            },
            b'"' => quoted = !quoted,
            _ if !quoted => {
                for token in ["-Infinity", "Infinity", "NaN"] {
                    if bytes[i..].starts_with(token.as_bytes()) {
                        bytes.splice(i..i + token.len(), *b"null");
                        i += 3;
                        break;
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    serde_json::from_slice(&bytes).ok()
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Field {
    ModelSize,
    Keys,
    Toggle,
    Keyboard,
    Typing,
    Clean,
    Space,
    Mic,
    Updates,
}
impl Settings {
    /// Commit only an explicitly edited field. CLI overrides stay session-local.
    pub fn edit(&mut self, field: Field, current: &Self) {
        match field {
            Field::Keys => self.keys = sorted(current.keys.clone()),
            Field::Toggle => self.toggle = current.toggle.iter().cloned().map(sorted).collect(),
            Field::Keyboard => self.keyboard = current.keyboard,
            Field::Typing => self.typing = current.typing,
            Field::Clean => self.clean = current.clean,
            Field::Space => self.space = current.space,
            Field::Updates => self.update_check = current.update_check,
            Field::ModelSize => {
                self.model_size = current.model_size;
                self.custom_model.clone_from(&current.custom_model);
            }
            Field::Mic => self.mic = current.mic.clone(),
        }
    }
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .map(|s| Self::parse(&s))
            .unwrap_or_default()
    }
    pub fn parse(s: &str) -> Self {
        let mut st = Self::default();
        let Some(v) = parse_json(s.trim_start_matches('\u{feff}')) else {
            return st;
        };
        if let Some(keys) = vks(&v["keys"]).filter(|g| !g.is_empty()) {
            st.keys = keys;
        }
        if let Some(groups) = v["toggle"]
            .as_array()
            .and_then(|a| a.iter().map(vks).collect::<Option<Chord>>())
        {
            st.toggle = groups.into_iter().filter(|g| !g.is_empty()).collect();
        }
        st.keyboard = match v["keyboard"].as_str() {
            Some("normal") => Keyboard::Normal,
            Some("noup") => Keyboard::NoUp,
            _ => Keyboard::Auto,
        };
        st.custom_model = v["custom_model"]
            .as_str()
            .filter(|s| crate::catalog::valid_id(s))
            .map(str::to_owned);
        st.model_size = v["model_size"]
            .as_str()
            .and_then(|s| ModelSize::parse(s).ok())
            .unwrap_or_default();
        st.typing = v["typing"].as_bool().unwrap_or(false);
        st.space = v["space"].as_bool().unwrap_or(true);
        st.clean = v["clean"].as_bool().unwrap_or(true);
        st.mic = v["mic"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        st.update_check = v["update_check"].as_bool().unwrap_or(true);
        st.update_checked = v["update_checked"]
            .as_f64()
            .filter(|t| (0.0..4e9).contains(t))
            .unwrap_or_default();
        st.update_notified = v["update_notified"]
            .as_str()
            .filter(|s| s.chars().count() < 32)
            .unwrap_or_default()
            .to_string();
        st
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        let _guard = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        self.write(path)
    }
    /// Merge the named edit with the latest saved fields, never with CLI overrides.
    pub fn save_edit(&self, path: &Path, field: Field) -> Result<()> {
        let _guard = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut current = Self::latest(path)?;
        current.edit(field, self);
        current.write(path)
    }
    pub fn save_check(path: &Path, checked: f64, notified: &str) -> Result<()> {
        let _guard = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if !path.try_exists()? {
            return Self::write_json(
                path,
                json!({"update_checked":checked,"update_notified":notified}),
            );
        }
        let mut current = Self::latest(path)?;
        current.update_checked = checked;
        current.update_notified = notified.into();
        current.write(path)
    }
    pub fn save_updates(&self, path: &Path) -> Result<()> {
        let _guard = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut current = Self::latest(path)?;
        current.update_check = self.update_check;
        current.update_checked = self.update_checked;
        current.update_notified.clone_from(&self.update_notified);
        current.write(path)
    }
    fn latest(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(s) => Ok(Self::parse(&s)),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidData
                ) =>
            {
                Ok(Self::default())
            }
            Err(e) => Err(e.into()),
        }
    }
    fn write(&self, path: &Path) -> Result<()> {
        let mode = match self.keyboard {
            Keyboard::Auto => "auto",
            Keyboard::Normal => "normal",
            Keyboard::NoUp => "noup",
        };
        let v = json!({"custom_model":self.custom_model,"model_size":self.model_size,"keys":self.keys,"toggle":self.toggle,"keyboard":mode,"typing":self.typing,"space":self.space,"clean":self.clean,"mic":self.mic,"update_check":self.update_check,"update_checked":self.update_checked,"update_notified":self.update_notified});
        Self::write_json(path, v)
    }
    fn write_json(path: &Path, v: serde_json::Value) -> Result<()> {
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let mut bytes = vec![];
        let fmt = serde_json::ser::PrettyFormatter::with_indent(b" ");
        v.serialize(&mut serde_json::Serializer::with_formatter(&mut bytes, fmt))?;
        fs::write(&tmp, bytes)?;
        fs::rename(tmp, path)?;
        Ok(())
    }
}
pub const HELP: &str =
    "soritype [--console | --show-settings] [--device cpu|cuda|dml] [--model DIR] [--model-size standard|light|tiny] [--threads N] [--mic N]
  [--hold 0.3] [--key A3,19] [--toggle A3,19+5B,5C|off] [--type] [--no-clean]
  [--no-space] [--restore-delay 0.45] [--replacements FILE] [--log FILE]
  [--verbose] [--settings FILE] [--runtime DIR] [--models DIR]
  --autostart on|off | --list-devices | --help | --version
  --fetch --models DIR [--model-size standard|light|tiny] --device cpu|cuda [--runtime DIR] [--cancel-file FILE] [--model-repo OWNER/REPO --model-revision REV]
  --self-test --device cpu|cuda [--model-size standard|light|tiny] --runtime DIR --models DIR";
#[derive(Debug, Default)]
pub struct Cli {
    pub console: bool,
    pub show_settings: bool,
    pub verbose: bool,
    pub list: bool,
    pub autostart: Option<bool>,
    pub device: Option<String>,
    pub model_size: Option<ModelSize>,
    pub custom_model: Option<String>,
    pub model: Option<PathBuf>,
    pub threads: usize,
    pub mic: Option<i32>,
    pub hold: f64,
    pub restore: f64,
    pub settings: PathBuf,
    pub replacements: PathBuf,
    pub log: Option<PathBuf>,
    pub runtime: Option<PathBuf>,
    pub models: PathBuf,
    keys: Option<Vec<u8>>,
    toggle: Option<Chord>,
    typing: bool,
    no_clean: bool,
    no_space: bool,
}
fn hex(s: &str) -> Result<Vec<u8>> {
    let mut out = vec![];
    for item in s.split(',') {
        let t = item.trim().to_ascii_lowercase();
        let k = u8::from_str_radix(t.strip_prefix("0x").unwrap_or(&t), 16)?;
        ensure!(k != 0, "zero VK");
        out.push(k)
    }
    Ok(sorted(out))
}
impl Cli {
    pub fn validate_mode(&self) -> Result<()> {
        ensure!(
            self.autostart.is_none() || !(self.console || self.list),
            "--autostart는 단독으로 사용하세요"
        );
        ensure!(
            !(self.console && self.list),
            "--console과 --list-devices는 함께 사용할 수 없습니다"
        );
        ensure!(
            !self.show_settings || (!self.console && !self.list && self.autostart.is_none()),
            "--show-settings는 GUI 실행 전용입니다"
        );
        Ok(())
    }
    pub fn attach(&self) -> bool {
        self.console || self.verbose || self.list || self.autostart.is_some()
    }
    pub fn size(&self) -> ModelSize {
        if let Some(dir) = &self.model {
            if crate::engine::is_moonshine(dir) {
                ModelSize::Tiny
            } else if self.model_size == Some(ModelSize::Light)
                || !crate::update::models::custom(dir)
                    && crate::update::models::pack_for(
                        crate::runtime::Device::Cpu,
                        ModelSize::Light,
                    )
                    .members
                    .iter()
                    .find(|m| m.to == "NOTICE.txt")
                    .is_some_and(|m| {
                        crate::update::http::matches(&dir.join("NOTICE.txt"), m.size, &m.sha)
                    })
            {
                ModelSize::Light
            } else {
                ModelSize::Standard
            }
        } else {
            self.model_size.unwrap_or_default()
        }
    }
    pub fn resolve_size(&mut self) {
        if self.model.is_none() && self.model_size.is_none() {
            let saved = Settings::load(&self.settings);
            self.model_size = Some(saved.model_size);
            self.custom_model = saved
                .custom_model
                .filter(|id| crate::catalog::entry(&self.models, id).is_ok());
            if self.custom_model.is_some() {
                self.model_size = Some(ModelSize::Standard);
            }
        }
    }
    pub fn effective(&self, saved: &Settings) -> Settings {
        let mut s = saved.clone();
        if self.model_size.is_some() || self.model.is_some() {
            s.model_size = self.size();
            s.custom_model.clone_from(&self.custom_model);
        }
        if let Some(keys) = &self.keys {
            s.keys = keys.clone()
        }
        if let Some(c) = &self.toggle {
            s.toggle = c.clone()
        }
        s.typing |= self.typing;
        s.clean &= !self.no_clean;
        s.space &= !self.no_space;
        s
    }
    pub fn parse(args: impl IntoIterator<Item = String>, base: &Path) -> Result<Self> {
        let mut c = Self {
            hold: 0.3,
            restore: 0.45,
            settings: base.join("settings.json"),
            replacements: base.join("replacements.txt"),
            models: base.join("models"),
            ..Self::default()
        };
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let (name, inline) = arg
                .split_once('=')
                .map_or((arg.as_str(), None), |(k, v)| (k, Some(v)));
            let mut val = || {
                inline
                    .map(str::to_owned)
                    .or_else(|| args.next())
                    .filter(|s| !s.is_empty() && !s.starts_with("--"))
                    .with_context(|| format!("missing {name}"))
            };
            match name {
                "--show-settings" if inline.is_none() => c.show_settings = true,
                "--console" if inline.is_none() => c.console = true,
                #[cfg(feature = "measure")]
                "--fake-mic" if inline.is_none() && crate::measure::active() => {}
                "--verbose" if inline.is_none() => c.verbose = true,
                "--list-devices" if inline.is_none() => c.list = true,
                "--type" if inline.is_none() => c.typing = true,
                "--no-space" if inline.is_none() => c.no_space = true,
                "--no-clean" if inline.is_none() => c.no_clean = true,
                "--settings" => c.settings = val()?.into(),
                "--model-size" => c.model_size = Some(ModelSize::parse(&val()?)?),
                "--model" => c.model = Some(val()?.into()),
                "--models" => c.models = val()?.into(),
                "--runtime" => c.runtime = Some(val()?.into()),
                "--replacements" => c.replacements = val()?.into(),
                "--log" => c.log = Some(val()?.into()),
                "--threads" => c.threads = val()?.parse()?,
                "--mic" => c.mic = Some(val()?.parse()?),
                "--hold" => c.hold = val()?.parse()?,
                "--restore-delay" => c.restore = val()?.parse()?,
                "--device" => {
                    let d = val()?;
                    ensure!(matches!(d.as_str(), "cpu" | "cuda" | "dml"), "bad device");

                    c.device = Some(d)
                }
                "--autostart" => {
                    c.autostart = Some(match val()?.as_str() {
                        "on" => true,
                        "off" => false,
                        _ => bail!("expected on/off"),
                    })
                }
                "--key" => c.keys = Some(hex(&val()?)?),
                "--toggle" => {
                    let v = val()?;
                    c.toggle = Some(if v == "off" {
                        vec![]
                    } else {
                        v.split('+').map(hex).collect::<Result<_>>()?
                    })
                }
                _ => bail!("unknown option {arg}"),
            }
        }
        ensure!(
            c.hold.is_finite()
                && c.hold >= 0.
                && std::time::Duration::try_from_secs_f64(c.restore).is_ok(),
            "bad duration"
        );
        if !crate::runtime::CUDA_SUPPORTED && c.device.as_deref() == Some("cuda") {
            c.resolve_size();
            ensure!(c.size() != ModelSize::Standard, crate::runtime::CPU_ONLY);
        }
        Ok(c)
    }
}
