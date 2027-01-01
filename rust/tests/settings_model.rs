use soritype::{
    config::{Keyboard, Settings},
    control::{Command, Control},
    ui::{model::*, startup::*, tray::*},
    win::hook::Input,
};
use std::cell::RefCell;

#[test]
fn footer_tracks_running_engine() {
    let mut m = SettingsModel::default();
    m.loading = true;
    assert!(m.footer().ends_with("음성 인식: 준비 중"));
    m.engine_ready(true);
    assert_eq!(
        m.footer(),
        format!("soritype {VERSION} · 표준 · 원본 · 음성 인식: GPU")
    );
    m.restarting = Some(false);
    assert!(m.footer().ends_with("음성 인식: GPU"));
    m.engine_ready(false);
    assert!(m.footer().ends_with("음성 인식: CPU"));
}

#[test]
fn model_names_and_local_source() {
    use soritype::config::ModelSize;
    let mut m = SettingsModel::default();
    m.entries.push(soritype::catalog::Entry {
        id: "m1".into(),
        name: "강의 v2".into(),
        source: "example/lecture @ v2".into(),
        language: Default::default(),
    });
    let (labels, _) = m.combo(SIZE, 0).unwrap();
    assert_eq!(
        labels,
        ["표준 · 원본", "경량", "초경량", "내 모델 · 강의 v2"]
    );
    for size in [ModelSize::Light, ModelSize::Tiny, ModelSize::Standard] {
        m.values.model_size = size;
        assert_eq!(m.description(), labels[size as usize]);
        assert!(m.source_label().is_empty());
    }
    m.values.custom_model = Some("m1".into());
    m.engine_ready(true);
    assert_eq!(m.description(), labels[3]);
    assert_eq!(
        m.footer(),
        format!("soritype {VERSION} · 내 모델 · 강의 v2 · 음성 인식: GPU")
    );
    assert_eq!(m.source_label(), "Hugging Face example/lecture · v2");
    assert!(!m.diagnostic_text().contains("lecture"));
    assert!(!m.diagnostic_text().contains("강의"));
    m.entries[0].source = "Local model".into();
    assert_eq!(m.source_label(), "폴더 또는 ZIP에서 추가");
    m.entries[0].language = soritype::language::Language::parse("vi");
    assert_eq!(
        m.source_label(),
        "학습 언어: 베트남어\r\n폴더 또는 ZIP에서 추가"
    );
}

#[test]
fn controls() {
    let mut m = SettingsModel::default();
    m.mics.push((2, "마이크".into()));
    let mut c = Control::new(Settings::default(), 0.3, false);
    m.show(None);
    for id in SIZE..=DEVICE {
        assert_eq!(m.combo(id, 0).unwrap().1, 0);
    }
    for (id, i) in [
        (HOLD, 1),
        (HOLD, 0),
        (HOLD, 3),
        (TOGGLE, 2),
        (TOGGLE, 1),
        (TOGGLE, 0),
        (KEYBOARD, 2),
        (MIC, 1),
        (MIC, 0),
        (CLEAN, 0),
        (SPACE, 0),
        (TYPE, 1),
        (PASTE, 1),
        (UPDATES, 0),
    ] {
        match m.change(id, i, 10).unwrap() {
            Action::Send(Input::Change(cmd)) => {
                c.command(cmd, 0.);
                m.values = c.settings.clone();
            }
            Action::Send(Input::Mic(choice)) => {
                assert_eq!(choice.index, (i == 1).then_some(2));
                c.settings.mic = choice.name;
                m.values = c.settings.clone();
            }
            _ => panic!(),
        }
        if id <= MIC {
            assert!(m.combo(id, 609).is_none());
            assert_eq!(m.combo(id, 610).unwrap().1, i);
        } else {
            assert_eq!(m.checked(id), i != 0);
        }
    }
    assert_eq!(m.values.keys, [161]);
    assert_eq!(m.values.keyboard, Keyboard::NoUp);
    assert_eq!(m.values.toggle, Settings::default().toggle);
    for id in [CAP_HOLD, CAP_TOGGLE] {
        let Some(Action::Send(Input::Change(Command::Capture(toggle)))) = m.change(id, 0, 1000)
        else {
            panic!()
        };
        m.capture = Some(toggle);
        assert_eq!(m.caption(id), "지금 키를 누르세요…");
        m.capture = None;
        assert_eq!(m.caption(id), "누르는 키로 지정…");
    }
    // Someone who updates keeps Right Ctrl, shown as a normal choice.
    m.values.keys = Settings::right_ctrl().keys;
    m.values.toggle = Settings::right_ctrl().toggle;
    let (list, i) = m.combo(HOLD, 999).unwrap();
    assert!(i == 1 && list.len() == 6 && list[0] == "왼쪽 Ctrl");
    let (list, i) = m.combo(TOGGLE, 999).unwrap();
    assert_eq!(
        (list, i),
        (
            vec![
                "왼쪽 Ctrl + Win".into(),
                "오른쪽 Ctrl + Win".into(),
                "쓰지 않음".into()
            ],
            1
        )
    );
    m.values.keys = vec![124];
    m.values.toggle = vec![vec![125]];
    m.values.mic = Some("USB".into());
    for id in [HOLD, TOGGLE, MIC] {
        let (list, i) = m.combo(id, 999).unwrap();
        assert!(list[i].contains(if id == MIC {
            "연결 안 됨"
        } else {
            "직접 지정"
        }));
        assert!(m.change(id, i, 1000).is_none());
    }
    assert!(matches!(m.change(AUTO, 1, 0), Some(Action::Startup(true))));
    m.auto = true;
    assert!(m.checked(AUTO));
    assert!(matches!(m.change(DICT, 0, 0), Some(Action::Dictionary)));
    assert!(matches!(m.change(CLOSE, 0, 0), Some(Action::Close)));
    assert!(matches!(
        m.change(DEVICE, 1, 0),
        Some(Action::Restart(true))
    ));
    assert_eq!(m.combo(DEVICE, 600).unwrap().1, 1);
    for _ in 0..20 {
        m.close();
        assert!(!m.open);
        m.show(Some(3));
        m.show(None);
        assert!(m.open && m.tab == 3);
    }
}
#[test]
fn recent_texts() {
    let mut r = Recent::default();
    assert!(r.labels().is_empty());
    r.push("첫째".into());
    r.push("R&D\r\n\t둘째 ".into());
    assert_eq!(
        r.labels(),
        [
            (RECENT_FIRST, "R&&D 둘째".into()),
            (RECENT_FIRST + 1, "첫째".into())
        ]
    );
    assert_eq!(r.get(RECENT_FIRST), Some("R&D\r\n\t둘째 "));
    assert_eq!(r.get(RECENT_FIRST + 1), Some("첫째"));
    for id in [0, QUIT, LANG_FIRST, RECENT_FIRST + 2] {
        assert!(r.get(id).is_none());
    }
    let open = r.clone();
    for i in 0..20 {
        r.push(format!("{i}{}", "가".repeat(40)));
    }
    assert_eq!(open.get(RECENT_FIRST + 1), Some("첫째"));
    assert_eq!(r.labels().len(), 10);
    assert!(r.get(RECENT_FIRST).unwrap().starts_with("19가"));
    assert!(r.get(RECENT_FIRST + 9).unwrap().starts_with("10가"));
    assert!(r.get(RECENT_FIRST + 10).is_none());
    assert_eq!(r.labels()[0].1.chars().count(), 31);
    assert!(r.labels()[0].1.ends_with('…'));
    let mut d = Display::default();
    d.status("recentcopied", "", 0);
    assert!(d.text.contains("Ctrl+V") && d.until == Some(2500));
}
#[test]
fn menu_and_overlay() {
    let mut m = SettingsModel::default();
    let initial = Menu::from(&m);
    assert_eq!(
        initial
            .entries()
            .iter()
            .filter(|(i, _)| *i != 0)
            .map(|(i, _)| *i)
            .collect::<Vec<_>>(),
        [RECENT_MENU, LANG_MENU, SETTINGS, DICT, QUIT]
    );
    m.values.clean = false;
    assert!(initial == Menu::from(&m));
    m.values.keys = vec![161];
    assert!(initial != Menu::from(&m));
    m.version = Some("9.9.9".into());
    assert_eq!(Menu::from(&m).entries()[0].0, UPDATE);
    let mut short = [1; 3];
    copy(&mut short, "가😀");
    assert_eq!(short, ['가' as u16, 0, 0]);
    let mut d = Display::default();
    d.status("busy", "", 0);
    d.status("busy", "", 0);
    assert_eq!(d.icon(), 2);
    d.listen(1., 0.2, Some("F2".into()));
    d.status("jobfail", "", 0);
    assert_eq!(d.icon(), 1);
    assert_eq!(d.bar, Some(1.));
    assert!(d.text.contains("F2"));
    d.status("cancel", "", 0);
    assert_eq!(d.icon(), 2);
    for (k, t) in [
        ("done", 600),
        ("nospeech", 900),
        ("moved", 3000),
        ("held", 3000),
        ("blocked", 3000),
        ("lost", 4000),
        ("ready", 4000),
        ("capturecancel", 1200),
        ("keyset", 2500),
        ("chordset", 3000),
        ("error", 3000),
    ] {
        d.status(k, &"😀".repeat(40), 10);
        assert_eq!(d.until, Some(t + 10));
        assert_eq!(d.icon(), 0);
    }
    assert_eq!(d.text.matches('😀').count(), 26);
    d.status("shortcutconflict", "Scroll Lock", 42);
    assert_eq!(d.until, Some(3042));
    d.expire(3042);
    assert!(d.text.is_empty());
    for k in ["capture", "capturebad", "capturesame"] {
        d.status(k, "", 42);
        assert!(d.until.is_none());
    }
}
struct Fake(RefCell<Option<String>>, bool);
impl Registry for Fake {
    fn read(&self) -> anyhow::Result<Option<String>> {
        Ok(self.0.borrow().clone())
    }
    fn write(&self, v: Option<&str>) -> anyhow::Result<()> {
        anyhow::ensure!(!self.1);
        *self.0.borrow_mut() = v.map(str::to_string);
        Ok(())
    }
}
#[test]
fn run_value() -> anyhow::Result<()> {
    let exe = r"X:\Program Files\soritype.exe";
    let mut f = Fake(RefCell::new(None), false);
    assert!(startup(&f, exe, Some(true))?);
    assert!(startup(&f, &exe.to_uppercase(), None)?);
    assert_eq!(f.read()?.unwrap(), format!("\"{exe}\""));
    assert!(!startup(&f, exe, Some(false))?);
    let migrated = format!("\"{exe}\" --device \"cpu\"");
    f.write(Some(&migrated))?;
    assert!(startup(&f, exe, None)?);
    assert!(startup(&f, exe, Some(true))?);
    assert_eq!(f.read()?.unwrap(), migrated);
    assert!(!startup(&f, exe, Some(false))?);
    assert!(startup(&f, exe, Some(true))?);
    assert!(!startup(&f, exe, Some(false))?);
    f.1 = true;
    assert!(startup(&f, exe, Some(true)).is_err());
    assert!(!startup(&f, exe, None)?);
    f.1 = false;
    for other in [
        "pythonw.exe dictate.py",
        "\"X:\\other\\soritype.exe\"",
        &format!("\"{exe}\".other"),
        &format!("{exe}.other"),
    ] {
        f.write(Some(other))?;
        assert!(!startup(&f, exe, Some(false))?);
        assert!(startup(&f, exe, Some(true)).is_err());
        assert_eq!(f.read()?.unwrap(), other);
    }
    Ok(())
}

#[test]
fn queue_notices_and_recovery() {
    for (kind, text) in [
        ("moved", "클립보드"),
        ("held", "클립보드"),
        ("lost", "못 했어요"),
        ("blocked", "클립보드"),
        ("jobfail", "실패"),
        ("error", "실패"),
        ("keyset", "단축키"),
    ] {
        let mut d = Display::default();
        d.status("busy", "", 0);
        d.status("busy", "", 1);
        d.status(kind, "실패", 2);
        assert!(d.text.contains(text));
        assert_eq!(d.icon(), 2);
        d.expire(5000);
        assert_eq!(d.text, "받아쓰는 중…");
    }
}
#[test]
fn delayed_checks_and_updates() {
    let mut m = SettingsModel::default();
    m.explicit_model = true;
    assert!(matches!(m.change(DEVICE, 1, 0), Some(Action::ModelLocked)));
    assert_eq!(m.restarting, None);
    for id in [CLEAN, SPACE, TYPE, PASTE, AUTO, UPDATES] {
        m.change(id, usize::from(id != PASTE), 100);
        assert_eq!(m.sync_check(id, 699), None);
        assert_eq!(m.sync_check(id, 700), Some(m.checked(id)));
    }
    m.version = Some("2.1".into());
    m.update = UpdateState::Available(Some("실패".into()));
    assert!(m.update_text().contains("실패"));
    assert_eq!(m.update_buttons(true), [true, false, true]);
    m.installed = true;
    assert_eq!(m.update_buttons(true), [true; 3]);
    m.update = UpdateState::Downloading(32);
    assert!(m.update_text().contains("32%"));
    assert_eq!(m.update_buttons(false), [false; 3]);
    assert!(!m.update_buttons(true)[1]);
}

#[test]
fn language_menu_and_locks() {
    use soritype::{config::ModelSize, language::Language};
    let mut m = SettingsModel::default();
    for l in Language::all() {
        m.values.language = l;
        let menu = Menu::from(&m);
        let items = menu.languages();
        let (names, index) = m.combo(LANGUAGE, 0).unwrap();
        assert_eq!(items.len(), 14);
        for (i, (id, label, radio)) in items.iter().enumerate() {
            assert_eq!(label, &names[i]);
            assert_eq!(*radio, i == index);
            assert_eq!(
                Language::all()
                    .nth((*id - LANG_FIRST) as usize)
                    .unwrap()
                    .name(l.korean()),
                *label
            );
        }
        assert!(!menu.blocked);
    }
    for i in 0..5 {
        let mut m = SettingsModel::default();
        match i {
            0 => m.loading = true,
            1 => m.preparing = true,
            2 => m.restarting = Some(false),
            3 => m.selection = Some(ModelSize::Tiny),
            _ => m.values.model_size = ModelSize::Tiny,
        }
        assert!(Menu::from(&m).blocked);
        assert!(m.change(LANGUAGE, 1, 0).is_none());
    }
}

#[test]
fn tray_notice_keeps_recording_meter() {
    let mut d = Display::default();
    d.listen(1., 0.1, None);
    d.status("languageinfo", "Dictation language: English", 10);
    d.listen(1.1, 0.2, None);
    d.expire(110);
    assert_eq!(d.text, "Dictation language: English");
    assert!(d.listening && d.bar.is_some());
    d.listen(3.2, 0.2, None);
    d.expire(2210);
    assert_ne!(d.text, "Dictation language: English");
}

#[test]
fn translation_controls() {
    let mut m = SettingsModel::default();
    m.show(Some(5));
    assert_eq!(m.tab, 5);
    assert!(m.change(MT, 1, 0).is_none());
    m.translation = Translation::Ready;
    assert_eq!(m.combo(MT, 0).unwrap().0.len(), 7);
    assert!(
        matches!(m.change(MT,0,0),Some(Action::Send(Input::Change(Command::TranslateKeys(v)))) if v.is_empty())
    );
    assert!(matches!(
        m.change(CAP_MT, 0, 0),
        Some(Action::Send(Input::Change(Command::CaptureTranslate)))
    ));
    m.values.translate = vec![113];
    assert_eq!(m.combo(MT, 1).unwrap().1, 7);
    let mut d = Display::default();
    for kind in ["translated", "translatefail", "translateskip"] {
        d.listen_translate(3.2, 0.5, Some(m.values.translate_to));
        assert!(d.text.contains("3.2"));
        d.status("busy", "", 0);
        d.status("translating", "", 1);
        assert_eq!(d.busy, 1);
        d.status(kind, &"x".repeat(41), 5);
        assert_eq!(d.busy, 0);
        assert_eq!(d.until, Some(4005));
        if kind == "translated" {
            assert!(d.text.ends_with('…'))
        }
    }
}

#[test]
fn translation_device() {
    use soritype::translate::Place;
    let mut m = SettingsModel::default();
    m.translation = Translation::Ready;
    let ready = m.translation_label();
    for (place, end) in [
        (Place::Gpu, " · GPU"),
        (Place::Cpu, " · CPU"),
        (Place::LowMemory, ")"),
    ] {
        m.translator_place = Some(place);
        let label = m.translation_label();
        assert!(label.starts_with(&ready) && label.ends_with(end));
        m.translation = Translation::Missing;
        assert_eq!(m.translation_label(), m.translation.label());
        m.translation = Translation::Ready;
    }
    // Another engine may use another device.
    m.engine_ready(false);
    assert_eq!(m.translation_label(), ready);
}
#[test]
fn translation_languages() {
    use soritype::language::Language;
    let mut m = SettingsModel::default();
    assert!(m.change(MT_TO, 1, 0).is_none());
    m.translation = Translation::Ready;
    for code in ["ko", "en"] {
        m.values.language = Language::parse(code).unwrap();
        let names = m.combo(LANGUAGE, 0).unwrap().0;
        assert_eq!(names.len(), 14);
        for (i, lang) in Language::choices(m.values.language.korean())
            .into_iter()
            .enumerate()
        {
            m.values.translate_to = lang;
            let (items, selected) = m.combo(MT_TO, 0).unwrap();
            assert_eq!(items, names);
            assert_eq!(selected, i);
            assert!(
                matches!(m.change(MT_TO,i,0),Some(Action::Send(Input::Change(Command::TranslateTo(l)))) if l==lang)
            );
        }
    }
    for lang in Language::all() {
        let name = lang.localized_name(true);
        assert!(name.ends_with('어'));
        let mut d = Display::default();
        d.listen_translate(3.2, 0.2, Some(lang));
        assert_eq!(d.text, format!("{name}로 번역 · 듣는 중 3.2s"));
        d.status("busy", "", 0);
        d.status_for("translating", "", 1, name);
        assert_eq!(d.text, format!("{name}로 번역하는 중…"));
        d.status_for("translated", "원문", 2, name);
        assert_eq!(d.text, format!("{name}로 번역했습니다 · 원문"));
    }
}
