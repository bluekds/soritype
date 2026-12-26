use windows_sys::Win32::{Globalization::*, UI::Input::KeyboardAndMouse::GetKeyboardLayoutList};
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Language(usize);
const LANGS: [(&str, i64, &str, &str, &str); 14] = [
    ("ko", 110, "한국어", "Korean", "한국어"),
    ("en", 62, "영어", "English", "English"),
    ("ar", 28, "아랍어", "Arabic", "العربية"),
    ("zh", 50, "중국어", "Chinese", "中文"),
    ("nl", 60, "네덜란드어", "Dutch", "Nederlands"),
    ("fr", 69, "프랑스어", "French", "Français"),
    ("de", 76, "독일어", "German", "Deutsch"),
    ("el", 77, "그리스어", "Greek", "Ελληνικά"),
    ("it", 97, "이탈리아어", "Italian", "Italiano"),
    ("ja", 98, "일본어", "Japanese", "日本語"),
    ("pl", 148, "폴란드어", "Polish", "Polski"),
    ("pt", 149, "포르투갈어", "Portuguese", "Português"),
    ("es", 169, "스페인어", "Spanish", "Español"),
    ("vi", 194, "베트남어", "Vietnamese", "Tiếng Việt"),
];
impl Language {
    pub fn parse(s: &str) -> Option<Self> {
        LANGS.iter().position(|r| r.0 == s).map(Self)
    }
    pub fn all() -> impl Iterator<Item = Self> {
        (0..LANGS.len()).map(Self)
    }
    pub fn choices(ko: bool) -> Vec<Self> {
        let mut list: Vec<_> = Self::all().collect();
        if !ko {
            list.swap(0, 1)
        }
        list[2..].sort_by_key(|l| if ko { LANGS[l.0].2 } else { LANGS[l.0].3 });
        list
    }
    pub fn code(self) -> &'static str {
        LANGS[self.0].0
    }
    pub fn korean(self) -> bool {
        self.code() == "ko"
    }
    pub fn ui(self) -> &'static str {
        if self.korean() { "ko" } else { "en" }
    }
    pub fn localized_name(self, ko: bool) -> &'static str {
        let (_, _, k, e, _) = LANGS[self.0];
        if ko { k } else { e }
    }
    pub fn name(self, ko: bool) -> String {
        let n = LANGS[self.0].4;
        let s = self.localized_name(ko);
        if s == n {
            s.into()
        } else {
            format!("{s} ({n})")
        }
    }
    pub fn separator(self) -> &'static str {
        if matches!(self.code(), "ja" | "zh") {
            ""
        } else {
            " "
        }
    }
    pub fn prompt(self, clean: bool) -> [i64; 6] {
        let mut prompt = crate::engine::PROMPT;
        if clean && !self.korean() {
            prompt[4] = 222
        }
        prompt[5] = LANGS[self.0].1;
        prompt
    }
}
fn primary(s: &str) -> String {
    s.split(['-', '_'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}
fn initial(
    old: bool,
    preferred: &[String],
    layouts: &[u16],
    display: &str,
    region: &str,
    profile: &[String],
) -> Language {
    if old
        || primary(region) == "ko"
        || preferred.iter().chain(profile).any(|s| primary(s) == "ko")
        || layouts.iter().any(|id| id & 1023 == 18)
    {
        return Language::default();
    }
    let display = if display.is_empty() {
        preferred.first().map_or("", String::as_str)
    } else {
        display
    };
    Language::parse(&primary(display)).unwrap_or(Language(1))
}
pub fn windows(old: bool) -> Language {
    if old {
        return Language::default();
    }
    // SAFETY: query sizes first and provide buffers of those lengths.
    unsafe {
        let mut count = 0;
        let mut len = 0;
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            std::ptr::null_mut(),
            &mut len,
        );
        let mut buf = vec![0; len as usize];
        if len == 0
            || GetUserPreferredUILanguages(
                MUI_LANGUAGE_NAME,
                &mut count,
                buf.as_mut_ptr(),
                &mut len,
            ) == 0
        {
            buf.clear()
        }
        let names = buf
            .split(|x| *x == 0)
            .filter(|x| !x.is_empty())
            .map(String::from_utf16_lossy)
            .collect::<Vec<_>>();
        let n = GetKeyboardLayoutList(0, std::ptr::null_mut()).max(0);
        let mut keys = vec![std::ptr::null_mut(); n as usize];
        if n > 0 {
            let actual = GetKeyboardLayoutList(n, keys.as_mut_ptr());
            keys.truncate(actual.max(0) as usize);
        }
        let layouts = keys.iter().map(|h| *h as usize as u16).collect::<Vec<_>>();
        let mut tag = [0; 85];
        let n = LCIDToLocaleName(GetUserDefaultUILanguage() as u32, tag.as_mut_ptr(), 85, 0);
        let mut locale = [0; 85];
        let size = GetUserDefaultLocaleName(locale.as_mut_ptr(), 85);
        let region = String::from_utf16_lossy(&locale[..(size - 1).max(0) as usize]);
        use windows_sys::Win32::System::Registry::*;
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
        let mut data = vec![0u16; 32768];
        let mut bytes = (data.len() * 2) as u32;
        if RegGetValueW(
            HKEY_CURRENT_USER,
            wide(r"Control Panel\International\User Profile").as_ptr(),
            wide("Languages").as_ptr(),
            RRF_RT_REG_MULTI_SZ,
            std::ptr::null_mut(),
            data.as_mut_ptr().cast(),
            &mut bytes,
        ) != 0
        {
            data.clear()
        } else {
            data.truncate(bytes as usize / 2)
        }
        let profile = data
            .split(|x| *x == 0)
            .filter(|x| !x.is_empty())
            .map(String::from_utf16_lossy)
            .collect::<Vec<_>>();
        initial(
            false,
            &names,
            &layouts,
            &String::from_utf16_lossy(&tag[..n.saturating_sub(1).max(0) as usize]),
            &region,
            &profile,
        )
    }
}
#[test]
fn defaults_and_prompts() {
    assert!(initial(false, &[], &[], "en", "ko-KR", &[]).korean());
    assert!(initial(false, &[], &[], "en", "de", &["ko".into()]).korean());
    assert_eq!(
        initial(false, &["fr-FR".into()], &[], "", "", &[]).code(),
        "fr"
    );
    for ko in [true, false] {
        let l = Language::choices(ko);
        assert_eq!(l[0].korean(), ko);
        assert_ne!(l[1].korean(), ko);
        assert!(l[2..].windows(2).all(|w| w[0].name(ko) < w[1].name(ko)));
    }
    let initial = |old, p: &[String], k: &[u16], s: &str| initial(old, p, k, s, "", &[]);
    for l in Language::all() {
        assert_eq!(initial(false, &[], &[], l.code()), l);
        assert!(initial(true, &[], &[], l.code()).korean());
        assert!(initial(false, &["ko-KR".into()], &[], l.code()).korean());
        assert!(initial(false, &[], &[0x412], l.code()).korean());
        assert_eq!(l.prompt(false)[4], 221);
        assert_eq!(l.ui(), if l.korean() { "ko" } else { "en" });
        assert_eq!(l.prompt(false)[..5], crate::engine::PROMPT[..5]);
        assert_ne!(l.prompt(false)[5], 21);
        assert_eq!(l.prompt(true)[4], if l.korean() { 221 } else { 222 });
        assert_eq!(l.separator().is_empty(), matches!(l.code(), "ja" | "zh"));
    }
    for s in ["zh-Hant-TW", "zh-CN", "ZH_Hans"] {
        assert_eq!(initial(false, &[], &[], s).code(), "zh")
    }
    assert_eq!(initial(false, &[], &[1033], "ru-RU").code(), "en");
}
#[test]
#[ignore]
fn vocabulary() {
    let v: Vec<String> = serde_json::from_slice(
        &std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../dist/soritype/models/int8/vocab.json"),
        )
        .unwrap(),
    )
    .unwrap();
    for l in Language::all() {
        for clean in [true, false] {
            let p = l.prompt(clean);
            assert_eq!(v[p[5] as usize], format!("<|{}|>", l.code()));
            assert_eq!(
                v[p[4] as usize],
                if clean && !l.korean() {
                    "<|clean|>"
                } else {
                    "<|verbatim|>"
                }
            )
        }
    }
}

#[test]
fn settings_and_cli() {
    use crate::config::{Cli, Field, Settings};
    let dir = std::env::temp_dir().join(format!("soritype-language-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    std::fs::write(dir.join("legacy-ko"), []).unwrap();
    let parse = |args: &str| Cli::parse(args.split_whitespace().map(String::from), &dir);
    let mut c = parse("--lang en").unwrap();
    c.initialize_language(&dir, Default::default()).unwrap();
    let mut s = Settings::load(&file);
    assert!(s.language.korean());
    assert_eq!(c.effective(&s).language.code(), "en");
    c.effective(&s).save_edit(&file, Field::Typing).unwrap();
    assert!(Settings::load(&file).language.korean());
    for l in Language::all() {
        s.language = l;
        s.save_edit(&file, Field::Language).unwrap();
        assert_eq!(Settings::load(&file).language, l)
    }
    for raw in [
        r#"{"language":"auto","space":false}"#,
        r#"{"space":false}"#,
        r#"{"language":1,"space":false}"#,
    ] {
        let s = Settings::parse(raw);
        assert!(s.language.korean() && !s.space)
    }
    assert!(parse("--lang auto").is_err());
    assert!(parse("--lang en --model-size tiny").is_err());
    assert!(parse("--lang ko --model-size tiny").is_ok());
    assert!(!dir.join("legacy-ko").exists());
    std::fs::write(&file, "{bad").unwrap();
    assert!(
        parse("")
            .unwrap()
            .initialize_language(&dir, Default::default())
            .unwrap()
            .korean()
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{bad");
    std::fs::write(&file, r#"{"space":false}"#).unwrap();
    let original = file.metadata().unwrap().permissions();
    let mut ro = original.clone();
    ro.set_readonly(true);
    std::fs::set_permissions(&file, ro).unwrap();
    let mut cli = parse("").unwrap();
    let result = cli.initialize_language(&dir, Default::default());
    std::fs::set_permissions(&file, original).unwrap();
    assert!(!dir.join("settings.json.tmp").exists());
    assert!(result.unwrap().korean() && cli.language_warning.is_some());
    assert!(
        parse("")
            .unwrap()
            .initialize_language(&dir, Default::default())
            .unwrap()
            .korean()
    );
    assert!(std::fs::read_to_string(&file).unwrap().contains("language"));
    assert!(!Settings::load(&file).space);
    std::fs::write(&file, r#"{"model_size":"tiny","language":"en"}"#).unwrap();
    assert_eq!(
        parse("")
            .unwrap()
            .effective(&Settings::load(&file))
            .model_size,
        crate::config::ModelSize::Standard
    );
    let mut override_ko = parse("--lang ko").unwrap();
    override_ko.resolve_size();
    assert_eq!(override_ko.size(), crate::config::ModelSize::Tiny);
    assert_eq!(Cli::startup_language(&[], &dir).code(), "en");
    assert!(Cli::startup_language(&["--lang=ko".into()], &dir).korean());
    assert_eq!(
        parse("")
            .unwrap()
            .initialize_language(&dir, Default::default())
            .unwrap()
            .code(),
        "en"
    );
    std::fs::write(&file, r#"{"model_size":"tiny","language":"ko"}"#).unwrap();
    let mut cli = parse("--lang en").unwrap();
    assert_eq!(
        cli.initialize_language(&dir, Default::default())
            .unwrap()
            .code(),
        "en"
    );
    cli.resolve_size();
    assert_eq!(cli.size(), crate::config::ModelSize::Standard);
    for name in [
        "encoder_model.onnx",
        "decoder_model_merged.onnx",
        "tokenizer.json",
    ] {
        std::fs::write(dir.join(name), []).unwrap();
    }
    let mut cli = parse("--lang en").unwrap();
    cli.model = Some(dir.clone());
    assert_eq!(
        cli.initialize_language(&dir, Default::default())
            .unwrap_err()
            .to_string(),
        crate::text::tiny_folder_error()
    );
    use std::os::windows::fs::OpenOptionsExt;
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&file)
        .unwrap();
    let mut cli = parse("").unwrap();
    assert!(
        cli.initialize_language(&dir, Default::default())
            .unwrap()
            .korean()
    );
    assert!(cli.language_warning.is_some());
    drop(lock);
    std::fs::remove_dir_all(dir).unwrap()
}
#[test]
#[ignore]
fn public_dictation() -> anyhow::Result<()> {
    use crate::{
        config::Cli,
        engine::Engine,
        runtime::{self, Device},
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()?;
    let dev = std::env::var("SORITYPE_TEST_DEVICE").unwrap_or("cpu".into());
    runtime::secure_search()?;
    let device = Device::parse(&dev)?;
    let env = runtime::load(&root.join(".cache/soritype-runtime").join(dev), device)?;
    let mut engine = Engine::new(
        &env,
        &root.join("dist/soritype/models").join(device.folder()),
        device,
        4,
    )?;
    for (lang, path) in [
        ("ko", ".cache/tmp/models-v3/0.pcm"),
        ("en", ".cache/tmp/design1100/en.pcm"),
    ] {
        let cli = Cli::parse(["--lang".into(), lang.into()], &root)?;
        let s = cli.effective(&Default::default());
        let x = std::fs::read(root.join(path))?
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect::<Vec<_>>();
        let baseline = if lang == "ko" {
            engine.transcribe(&x)?
        } else {
            String::new()
        };
        let out = engine.dictate(&x, s.language, s.clean)?;
        println!("{lang}: {out}");
        if lang == "ko" {
            assert_eq!(out, baseline);
            assert_eq!(
                out,
                "재입국 충격은 신혼 단계가 없기 때문에 문화 충격보다 빠르게 발생하며 더 오래 지속하고 더 극심할 수 있습니다."
            )
        } else {
            assert!(out.to_lowercase().contains("communication"))
        }
    }
    Ok(())
}
