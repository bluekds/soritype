use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

// One entry per settings file whose first language write failed. The updater
// and settings thread share this lock, so either can complete the first write.
type Pending = std::collections::BTreeMap<PathBuf, crate::language::Language>;
static SAVE_LOCK: Mutex<Pending> = Mutex::new(Pending::new());
pub type Chord = Vec<Vec<u8>>;
pub fn conflicts(c: &Chord, keys: &[u8], toggle: &Chord) -> bool {
    let intersects = |a: &[u8], b: &[u8]| a.iter().any(|k| b.contains(k));
    let subset = |a: &Chord, b: &Chord| {
        !a.is_empty() && a.iter().all(|g| b.iter().any(|h| intersects(g, h)))
    };
    (c.len() == 1 && intersects(&c[0], keys)) || subset(c, toggle) || subset(toggle, c)
}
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
        return crate::text::off().into();
    }
    c.iter()
        .map(|g| match g.as_slice() {
            [25, 163] => crate::text::right_ctrl().into(),
            [21, 165] => crate::text::right_alt().into(),
            [91, 92] => "Win".into(),
            _ => g
                .iter()
                .map(|k| match *k {
                    160 => crate::text::left_shift().into(),
                    162 => crate::text::left_ctrl().into(),
                    164 => crate::text::left_alt().into(),
                    91 => crate::text::left_win().into(),
                    92 => crate::text::right_win().into(),
                    20 => "Caps Lock".into(),
                    145 => "Scroll Lock".into(),
                    45 => "Insert".into(),
                    36 => "Home".into(),
                    35 => "End".into(),
                    33 => "Page Up".into(),
                    34 => "Page Down".into(),
                    93 => crate::text::menu().into(),
                    44 => "Print Screen".into(),
                    161 => crate::text::right_shift().into(),
                    163 => crate::text::right_ctrl().into(),
                    165 => crate::text::right_alt().into(),
                    19 => "Pause".into(),
                    21 => crate::text::hangul().into(),
                    25 => crate::text::hanja().into(),
                    112..=135 => format!("F{}", k - 111),
                    _ => crate::text::hex_key(*k),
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
            Self::Standard => crate::text::cohere_standard(),
            Self::Light => crate::text::cohere_light_cpu_only(),
            Self::Tiny => crate::text::tiny_moonshine_tiny_ko_cpu_only(),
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
    pub language: crate::language::Language,
    pub model_size: ModelSize,
    pub custom_model: Option<String>,
    pub keys: Vec<u8>,
    pub translate: Vec<u8>,
    pub translate_to: crate::language::Language,
    pub previous_language: Option<crate::language::Language>,
    pub switch_language: Chord,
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
            language: Default::default(),
            model_size: ModelSize::Standard,
            custom_model: None,
            keys: group(162),
            previous_language: None,
            translate: vec![],
            translate_to: crate::language::Language::parse("en").unwrap(),
            switch_language: vec![],
            toggle: vec![group(162), group(91)],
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
    Language,
    ModelSize,
    Keys,
    Translate,
    TranslateTo,
    SwitchLanguage,
    Toggle,
    Keyboard,
    Typing,
    Clean,
    Space,
    Mic,
    Updates,
}
impl Settings {
    pub fn translate_target(&self) -> Option<crate::language::Language> {
        if self.translate_to != self.language {
            Some(self.translate_to)
        } else {
            self.previous_language.filter(|&l| l != self.language)
        }
    }
    pub fn hold_key(&self, k: u8) -> bool {
        self.keys.contains(&k) || self.translate.contains(&k)
    }
    pub fn translation_conflict(&self, keys: &[u8]) -> bool {
        keys.iter().any(|k| self.keys.contains(k))
            || (self.toggle.len() == 1 && keys.iter().any(|k| self.toggle[0].contains(k)))
            || (self.switch_language.len() == 1
                && keys.iter().any(|k| self.switch_language[0].contains(k)))
    }
    /// Defaults through 1.12.1. Files from those versions can omit the shortcuts,
    /// so a missing value must keep the key that person already uses.
    pub fn right_ctrl() -> Self {
        Self {
            keys: group(163),
            toggle: vec![group(163), group(91)],
            ..Self::default()
        }
    }
    /// Commit only an explicitly edited field. CLI overrides stay session-local.
    pub fn edit(&mut self, field: Field, current: &Self) {
        match field {
            Field::Language => {
                self.language = current.language;
                self.previous_language = current.previous_language;
                if !self.language.korean() && self.model_size == ModelSize::Tiny {
                    self.model_size = ModelSize::Standard;
                }
            }
            Field::TranslateTo => self.translate_to = current.translate_to,
            Field::Translate => self.translate.clone_from(&current.translate),
            Field::Keys => self.keys = sorted(current.keys.clone()),
            Field::SwitchLanguage => self.switch_language.clone_from(&current.switch_language),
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
        // A damaged file does not tell which key was used. Every keyboard has Left Ctrl.
        let Some(v) = parse_json(s.trim_start_matches('\u{feff}')) else {
            return Self::default();
        };
        let mut st = Self::right_ctrl();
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
        st.language = v["language"]
            .as_str()
            .and_then(crate::language::Language::parse)
            .unwrap_or_default();
        if let Some(l) = v["translate_to"]
            .as_str()
            .and_then(crate::language::Language::parse)
        {
            st.translate_to = l;
        }
        st.previous_language = v["previous_language"]
            .as_str()
            .and_then(crate::language::Language::parse)
            .filter(|l| *l != st.language);
        if let Ok(c) = serde_json::from_value::<Chord>(v["switch_language"].clone())
            && matches!(c.len(), 1 | 2)
            && c.iter()
                .all(|g| g.first().is_some_and(|&k| hotkey(k) && group(k) == *g))
            && (c.len() == 1 || c[0] != c[1])
            && !conflicts(&c, &st.keys, &st.toggle)
        {
            st.switch_language = c;
        }
        if cfg!(target_arch = "x86_64")
            && let Ok(keys) = serde_json::from_value::<Vec<u8>>(v["translate_keys"].clone())
            && keys.iter().all(|&k| hotkey(k))
            && !st.translation_conflict(&keys)
        {
            st.translate = sorted(keys);
        }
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
        let mut pending = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut current = self.clone();
        if let Some(lang) = pending.get(path) {
            current.language = *lang;
        }
        current.write(path)?;
        pending.remove(path);
        Ok(())
    }
    /// Merge the named edit with the latest saved fields, never with CLI overrides.
    pub fn save_edit(&self, path: &Path, field: Field) -> Result<()> {
        let mut pending = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut current = Self::latest(path, pending.get(path).copied())?;
        current.edit(field, self);
        current.write(path)?;
        pending.remove(path);
        Ok(())
    }
    pub fn save_check(path: &Path, checked: f64, notified: &str) -> Result<()> {
        let mut pending = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if !pending.contains_key(path) && !path.try_exists()? {
            let Self { keys, toggle, .. } = Self::default();
            return Self::write_json(
                path,
                json!({"keys":keys,"toggle":toggle,"update_checked":checked,"update_notified":notified}),
            );
        }
        let mut current = Self::latest(path, pending.get(path).copied())?;
        current.update_checked = checked;
        current.update_notified = notified.into();
        current.write(path)?;
        pending.remove(path);
        Ok(())
    }
    pub fn save_updates(&self, path: &Path) -> Result<()> {
        let mut pending = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut current = Self::latest(path, pending.get(path).copied())?;
        current.update_check = self.update_check;
        current.update_checked = self.update_checked;
        current.update_notified.clone_from(&self.update_notified);
        current.write(path)?;
        pending.remove(path);
        Ok(())
    }
    fn latest(path: &Path, fallback: Option<crate::language::Language>) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(s) => {
                let mut settings = Self::parse(&s);
                if let Some(lang) = fallback
                    && parse_json(s.trim_start_matches('\u{feff}')).is_some_and(|v| {
                        v["language"]
                            .as_str()
                            .and_then(crate::language::Language::parse)
                            .is_none()
                    })
                {
                    settings.language = lang;
                }
                Ok(settings)
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidData
                ) =>
            {
                Ok(Self {
                    language: fallback.unwrap_or_default(),
                    ..Default::default()
                })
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
        let v = json!({"previous_language":self.previous_language.map(|l|l.code()),"switch_language":self.switch_language,"language":self.language.code(),"custom_model":self.custom_model,"model_size":self.model_size,"translate_to":self.translate_to.code(),"translate_keys":self.translate,"keys":self.keys,"toggle":self.toggle,"keyboard":mode,"typing":self.typing,"space":self.space,"clean":self.clean,"mic":self.mic,"update_check":self.update_check,"update_checked":self.update_checked,"update_notified":self.update_notified});
        Self::write_json(path, v)
    }
    fn write_json(path: &Path, v: serde_json::Value) -> Result<()> {
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let mut bytes = vec![];
        let fmt = serde_json::ser::PrettyFormatter::with_indent(b" ");
        v.serialize(&mut serde_json::Serializer::with_formatter(&mut bytes, fmt))?;
        use std::io::Write;
        let mut file = fs::File::create(&tmp)?;
        let written = file.write_all(&bytes);
        drop(file);
        if let Err(e) = written.and_then(|_| fs::rename(&tmp, path)) {
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
        Ok(())
    }
}
pub const HELP: &str =
    "soritype [--console | --show-settings] [--device cpu|cuda|dml] [--lang ar|de|el|en|es|fr|it|ja|ko|nl|pl|pt|vi|zh] [--model DIR] [--model-size standard|light|tiny] [--threads N] [--mic N]
  [--hold 0.3] [--key A2] [--toggle A2+5B,5C|off] [--type] [--no-clean]
  [--no-space] [--restore-delay 0.45] [--replacements FILE] [--log FILE]
  [--verbose] [--settings FILE] [--runtime DIR] [--models DIR]
  --autostart on|off | --list-devices | --help | --version
  --fetch --models DIR [--model-size standard|light|tiny] --device cpu|cuda [--runtime DIR] [--cancel-file FILE] [--model-repo OWNER/REPO --model-revision REV]
  --self-test --device cpu|cuda [--model-size standard|light|tiny] --runtime DIR --models DIR";
#[derive(Debug, Default, Clone)]
pub struct Cli {
    pub language_warning: Option<String>,
    pub language: Option<crate::language::Language>,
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
            crate::text::use_autostart_alone()
        );
        ensure!(
            !(self.console && self.list),
            crate::text::use_console_or_list_devices_separately()
        );
        ensure!(
            !self.show_settings || (!self.console && !self.list && self.autostart.is_none()),
            crate::text::show_settings_requires_the_gui()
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
    // Read only, before parsing can fail. Never initialize settings in utility modes.
    pub fn startup_language(args: &[String], base: &Path) -> crate::language::Language {
        let option = |key: &str| {
            args.iter().enumerate().rev().find_map(|(i, arg)| {
                if arg == key {
                    args.get(i + 1).map(String::as_str)
                } else {
                    arg.split_once('=')
                        .filter(|(k, _)| *k == key)
                        .map(|(_, v)| v)
                }
            })
        };
        if let Some(l) = option("--lang").and_then(crate::language::Language::parse) {
            return l;
        }
        let path = option("--settings")
            .map(PathBuf::from)
            .unwrap_or_else(|| base.join("settings.json"));
        if path.try_exists().unwrap_or(true) {
            Settings::load(&path).language
        } else {
            crate::language::windows(base.join("legacy-ko").exists())
        }
    }
    pub fn initialize_language(
        &mut self,
        base: &Path,
        startup: crate::language::Language,
    ) -> Result<crate::language::Language> {
        self.initialize_with(base, startup, crate::language::windows)
    }
    fn initialize_with(
        &mut self,
        base: &Path,
        startup: crate::language::Language,
        windows: impl FnOnce(bool) -> crate::language::Language,
    ) -> Result<crate::language::Language> {
        let marker = base.join("legacy-ko");
        let mut selected = startup;
        let result = (|| -> Result<()> {
            let mut read = fs::read_to_string(&self.settings);
            for ms in [30, 60, 120] {
                if !matches!(&read,Err(e) if e.kind()!=std::io::ErrorKind::NotFound) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(ms));
                read = fs::read_to_string(&self.settings);
            }
            match read {
                Ok(raw) => {
                    selected = Default::default();
                    let Some(v) =
                        parse_json(raw.trim_start_matches('\u{feff}')).filter(|v| v.is_object())
                    else {
                        return Ok(());
                    };
                    if let Some(l) = v["language"]
                        .as_str()
                        .and_then(crate::language::Language::parse)
                    {
                        selected = l;
                        if self.settings == base.join("settings.json") && marker.exists() {
                            let _ = fs::remove_file(&marker);
                        }
                        return Ok(());
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    let upgraded = marker.exists();
                    selected = windows(upgraded);
                    // An update from 1.9 or earlier that never saved any setting.
                    // An empty object counts as an old file and keeps Right Ctrl.
                    if upgraded && self.settings == base.join("settings.json") {
                        Settings::write_json(&self.settings, json!({}))?;
                    }
                }
                Err(e) => return Err(e.into()),
            }
            Settings {
                language: selected,
                ..Default::default()
            }
            .save_edit(&self.settings, Field::Language)
            .inspect_err(|_| {
                SAVE_LOCK
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(self.settings.clone(), selected);
            })?;
            if self.settings == base.join("settings.json") {
                let _ = fs::remove_file(marker);
            }
            Ok(())
        })();
        if let Err(e) = result {
            let msg = crate::text::language_settings_error(e);
            self.language_warning = Some(msg);
        }
        if self.size() == ModelSize::Tiny {
            ensure!(
                self.language.is_none_or(|l| l.korean()),
                crate::text::tiny_folder_error()
            );
            selected = Default::default();
        }
        Ok(*self.language.get_or_insert(selected))
    }
    pub fn resolve_size(&mut self) {
        if self.model.is_none() && self.model_size.is_none() {
            let saved = Settings::load(&self.settings);
            self.model_size = Some(
                if saved.model_size == ModelSize::Tiny
                    && !self.language.unwrap_or(saved.language).korean()
                {
                    ModelSize::Standard
                } else {
                    saved.model_size
                },
            );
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
        s.language = self.language.unwrap_or(s.language);
        // An override can put us on the other side of the saved pair.
        if s.language != saved.language && s.previous_language == Some(s.language) {
            s.previous_language = Some(saved.language);
        }
        if self.model_size.is_some() || self.model.is_some() {
            s.model_size = self.size();
            s.custom_model.clone_from(&self.custom_model);
        }
        if s.model_size == ModelSize::Tiny && !s.language.korean() {
            s.model_size = ModelSize::Standard;
        }
        if let Some(keys) = &self.keys {
            s.keys = keys.clone()
        }
        if let Some(c) = &self.toggle {
            s.toggle = c.clone()
        }
        if self.console || conflicts(&s.switch_language, &s.keys, &s.toggle) {
            s.switch_language.clear();
        }
        if self.console || s.translation_conflict(&s.translate) {
            s.translate.clear();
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
                "--lang" => {
                    c.language =
                        Some(
                            crate::language::Language::parse(&val().map_err(|_| {
                                anyhow::anyhow!(crate::text::unsupported_language())
                            })?)
                            .context(crate::text::unsupported_language())?,
                        )
                }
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
            ensure!(c.size() != ModelSize::Standard, crate::runtime::cpu_only());
        }
        ensure!(
            c.model.is_some()
                || c.model_size != Some(ModelSize::Tiny)
                || c.language.is_none_or(|l| l.korean()),
            crate::text::tiny_language_error()
        );
        Ok(c)
    }
}
#[cfg(test)]
mod migration_tests {
    use super::*;
    use crate::language::Language;
    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("soritype-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }
    #[test]
    fn deferred_language_save() {
        let dir = dir("deferred");
        let file = dir.join("settings.json");
        let tmp = dir.join("settings.json.tmp");
        let en = Language::parse("en").unwrap();
        for check in [true, false] {
            fs::create_dir(&tmp).unwrap();
            let mut cli = Cli::parse(["--lang=ko".into()], &dir).unwrap();
            assert!(
                cli.initialize_with(&dir, Default::default(), |_| en)
                    .unwrap()
                    .korean()
            );
            assert!(cli.language_warning.is_some());
            fs::remove_dir(&tmp).unwrap();
            if check {
                Settings::save_check(&file, 12., "").unwrap()
            } else {
                Settings {
                    space: false,
                    ..Default::default()
                }
                .save_edit(&file, Field::Space)
                .unwrap()
            }
            assert_eq!(
                Cli::parse([], &dir)
                    .unwrap()
                    .initialize_language(&dir, Default::default())
                    .unwrap(),
                en
            );
            fs::remove_file(&file).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn old_installs_keep_right_ctrl() {
        let dir = dir("old-shortcut");
        let file = dir.join("settings.json");
        let start = || {
            Cli::parse([], &dir)
                .unwrap()
                .initialize_language(&dir, Default::default())
                .unwrap();
            let s = Settings::load(&file);
            fs::remove_file(&file).unwrap();
            (s.keys, s.toggle)
        };
        let old = Settings::right_ctrl();
        let new = Settings::default();
        assert_eq!(
            (&new.keys, &new.toggle),
            (&vec![162], &vec![vec![162], vec![91, 92]])
        );
        assert_eq!(start(), (new.keys.clone(), new.toggle.clone()));
        // Updated from 1.9 or earlier with no settings file at all.
        fs::write(dir.join("legacy-ko"), []).unwrap();
        assert_eq!(start(), (old.keys.clone(), old.toggle.clone()));
        assert!(!dir.join("legacy-ko").exists());
        // The updater of 1.6 to 1.9 wrote only its own fields.
        fs::write(&file, r#"{"update_checked":12,"update_notified":""}"#).unwrap();
        assert_eq!(start(), (old.keys.clone(), old.toggle.clone()));
        // Today's updater can run before the first save and must not look old.
        Settings::save_check(&file, 12., "").unwrap();
        assert_eq!(start(), (new.keys, new.toggle));
        // A saved choice always wins.
        fs::write(&file, r#"{"keys":[145],"toggle":[]}"#).unwrap();
        assert_eq!(start(), (vec![145], vec![]));
        fs::remove_dir_all(dir).unwrap()
    }
    #[test]
    fn legacy_tiny() {
        let dir = dir("legacy-tiny");
        for marker in [false, true] {
            for lang in ["", r#","language":"bad""#, r#","language":null"#] {
                if marker {
                    fs::write(dir.join("legacy-ko"), []).unwrap()
                }
                let file = dir.join("settings.json");
                fs::write(&file, format!(r#"{{"model_size":"tiny"{lang}}}"#)).unwrap();
                let mut c = Cli::parse([], &dir).unwrap();
                assert!(
                    c.initialize_language(&dir, Default::default())
                        .unwrap()
                        .korean()
                );
                c.resolve_size();
                assert_eq!(c.size(), ModelSize::Tiny);
                assert_eq!(Settings::load(&file).model_size, ModelSize::Tiny);
            }
        }
        fs::remove_dir_all(dir).unwrap()
    }
    #[test]
    fn locked_after_preflight() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = dir("locked-language");
        let file = dir.join("settings.json");
        let raw = r#"{"language":"en"}"#;
        fs::write(&file, raw).unwrap();
        let startup = Cli::startup_language(&[], &dir);
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&file)
            .unwrap();
        assert_eq!(
            Cli::parse([], &dir)
                .unwrap()
                .initialize_language(&dir, startup)
                .unwrap()
                .code(),
            "en"
        );
        drop(lock);
        assert_eq!(fs::read_to_string(file).unwrap(), raw);
        fs::remove_dir_all(dir).unwrap()
    }
}
