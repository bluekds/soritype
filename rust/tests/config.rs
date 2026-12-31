use soritype::config::*;
use std::path::Path;
fn parse(s: &str) -> anyhow::Result<Cli> {
    Cli::parse(s.split_whitespace().map(String::from), Path::new("."))
}
#[test]
fn temporary_overrides() {
    let saved = Settings::parse(
        "\u{feff}{\"keys\":[\"163\",55,19.8],\"mic\":\"한글\",\"toggle\":[[0],[\"91\",92]],\"clean\":true}",
    );
    let c=parse("--console --model x --device dml --threads 2 --mic 9 --hold=0.5 --key 0xA5,15 --toggle A3,19+5B,5C --type --no-clean --no-space --restore-delay 1 --log x --replacements y --settings z --verbose").unwrap();
    let e = c.effective(&saved);
    assert!(e.typing && !e.clean && !e.space && c.attach());
    assert_eq!(e.keys, group(165));
    assert_eq!(e.toggle, Settings::right_ctrl().toggle);
    assert_eq!(saved.keys, [19, 163]);
    assert_eq!(saved.toggle, [vec![91, 92]]);
    assert!(saved.clean);
    let mut persisted = saved.clone();
    let mut current = e.clone();
    current.keyboard = Keyboard::NoUp;
    persisted.edit(Field::Keyboard, &current);
    assert_eq!(
        persisted,
        Settings {
            keyboard: Keyboard::NoUp,
            ..saved.clone()
        }
    );
    persisted.edit(Field::Keys, &current);
    assert_eq!(persisted.keys, current.keys);
    assert!(persisted.clean && !persisted.typing && persisted.space);
    assert!(
        parse("--toggle off")
            .unwrap()
            .effective(&saved)
            .toggle
            .is_empty()
    );
    assert!(!parse("--mic 1 --device cpu").unwrap().attach());
    for s in [
        "--list-devices",
        "--verbose",
        "--autostart on",
        "--autostart off",
    ] {
        assert!(parse(s).unwrap().attach())
    }
    for s in [
        "--device gpu",
        "--toggle AA+",
        "--key zz",
        "--hold NaN",
        "--no-clean=x",
        "--log",
        "--restore-delay -1",
        "--autostart yes",
    ] {
        assert!(parse(s).is_err(), "{s}")
    }
}
#[test]
fn malformed_fields() {
    let s = Settings::parse(
        r#"{"keys":[163,null],"toggle":[[163],null],"mic":"NaN","space":false,"update_checked":Infinity}"#,
    );
    assert_eq!(s.keys, group(163));
    assert_eq!(s.toggle, Settings::right_ctrl().toggle);
    assert_eq!(s.mic.as_deref(), Some("NaN"));
    assert!(!s.space);
    let s = Settings::parse(
        r#"{"typing":true,"clean":0,"keys":[true, -9, 256, " 1_9 ", "65"],"toggle":[[],[1],[161]],"update_checked":1e999}"#,
    );
    assert!(s.typing && s.clean);
    assert_eq!(s.keys, [19]);
    assert_eq!(s.toggle, [vec![161]]);
    assert_eq!(s.update_checked, 0.);
    assert_eq!(Settings::parse("broken"), Settings::default());
}
#[test]
fn own_input_only() {
    use soritype::win::{OWN_INPUT, hook::own};
    assert!(own(16, OWN_INPUT));
    assert!(!own(16, 0));
    assert!(!own(0, OWN_INPUT));
}

#[test]
fn merge_and_atomic_replace() -> anyhow::Result<()> {
    use std::{fs, os::windows::fs::OpenOptionsExt};
    let dir = std::env::temp_dir().join(format!("settings-test-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let path = dir.join("s.json");
    let s = Settings {
        mic: Some("USB".into()),
        ..Settings::default()
    };
    s.save(&path)?;
    assert!(fs::read_to_string(&path)?.starts_with("{\n \""));
    let edited = Settings {
        space: false,
        typing: true,
        ..Settings::default()
    };
    let update = Settings {
        update_checked: 123.,
        ..Settings::default()
    };
    std::thread::scope(|scope| -> anyhow::Result<()> {
        let j = scope.spawn(|| edited.save_edit(&path, Field::Space));
        update.save_updates(&path)?;
        j.join().unwrap()
    })?;
    let saved = Settings::load(&path);
    assert_eq!(
        saved,
        Settings {
            space: false,
            update_checked: 123.,
            ..s.clone()
        }
    );
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&path)?;
    assert!(s.save(&path).is_err());
    drop(locked);
    assert_eq!(Settings::load(&path), saved);
    s.save(&path)?;
    fs::remove_file(&path)?;
    fs::remove_dir(dir)?;
    Ok(())
}

#[test]
fn rejected_modes_and_recovery() -> anyhow::Result<()> {
    for args in ["--list-devices --console", "--console --autostart off"] {
        assert!(parse(args)?.validate_mode().is_err())
    }
    for args in [
        "",
        "--verbose",
        "--autostart on",
        "--console",
        "--list-devices",
    ] {
        parse(args)?.validate_mode()?
    }
    let s = Settings::parse(r#"{"space":false,"mic":"\ud800\ud83d\ude00\udfff\\ud800"}"#);
    assert!(!s.space);
    assert_eq!(s.mic.as_deref(), Some("�😀�\\ud800"));
    let file = std::env::temp_dir().join(format!("invalid-{}.json", std::process::id()));
    std::fs::write(&file, [0xff, 0xfe, 0xff])?;
    s.save_edit(&file, Field::Space)?;
    assert_eq!(
        Settings::load(&file),
        Settings {
            space: false,
            ..Settings::default()
        }
    );
    std::fs::remove_file(file)?;
    assert_eq!(
        chord_name(&vec![vec![162], vec![93], vec![44], vec![249]]),
        "왼쪽 Ctrl + 메뉴 키 + Print Screen + 키 0xF9"
    );
    Ok(())
}
#[test]
fn manual_install() -> anyhow::Result<()> {
    assert!(!parse("")?.show_settings);
    let c = parse("--show-settings")?;
    assert!(c.show_settings && !c.attach());
    assert!(parse("--console --show-settings")?.validate_mode().is_err());
    Ok(())
}

#[test]
fn model_sizes() -> anyhow::Result<()> {
    let file = std::env::temp_dir().join(format!("size-{}.json", std::process::id()));
    for old in ["{}", r#"{"model_size":"large"}"#, r#"{"model_size":42}"#] {
        assert_eq!(Settings::parse(old).model_size, ModelSize::Standard);
    }
    assert!(parse("--model-size invalid").is_err());
    assert_eq!(
        parse("--model my-q4 --model-size light --device cuda")?.size(),
        ModelSize::Light
    );
    assert_eq!(
        parse("--model my-q4 --model-size tiny")?.size(),
        ModelSize::Standard
    );
    for size in [ModelSize::Standard, ModelSize::Light, ModelSize::Tiny] {
        let settings = Settings {
            model_size: size,
            ..Default::default()
        };
        settings.save(&file)?;
        assert_eq!(Settings::load(&file), settings);
        let mut custom = parse("--model my-q4")?;
        custom.settings = file.clone();
        custom.resolve_size();
        assert_eq!(custom.size(), ModelSize::Standard);
        let cli = parse("--model-size tiny")?;
        let effective = cli.effective(&settings);
        assert_eq!(effective.model_size, ModelSize::Tiny);
        effective.save_edit(&file, Field::Clean)?;
        assert_eq!(Settings::load(&file), settings);
    }
    std::fs::remove_file(file)?;
    Ok(())
}

#[test]
fn small_cpu_folders_ignore_cuda() -> anyhow::Result<()> {
    use soritype::runtime::Device;
    for (size, id) in [
        (ModelSize::Light, "int4"),
        (ModelSize::Tiny, "moonshine_tiny"),
    ] {
        let c = parse(&format!("--device cuda --model-size={}", size.key()))?;
        assert_eq!(c.size(), size);
        for dev in [Device::Cpu, Device::Cuda] {
            assert_eq!(size.folder(dev), id);
            assert_eq!(soritype::update::models::pack_for(dev, size).file.id, id);
        }
    }
    Ok(())
}

#[test]
fn translation_keys() -> anyhow::Result<()> {
    for json in [
        r#"{"keys":[162]}"#,
        r#"{"translate_keys":[163]}"#,
        r#"{"translate_keys":[145],"toggle":[[145]]}"#,
        r#"{"translate_keys":[145],"switch_language":[[145]]}"#,
        r#"{"translate_keys":[145,256]}"#,
        r#"{"translate_keys":[65]}"#,
        r#"{"translate_keys":"bad"}"#,
    ] {
        assert!(Settings::parse(json).translate.is_empty(), "{json}")
    }
    let s = Settings::parse(r#"{"translate_keys":[145]}"#);
    assert_eq!(s.translate, [145]);
    for args in ["--console", "--key 91", "--toggle 91"] {
        assert!(parse(args)?.effective(&s).translate.is_empty())
    }
    let tmp = soritype::update::archive::Stage::new(&std::env::temp_dir())?;
    let path = tmp.0.join("settings.json");
    s.save(&path)?;
    assert_eq!(Settings::load(&path).translate, [145]);
    Ok(())
}

#[test]
fn translation_destination() -> anyhow::Result<()> {
    use soritype::language::Language;
    let en = Language::parse("en").unwrap();
    let ko = Language::parse("ko").unwrap();
    let ja = Language::parse("ja").unwrap();
    for json in [
        "{}",
        r#"{"translate_to":"invalid"}"#,
        r#"{"translate_to":42}"#,
    ] {
        let s = Settings::parse(json);
        assert_eq!(s.translate_to, en);
        assert_eq!(s.translate_target(), Some(en));
    }
    let mut s = Settings::parse(r#"{"language":"en","translate_to":"en"}"#);
    assert_eq!(s.translate_target(), None);
    s.previous_language = Some(en);
    assert_eq!(s.translate_target(), None);
    s.previous_language = Some(ko);
    assert_eq!(s.translate_target(), Some(ko));
    s.translate_to = ja;
    assert_eq!(s.translate_target(), Some(ja));
    assert_eq!(
        parse("--lang ja")?.effective(&s).translate_target(),
        Some(ko)
    );
    let tmp = soritype::update::archive::Stage::new(&std::env::temp_dir())?;
    let path = tmp.0.join("config.json");
    s.save(&path)?;
    assert_eq!(Settings::load(&path).translate_to, ja);
    s.translate_to = ko;
    s.save_edit(&path, Field::TranslateTo)?;
    assert_eq!(Settings::load(&path).translate_target(), Some(ko));
    assert_eq!(
        parse("--lang ko")?.effective(&s).translate_target(),
        Some(en)
    );
    Ok(())
}
