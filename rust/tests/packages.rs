use anyhow::Result;
use soritype::update::{archive::*, gpu::*, http::*, install, models};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
};
use zip::{ZipWriter, write::SimpleFileOptions};
fn tmp() -> Stage {
    Stage::new(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../.cache/tmp")
            .canonicalize()
            .unwrap(),
    )
    .unwrap()
}
fn member() -> Member {
    Member {
        name: "nvidia/lib.dll".into(),
        to: "lib.dll".into(),
        size: 3,
        sha: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
    }
}
fn pack() -> Pack {
    Pack {
        file: FileSpec {
            id: "fake".into(),
            url: String::new(),
            size: 0,
            sha: String::new(),
        },
        members: vec![member()],
    }
}
fn zip(path: &Path, names: &[&str]) -> Result<()> {
    let mut z = ZipWriter::new(File::create_new(path)?);
    for n in names {
        z.start_file(*n, SimpleFileOptions::default())?;
        z.write_all(b"abc")?;
    }
    z.finish()?;
    Ok(())
}
#[test]
fn fetch_parse_and_cancel() -> Result<()> {
    let dir = tmp();
    let flag = dir.0.join("cancel");
    fs::write(&flag, "")?;
    let mut stage = 2;
    let a = [
        "--fetch",
        "--device",
        "cpu",
        "--models",
        dir.0.to_str().unwrap(),
        "--cancel-file",
        flag.to_str().unwrap(),
    ]
    .map(Into::into);
    assert!(models::cli(&a, &mut stage).is_err());
    assert_eq!(stage, 7);
    stage = 2;
    assert!(models::cli(&a[..4], &mut stage).is_err());
    assert_eq!(stage, 2);
    assert_eq!(dir.0.read_dir()?.count(), 1);
    Ok(())
}
#[test]
fn malicious() -> Result<()> {
    for n in [
        "x\u{001f}",
        "../a",
        "a/../b",
        "/x",
        "c:/x",
        "C:\\x",
        "a:bad",
        "x//y",
        "x\\..\\y",
        "x/CON",
        "name.",
    ] {
        assert!(!safe(n));
        let t = tmp();
        let p = t.0.join("a.zip");
        zip(&p, &["nvidia/lib.dll", n])?;
        assert!(
            unpack(
                &p,
                &t.0.join("out"),
                &pack(),
                true,
                false,
                &Cancel::default()
            )
            .is_err()
        );
    }
    for case in ["reparse", "duplicate", "size", "extra", "wrong"] {
        let t = tmp();
        let p = t.0.join("a.zip");
        zip(&p, &["nvidia/lib.dll", "nvidia/lib.xyz"])?;
        let mut buf = fs::read(&p)?;
        let i = buf.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        match case {
            "reparse" => buf[i + 39] |= 4,
            "duplicate" => {
                while let Some(j) = buf.windows(3).position(|x| x == b"xyz") {
                    buf[j..j + 3].copy_from_slice(b"dll");
                }
            }
            "size" => buf[i + 24..i + 28].copy_from_slice(&0xfffffff0u32.to_le_bytes()),
            _ => (),
        }
        fs::write(&p, buf)?;
        let mut package = pack();
        if case == "wrong" {
            package.members[0].sha = "0".repeat(64);
        }
        assert!(
            unpack(
                &p,
                &t.0.join("out"),
                &package,
                case != "extra",
                false,
                &Cancel::default()
            )
            .is_err(),
            "{case}"
        );
    }
    Ok(())
}
#[test]
fn wheel_and_transaction() -> Result<()> {
    if !soritype::runtime::CUDA_SUPPORTED {
        assert!(soritype::runtime::Device::parse("cuda").is_err());
        return Ok(());
    }
    let t = tmp();
    let root = &t.0;
    let p = root.join("wheel");
    zip(&p, &["nvidia/lib.dll", "unused/file"])?;
    let direct = root.join("direct");
    unpack(&p, &direct, &pack(), true, false, &Cancel::default())?;
    assert!(!direct.join("unused").exists());
    let m = member();
    let src = direct.join("lib.dll");
    let copy = root.join("copy");
    let link = root.join("link");
    assert!(reuse(&src, &copy, &m, false)? && reuse(&src, &link, &m, true)?);
    single_link(&File::open(copy)?)?;
    assert!(single_link(&File::open(link)?).is_err());
    let manifest = Manifest {
        models: vec![],
        core: vec![],
        wheels: vec![pack()],
        ..Default::default()
    };
    let core = root.join("runtime");
    let target = core.join("gpu");
    directory(&target)?;
    fs::write(target.join("old"), "old")?;
    let venv = root.join(".venv/Lib/site-packages/nvidia");
    directory(&venv)?;
    fs::write(venv.join("lib.dll"), "abc")?;
    let prep = Preparation {
        base: root,
        core: &core,
        target: &target,
        manifest: &manifest,
    };
    let net = Http::new(1, Cancel::default())?;
    let mut progress = |_: &str, _, _, _| panic!("network unexpected");
    assert!(
        run(prep.prepare(&net, false, &mut progress, |_| anyhow::bail!("CUDA failed"))).is_err()
    );
    assert!(target.join("old").exists() && core.is_dir());
    run(prep.prepare(&net, false, &mut progress, |d| {
        assert!(ready(d, &manifest));
        Ok(())
    }))?;
    assert!(ready(&target, &manifest));
    assert!(core.is_dir());
    assert!(venv.join("lib.dll").exists());
    let stage = Stage::new(root)?;
    assert!(stage.publish(&root.join("missing"), &target).is_err());
    assert!(ready(&target, &manifest));
    Ok(())
}
#[test]
fn cleanup_and_pins() -> Result<()> {
    let s = tmp();
    let a = s.0.join("soritype-update-1.exe.part");
    let b = s.0.join("other");
    fs::write(&a, "")?;
    fs::write(&b, "")?;
    install::clean(&s.0);
    assert!(!a.exists() && b.exists());
    let m = manifest();
    assert_eq!(m.wheels.len(), 4);
    assert_eq!(m.legacy.len(), 1);
    let old = &m.legacy[0];
    let current = models::pack(soritype::runtime::Device::Cuda);
    assert_eq!(old.file.id, current.file.id);
    assert_eq!(old.members.len(), current.members.len());
    assert_eq!(
        old.members
            .iter()
            .zip(&current.members)
            .filter(|(a, b)| a.sha != b.sha)
            .map(|(a, _)| a.to.as_str())
            .collect::<Vec<_>>(),
        ["encoder.onnx", "NOTICE.txt"]
    );
    assert_eq!(m.core.len(), 7);
    for p in m.models.iter().chain(&m.wheels) {
        assert!(p.file.url.starts_with("https://"));
        assert_eq!(p.file.sha.len(), 64);
        assert!(!p.members.is_empty());
    }
    assert_eq!(
        m.wheels
            .iter()
            .flat_map(|w| &w.members)
            .filter(|m| m.to.starts_with("cudnn"))
            .count(),
        10
    );
    Ok(())
}
#[test]
#[ignore = "local read-only models and runtime"]
fn local_manifest() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for dev in [
        soritype::runtime::Device::Cpu,
        soritype::runtime::Device::Cuda,
    ] {
        assert!(models::valid(&root.join("../models"), dev));
    }
    let m = manifest();
    assert!(verify(
        &root.join("../../../.cache/soritype-runtime/cpu"),
        &m.core
    ));
    for p in &m.wheels {
        for f in &p.members {
            assert!(matches(
                &root.join("../../../.venv/Lib/site-packages").join(&f.name),
                f.size,
                &f.sha
            ));
        }
    }
}

#[test]
fn recover_stages_and_codes() -> Result<()> {
    let tmp = tmp();
    let root = &tmp.0;
    let many = std::thread::scope(|scope| {
        let handles = (0..12)
            .map(|_| scope.spawn(|| Stage::new(root).unwrap()))
            .collect::<Vec<_>>();
        handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    });
    let old = root.join("int8.previous-.staging-0-23");
    directory(&old)?;
    let interrupted = root.join(".staging-0-15-32");
    directory(&interrupted)?;
    recover(root, &["int8"])?;
    assert!(root.join("int8").exists() && !interrupted.exists());
    assert!(many.iter().all(|stage| stage.0.exists()));
    let next = many[0].0.join("int8");
    directory(&next)?;
    many[0].publish(&next, &root.join("int8"))?;
    assert!(
        !root
            .read_dir()?
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains("previous"))
    );
    for (os, expected) in [(112, 9), (5, 10)] {
        assert_eq!(
            models::classify(&std::io::Error::from_raw_os_error(os).into(), 6).0,
            expected
        );
    }
    for (e, expected) in [
        (models::Failure::Hash, 11),
        (models::Failure::Test(5), 8),
        (models::Failure::Invalid, 12),
    ] {
        assert_eq!(models::classify(&e.into(), 6).0, expected);
    }
    Ok(())
}
#[test]
fn reuse_only_and_failure_record() -> Result<()> {
    if !soritype::runtime::CUDA_SUPPORTED {
        assert!(soritype::runtime::Device::parse("cuda").is_err());
        return Ok(());
    }
    let tmp = tmp();
    let base = &tmp.0;
    let driver = Driver {
        version: 13000,
        sm: 75,
        build: 1,
    };
    driver.check()?;
    for (version, sm) in [(12999, 89), (13000, 74), (13000, 122)] {
        assert!(
            Driver {
                version,
                sm,
                build: 1
            }
            .check()
            .is_err()
        );
    }
    record(base, &driver, Some(5))?;
    assert!(blocked(base, &driver));
    assert!(!blocked(base, &Driver { build: 2, ..driver }));
    assert!(!blocked(
        base,
        &Driver {
            version: 13010,
            sm: 75,
            build: 1
        }
    ));
    record(base, &driver, None)?;
    assert!(!blocked(base, &driver));
    let cache = base.join(".cache/wheels");
    directory(&cache)?;
    let fake = base.join("wheel");
    zip(&fake, &["nvidia/lib.dll"])?;
    let mut wheel = pack();
    wheel.file.size = fake.metadata()?.len();
    wheel.file.sha = hash(&fake)?;
    let path = wheel.file.cached(&cache);
    let m = Manifest {
        wheels: vec![wheel],
        ..Default::default()
    };
    let core = base.join("runtime");
    let dest = target(base);
    let prep = Preparation {
        base,
        core: &core,
        target: &dest,
        manifest: &m,
    };
    let net = Http::new(1, Cancel::default())?;
    let mut progress = |_: &str, _, _, _| {};
    let e = run(prep.prepare(&net, false, &mut progress, |_| Ok(()))).unwrap_err();
    assert_eq!(
        e.downcast_ref::<Download>().unwrap().0,
        fake.metadata()?.len()
    );
    fs::rename(fake, &path)?;
    assert!(run(prep.prepare(&net, false, &mut progress, |_| anyhow::bail!("failed"))).is_err());
    assert!(
        path.exists() && dest.with_extension("pending").join("lib.dll").exists() && !dest.exists()
    );
    run(prep.prepare(&net, false, &mut progress, |_| Ok(())))?;
    assert!(ready(&dest, &m) && !path.exists() && !dest.with_extension("pending").exists());
    Ok(())
}
#[test]
fn startup_cache_invalidation() -> Result<()> {
    use soritype::{runtime::Device, update::verify::Cache};
    let dir = tmp();
    let root = &dir.0;
    let p = root.join("lib.dll");
    fs::write(&p, "abc")?;
    fs::write(root.join("silero_vad.onnx"), "a")?;
    directory(&root.join("int8"))?;
    let mut c = Cache::default();
    assert!(c.matches(&p, &member()));
    c.tested(root, root, Device::Cpu, 0, || Ok(()))?;
    let cache = root.join("cache");
    c.save(&cache)?;
    let mut c = Cache::load(&cache);
    let read_guard =
        std::os::windows::fs::OpenOptionsExt::share_mode(fs::OpenOptions::new().read(true), 1)
            .open(cache.join("verified.json"))?;
    c.save(&cache)?;
    drop(read_guard);
    c.tested(root, root, Device::Cpu, 0, || panic!("cached"))?;
    let replacement = root.join("replacement");
    fs::write(&replacement, "def")?;
    fs::rename(replacement, &p)?;
    assert!(!c.matches(&p, &member()));
    assert!(
        c.tested(root, root, Device::Cpu, 0, || anyhow::bail!("changed"))
            .is_err()
    );
    Ok(())
}
#[test]
#[ignore = "read-only startup verification benchmark"]
fn startup_cost() -> Result<()> {
    use soritype::update::verify::Cache;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let tmp = tmp();
    let m = manifest();
    for i in 0..4 {
        let now = std::time::Instant::now();
        let mut c = Cache::load(&tmp.0);
        let mut size = 0;
        for p in m
            .models
            .iter()
            .filter(|p| matches!(p.file.id.as_str(), "int8" | "gpu_int8"))
        {
            assert!(c.verify(&root.join("../models").join(&p.file.id), &p.members));
            size += p.members.iter().map(|v| v.size).sum::<u64>();
        }
        let cpu = now.elapsed();
        assert!(c.verify(&root.join("../../../.cache/soritype-runtime/cpu"), &m.core));
        size += m.core.iter().map(|v| v.size).sum::<u64>();
        for f in m.wheels.iter().flat_map(|p| &p.members) {
            assert!(c.matches(
                &root.join("../../../.venv/Lib/site-packages").join(&f.name),
                f
            ));
            size += f.size;
        }
        c.save(&tmp.0)?;
        println!(
            "pass={i} bytes={size} both_models={cpu:?} all={:?}",
            now.elapsed()
        );
    }
    Ok(())
}

#[test]
fn cli_error_lines() -> Result<()> {
    let root = tmp();
    let cancel = root.0.join("stop");
    fs::write(&cancel, "")?;
    for (code, kind) in [(2, "arguments"), (7, "cancelled")] {
        let mut args = vec![
            "--fetch".into(),
            "--device".into(),
            "cpu".into(),
            "--models".into(),
            root.0.clone().into_os_string(),
        ];
        if code == 7 {
            args.extend(["--cancel-file".into(), cancel.clone().into_os_string()]);
        }
        let mut stage = 2;
        let err = models::cli(&args, &mut stage).unwrap_err();
        assert_eq!(
            models::error_report(&err, stage),
            (
                code,
                serde_json::json!({"event":"error","kind":kind,"code":code})
            )
        );
    }
    Ok(())
}
#[test]
fn small_fetch_options() -> Result<()> {
    let dir = tmp();
    let cancel = dir.0.join("stop");
    fs::write(&cancel, "")?;
    for (device, private, expected) in [("cuda", false, 7), ("dml", false, 2), ("cpu", true, 2)] {
        let mut args = vec![
            "--fetch".into(),
            "--model-size".into(),
            "tiny".into(),
            "--device".into(),
            device.into(),
            "--models".into(),
            dir.0.clone().into_os_string(),
            "--cancel-file".into(),
            cancel.clone().into_os_string(),
        ];
        if private {
            args.extend(["--model-repo".into(), "owner/repo".into()]);
        }
        let mut stage = 2;
        assert!(models::cli(&args, &mut stage).is_err());
        assert_eq!(stage, expected);
    }
    Ok(())
}

#[test]
fn translator_pins() {
    let p = soritype::update::translator::package();
    assert_eq!(p.files[0].size, 1348432160);
    assert_eq!(p.files[1].size, 9673);
    let all: serde_json::Value =
        serde_json::from_str(include_str!("../src/update/manifest.json")).unwrap();
    let used = if cfg!(target_arch = "aarch64") {
        "server_arm64"
    } else {
        "server"
    };
    for (key, count, size, cpu, end) in [
        ("server", 24, 30696248, 14, "-win-vulkan-x64.zip"),
        ("server_arm64", 10, 15285060, 1, "-win-cpu-arm64.zip"),
    ] {
        let pack: soritype::update::archive::Pack =
            serde_json::from_value(all["translator"][key].clone()).unwrap();
        assert_eq!(pack.members.len(), count);
        assert_eq!(pack.file.size, size);
        assert_eq!(pack.file.id, soritype::translate::ENGINE);
        assert!(pack.file.url.contains("/b13368/") && pack.file.url.ends_with(end));
        if key == used {
            assert_eq!(pack.file.sha, p.server.file.sha);
        }
        let named = |s: &str| pack.members.iter().filter(|m| m.to.starts_with(s)).count();
        assert_eq!(named("ggml-cpu"), cpu);
        assert_eq!(named("llama-server.exe"), 1);
        for m in &pack.members {
            assert!(
                !m.to.contains("rpc") && (!m.to.ends_with(".exe") || m.to == "llama-server.exe")
            );
            assert_eq!(m.sha.len(), 64);
        }
    }
}
