use anyhow::Result;
use soritype::{
    catalog::*,
    config::{Cli, ModelSize, Settings},
    runtime::{self, Device},
    ui::model::{SIZE, SettingsModel},
    update::archive::Stage,
};
use std::{fs, path::Path};

fn legacy(p: &Path, id: &str, s: &str) -> Result<()> {
    let d = p.join(id);
    fs::create_dir_all(&d)?;
    for name in [
        "encoder.onnx",
        "decoder.onnx",
        "vocab.json",
        "mel_filters.npy",
    ] {
        fs::write(d.join(name), "data")?;
    }
    fs::write(d.join("SOURCE.txt"), s)?;
    fs::write(p.join("silero_vad.onnx"), "vad")?;
    Ok(())
}
#[test]
fn gpu_tag_survives_untagged_cpu_pack() -> Result<()> {
    let t = Stage::new(&std::env::temp_dir())?;
    let p = root(&t.0, Some("m1"));
    fs::create_dir_all(p.join("int8"))?;
    fs::create_dir_all(p.join("gpu_int8"))?;
    fs::write(
        p.join("model.json"),
        r#"{"id":"m1","name":"Test","source":"local"}"#,
    )?;
    fs::write(p.join("int8/NOTICE.txt"), "Legacy")?;
    fs::write(p.join("gpu_int8/NOTICE.txt"), "Training language: ko")?;
    assert!(entry(&t.0, "m1")?.language.unwrap().korean());
    Ok(())
}

#[test]
fn junction_pack_keeps_catalog_entry() -> Result<()> {
    let t = Stage::new(&std::env::temp_dir())?;
    let p = root(&t.0, Some("m1"));
    fs::create_dir_all(&p)?;
    fs::write(
        p.join("model.json"),
        r#"{"id":"m1","name":"Test","source":"local"}"#,
    )?;
    fs::create_dir(t.0.join("target"))?;
    let status = std::process::Command::new("cmd.exe")
        .current_dir(&t.0)
        .args(["/d", "/c", "mklink", "/J", r"custom\m1\int8", "target"])
        .status()?;
    assert!(status.success());
    assert!(p.join("int8").is_dir());
    assert!(entry(&t.0, "m1")?.language.is_none());
    Ok(())
}

#[test]
fn legacy_and_pending() -> Result<()> {
    for (a, b, count) in [
        ("Local model", "Local model", 1),
        ("v1", "v1", 1),
        ("v1", "v2", 2),
    ] {
        let t = Stage::new(&std::env::temp_dir())?;
        let p = t.0.join("models");
        let settings = t.0.join("settings.json");
        for (id, s) in [("int8", a), ("gpu_int8", b)] {
            let source = if s == "Local model" {
                s.into()
            } else {
                format!("https://huggingface.co/a/b revision {s} onnx/{id}.zip sha256 000")
            };
            legacy(&p, id, &source)?;
        }
        migrate(&p, &settings, true)?;
        migrate(&p, &settings, true)?;
        assert_eq!(list(&p).len(), count);
        let mut c = Cli::parse([], &t.0)?;
        c.resolve_size();
        let id = c.custom_model.as_deref().unwrap();
        assert!(devices(&root(&p, Some(id))).0);
        assert!(!p.join("int8").exists());
        assert!(!p.join("gpu_int8").exists());
        let e = entry(&p, id)?;
        let mut m = SettingsModel::default();
        m.values = Settings::load(&settings);
        m.entries = list(&p);
        assert!(m.footer().contains(&e.name));
        assert!(!m.diagnostic_text().contains("a/b"));
        assert!(!m.diagnostic_text().contains("v1"));
        assert!(m.combo(SIZE, 0).unwrap().1 >= 3);
        assert!(remove(&p, id, Some(id)).is_err());
        let mut override_cli = Cli::parse(["--model-size".into(), "tiny".into()], &t.0)?;
        override_cli.resolve_size();
        assert_eq!(override_cli.size(), ModelSize::Tiny);
        assert!(override_cli.effective(&m.values).custom_model.is_none());
        let pending = p.join(".pending-00000000000000000000000000000000");
        legacy(&pending, "int8", "Local model")?;
        fs::remove_file(pending.join("silero_vad.onnx"))?;
        migrate(&p, &settings, false)?;
        assert_eq!(list(&p).len(), count + 1);
        if a == "Local model" {
            assert!(list(&p).iter().any(|e| e.name == "내 모델 2"))
        }
        remove(&p, id, None)?;
        assert!(entry(&p, id).is_err());
    }
    Ok(())
}
#[test]
fn interrupted_settings_commit() -> Result<()> {
    let t = Stage::new(&std::env::temp_dir())?;
    let p = &t.0;
    legacy(p, "int8", "Local model")?;
    let settings = p.join("settings.json");
    fs::create_dir(&settings)?;
    let mut cli = Cli::parse(["--device".into(), "cpu".into()], p)?;
    cli.models = p.to_owned();
    cli.settings = settings.clone();
    assert!(
        startup(&mut cli, p)
            .unwrap_err()
            .to_string()
            .starts_with("개인 모델 이전 실패:")
    );
    cli.resolve_size();
    assert_eq!(cli.custom_model.as_ref(), Some(&list(p)[0].id));
    assert!(p.join(".migration.json").exists());
    fs::remove_dir(&settings)?;
    migrate(p, &settings, true)?;
    assert_eq!(list(p).len(), 1);
    assert_eq!(
        Settings::load(&settings).custom_model,
        Some(list(p)[0].id.clone())
    );
    Ok(())
}
#[test]
fn invalid_or_missing() -> Result<()> {
    for s in [
        "{}",
        "{\"custom_model\":7}",
        r#"{"custom_model":"../x"}"#,
        r#"{"custom_model":"m1\\int8"}"#,
    ] {
        assert!(Settings::parse(s).custom_model.is_none())
    }
    let t = Stage::new(&std::env::temp_dir())?;
    fs::write(t.0.join("settings.json"), r#"{"custom_model":"m123"}"#)?;
    let mut c = Cli::parse([], &t.0)?;
    c.resolve_size();
    assert!(c.custom_model.is_none());
    Ok(())
}
#[test]
#[ignore = "local FLEURS, both standard packs and CUDA runtime"]
fn migrated_engine() -> Result<()> {
    let w = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()?;
    let src = w.join("dist/soritype/models");
    let scratch = std::env::var_os("SORITYPE_TEST_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let tmp = Stage::new(&scratch)?;
    let p = tmp.0.join("models");
    let settings = tmp.0.join("settings.json");
    fs::create_dir(&p)?;
    fs::copy(src.join("silero_vad.onnx"), p.join("silero_vad.onnx"))?;
    for id in ["int8", "gpu_int8"] {
        fs::create_dir(p.join(id))?;
        for f in src.join(id).read_dir()? {
            let f = f?;
            fs::copy(f.path(), p.join(id).join(f.file_name()))?;
        }
        fs::write(p.join(id).join("SOURCE.txt"), "Local model")?;
    }
    migrate(&p, &settings, false)?;
    let mut cli = Cli::parse([], &tmp.0)?;
    cli.resolve_size();
    let custom = root(&cli.models, Some(cli.custom_model.as_deref().unwrap()));
    let pcm = include_bytes!("../src/fleurs-ko-58.pcm");
    let x: Vec<_> = pcm
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(|b| i16::from_le_bytes(b) as f32 / 32768.)
        .collect();
    let env = runtime::load(&w.join(".cache/soritype-runtime/cuda"), Device::Cuda)?;
    for dev in [Device::Cpu, Device::Cuda] {
        let infer = |p: &Path| -> Result<_> {
            soritype::engine::Cohere::new(&env, &p.join(dev.folder()), dev, 8)?.token_ids(&x)
        };
        let ids = infer(&src)?;
        assert!(!ids.is_empty());
        assert_eq!(ids, infer(&custom)?);
        println!("{dev:?} matched {} tokens", ids.len());
    }
    Ok(())
}

#[test]
fn separate_device_packs_and_overrides() -> Result<()> {
    let tmp = Stage::new(&std::env::temp_dir())?;
    let p = tmp.0.join("models");
    let settings = tmp.0.join("settings.json");
    legacy(&p, "gpu_int8", "Local model")?;
    migrate(&p, &settings, false)?;
    let saved = Settings::load(&settings);
    let id = saved.custom_model.as_deref().unwrap();
    assert_eq!(
        devices(&root(&p, Some(id))),
        (false, runtime::CUDA_SUPPORTED)
    );
    legacy(&p, "int8", "Local model")?;
    migrate(&p, &settings, true)?;
    let cpu = Settings::load(&settings);
    assert_ne!(cpu.custom_model, saved.custom_model);
    assert_eq!(
        devices(&root(&p, cpu.custom_model.as_deref())),
        (true, false)
    );
    let mut cli = Cli::parse(["--model".into(), "folder".into()], &tmp.0)?;
    cli.resolve_size();
    assert!(cli.effective(&cpu).custom_model.is_none());
    let mut m = SettingsModel::default();
    m.values = cpu;
    m.entries = list(&p);
    m.fixed_device = Some(false);
    assert_eq!(m.combo(soritype::ui::model::DEVICE, 0).unwrap().0, ["CPU"]);
    assert!(m.diagnostic_text().contains("내 모델(폴더)"));
    Ok(())
}

#[test]
fn inactive_legacy_packs() -> Result<()> {
    for (size, pack, cpu) in [
        (ModelSize::Light, "int8", true),
        (ModelSize::Tiny, "int8", true),
        (ModelSize::Standard, "gpu_int8", true),
        (ModelSize::Standard, "int8", false),
    ] {
        let tmp = Stage::new(&std::env::temp_dir())?;
        let p = &tmp.0;
        let settings = p.join("settings.json");
        fs::write(
            &settings,
            serde_json::json!({"model_size":size}).to_string(),
        )?;
        legacy(p, pack, "Local model")?;
        if pack == "gpu_int8" {
            legacy(p, "int8", "public")?;
            fs::remove_file(p.join("int8/SOURCE.txt"))?;
        }
        if !cpu {
            legacy(p, "gpu_int8", "public")?;
            fs::remove_file(p.join("gpu_int8/SOURCE.txt"))?;
        }
        migrate(p, &settings, cpu)?;
        assert_eq!(list(p).len(), 1);
        assert_eq!(Settings::load(&settings).model_size, size);
        assert!(Settings::load(&settings).custom_model.is_none());
    }
    Ok(())
}

#[test]
fn interrupted_moves_and_missing_source() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let tmp = Stage::new(&std::env::temp_dir())?;
    let p = &tmp.0;
    let settings = p.join("settings.json");
    legacy(p, "int8", "Local model")?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x02000000)
        .open(p.join("int8"))?;
    assert!(migrate(p, &settings, true).is_err());
    assert!(list(p).is_empty() && p.join("int8").is_dir());
    drop(lock);
    fs::remove_dir_all(p.join("int8"))?;
    migrate(p, &settings, true)?;
    assert!(list(p).is_empty());
    legacy(p, "int8", "Local model")?;
    legacy(p, "gpu_int8", "Local model")?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x02000000)
        .open(p.join("gpu_int8"))?;
    assert!(migrate(p, &settings, true).is_err());
    let id = Settings::load(&settings).custom_model.unwrap();
    assert!(devices(&root(p, Some(&id))).0);
    let mut user = Settings::load(&settings);
    user.custom_model = None;
    user.save(&settings)?;
    drop(lock);
    migrate(p, &settings, true)?;
    assert!(Settings::load(&settings).custom_model.is_none());
    assert_eq!(list(p).len(), 1);
    let dir = root(p, Some(&id));
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x02000000)
        .open(&dir)?;
    assert!(remove(p, &id, None).is_err());
    assert!(entry(p, &id).is_ok());
    drop(lock);
    remove(p, &id, None)?;
    assert!(list(p).is_empty());
    Ok(())
}

#[test]
fn pending_offer_matches_target_device() {
    let mut m = SettingsModel::default();
    m.gpu = true;
    m.fixed_device = Some(true);
    m.selection = Some(ModelSize::Standard);
    m.offered_gpu = Some(false);
    assert_eq!(m.combo(soritype::ui::model::DEVICE, 0).unwrap().0, ["CPU"]);
    assert!(m.footer().contains("GPU"));
}

#[test]
fn non_utf8_legacy_and_stale_pending() -> Result<()> {
    for bytes in [b"\xff\xfeX\0".as_slice(), b"\xc7\xd1\xb1\xdb"] {
        let tmp = Stage::new(&std::env::temp_dir())?;
        let p = &tmp.0;
        let pending = p.join(format!(".pending-{:032x}", 42));
        fs::create_dir_all(pending.join(".staging-0-1"))?;
        legacy(p, "int8", "legacy")?;
        fs::write(p.join("int8/SOURCE.txt"), bytes)?;
        migrate(p, &p.join("settings.json"), true)?;
        assert_eq!(list(p)[0].source, "Local model");
        assert!(!pending.exists());
    }
    Ok(())
}

#[test]
fn pending_survives_blocked_and_restored_root() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let tmp = Stage::new(&std::env::temp_dir())?;
    let p = &tmp.0;
    let settings = p.join("settings.json");
    legacy(p, "int8", "Local model")?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x02000000)
        .open(p.join("int8"))?;
    assert!(migrate(p, &settings, true).is_err());
    let pending = p.join(format!(".pending-{:032x}", 7));
    legacy(&pending, "int8", "Local model")?;
    fs::remove_file(pending.join("silero_vad.onnx"))?;
    let error = migrate(p, &settings, true).unwrap_err();
    assert!(format!("{error:#}").contains("int8 팩 이전 실패"));
    assert_eq!(list(p).len(), 1);
    assert!(!pending.exists());
    drop(lock);
    fs::remove_file(p.join("int8/SOURCE.txt"))?;
    legacy(p, "gpu_int8", "https://huggingface.co/a/b revision v3")?;
    legacy(&pending, "int8", "Local model")?;
    fs::remove_file(pending.join("silero_vad.onnx"))?;
    migrate(p, &settings, true)?;
    migrate(p, &settings, true)?;
    assert!(!p.join(".migration.json").exists() && !pending.exists());
    assert!(p.join("int8/encoder.onnx").exists());
    assert_eq!(list(p).len(), 3);
    assert!(list(p).iter().any(|e| e.source == "a/b @ v3"));
    Ok(())
}
