#![windows_subsystem = "windows"]
use anyhow::{Context, Result, ensure};
use soritype::{
    engine::Engine,
    runtime::{self, Device},
    vad::Vad,
};
use std::io::Write;
use std::{ffi::OsString, path::PathBuf, process::ExitCode};
use windows_sys::Win32::{
    Storage::FileSystem::{FILE_TYPE_UNKNOWN, GetFileType},
    System::Console::*,
};

fn attach_console() {
    // SAFETY: only query inherited handles. Keep valid pipe/file redirects even if
    // attaching initializes new console handles. Never close caller-owned handles.
    unsafe {
        let saved = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].map(|id| {
            let h = GetStdHandle(id);
            (id, h, !h.is_null() && GetFileType(h) != FILE_TYPE_UNKNOWN)
        });
        if (!saved[1].2 || !saved[2].2) && AttachConsole(ATTACH_PARENT_PROCESS) != 0 {
            for (id, h, valid) in saved {
                if valid {
                    SetStdHandle(id, h);
                }
            }
        }
    }
}

fn has_output() -> bool {
    // SAFETY: query only inherited handles, including a newly attached console.
    unsafe {
        GetConsoleCP() != 0
            || [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].into_iter().any(|id| {
                let h = GetStdHandle(id);
                !h.is_null() && GetFileType(h) != FILE_TYPE_UNKNOWN
            })
    }
}

fn show_error(stage: u8, args: &[OsString], output: bool) -> bool {
    matches!(stage, 1 | 2)
        && !output
        && !args.iter().any(|s| {
            matches!(
                s.to_string_lossy().split('=').next().unwrap_or_default(),
                "--fetch"
                    | "--self-test"
                    | "--gpu-probe"
                    | "--runtime-only"
                    | "--version"
                    | "--list-devices"
                    | "--console"
                    | "--autostart"
                    | "--help"
                    | "-h"
                    | "--installer-proof"
                    | "--cancel-file"
            )
        })
}

#[test]
fn desktop_errors_only() {
    let args = ["--device".into(), "cuda".into()];
    assert!(show_error(2, &args, false));
    assert!(!show_error(2, &args, true));
    assert!(!show_error(3, &args, false));
    for flag in [
        "--fetch",
        "--self-test",
        "--gpu-probe",
        "--runtime-only=reuse",
        "--version",
        "--list-devices",
        "--console",
        "--autostart=on",
        "--help",
        "-h",
        "--installer-proof",
    ] {
        assert!(!show_error(2, &[flag.into()], false));
    }
}

struct Options {
    size: soritype::config::ModelSize,
    device: Device,
    runtime: PathBuf,
    models: PathBuf,
}
fn parse(args: &[OsString]) -> Result<Options> {
    let mut device = None;
    let mut runtime = None;
    let mut models = None;
    let mut test = false;
    let mut size = None;
    let mut iter = args.iter();
    while let Some(a) = iter.next() {
        let mut value = || {
            iter.next()
                .filter(|v| !v.is_empty() && !v.to_string_lossy().starts_with("--"))
                .context("missing value")
        };
        match a.to_str() {
            Some("--model-size") if size.is_none() => {
                size = Some(soritype::config::ModelSize::parse(
                    value()?.to_str().context("size")?,
                )?)
            }
            Some("--self-test") if !test => test = true,
            Some("--device") if device.is_none() => {
                device = Some(value()?.to_str().context("bad device")?)
            }
            Some("--models") if models.is_none() => models = Some(PathBuf::from(value()?)),
            Some("--runtime") if runtime.is_none() => runtime = Some(PathBuf::from(value()?)),
            _ => anyhow::bail!("unknown or duplicated argument: {a:?}"),
        }
    }
    ensure!(test, "expected --self-test");
    let device = device.context("--device")?;
    ensure!(matches!(device, "cpu" | "cuda"), "bad device");
    Ok(Options {
        size: size.unwrap_or_default(),
        device: if size.unwrap_or_default() == soritype::config::ModelSize::Standard {
            Device::parse(device)?
        } else {
            Device::Cpu
        },
        runtime: runtime.context("--runtime")?,
        models: models.context("--models")?,
    })
}

fn run(args: &[OsString], stage: &mut u8) -> Result<()> {
    if args.len() == 1 && args[0] == "--version" {
        let _ = writeln!(
            std::io::stdout(),
            concat!("soritype ", env!("CARGO_PKG_VERSION"))
        );
        return Ok(());
    }
    if args.len() == 1 && (args[0] == "--help" || args[0] == "-h") {
        let _ = writeln!(std::io::stdout(), "{}", soritype::config::HELP);
        return Ok(());
    }
    if args.len() == 1 && args[0] == "--gpu-probe" {
        ensure!(runtime::CUDA_SUPPORTED, runtime::cpu_only());
        let d = soritype::update::gpu::probe().unwrap_or_default();
        let _ = writeln!(std::io::stdout(), "{}", serde_json::to_string(&d)?);
        return Ok(());
    }
    if args.iter().any(|a| a == "--fetch") {
        return soritype::update::models::cli(args, stage);
    }
    if !args.iter().any(|a| a == "--self-test") {
        let exe = std::env::current_exe()?;
        let base = exe.parent().context("missing executable directory")?;
        let options: Vec<_> = args
            .iter()
            .map(|x| x.to_string_lossy().into_owned())
            .collect();
        let startup = soritype::config::Cli::startup_language(&options, base);
        soritype::text::set(startup);
        let mut cli = soritype::config::Cli::parse(options, base)?;
        cli.validate_mode()?;
        if cli.attach() {
            attach_console()
        }
        *stage = 1;
        if let Some(on) = cli.autostart {
            use soritype::ui::startup::{Registry, Run};
            let enabled = soritype::ui::startup::autostart(Some(on))?;
            let _ = writeln!(
                std::io::stdout(),
                "{}: {}",
                soritype::text::autostart_label(),
                if enabled {
                    soritype::text::autostart_on()
                } else if Run.read()?.is_some() {
                    soritype::text::other_startup_entry()
                } else {
                    soritype::text::off()
                }
            );
            return Ok(());
        }
        if !cli.list {
            soritype::text::set(cli.initialize_language(base, startup)?);
        }
        if cli.console || cli.list {
            return soritype::console::run(cli, base);
        }
        return soritype::ui::run(cli, base);
    }
    let proof = args.last().is_some_and(|s| s == "--installer-proof");
    let opts = parse(&args[..args.len() - usize::from(proof)])?;
    let fingerprint = || {
        soritype::update::verify::Cache::installer_proof(&opts.runtime, &opts.models, opts.device)
    };
    let before = proof.then(|| fingerprint().ok()).flatten();
    *stage = 3;
    let env = runtime::load(&opts.runtime, opts.device)?;
    *stage = 4;
    let mut vad = Vad::new(&env, &opts.models)?;
    let mut engine = Engine::new(
        &env,
        &opts.models.join(opts.size.folder(opts.device)),
        opts.device,
        0,
    )
    .inspect_err(|e| {
        if e.is::<soritype::engine::ProviderError>() {
            *stage = 3;
        }
    })?;
    *stage = 5;
    engine.warm_up()?;
    let p = vad.step(&[0.; 512])?;
    let start = std::time::Instant::now();
    let pack = opts.models.join(opts.size.folder(opts.device));
    let rate = if soritype::update::models::custom(&pack) {
        soritype::answer::measure_pack(&mut engine, &pack)?
    } else {
        soritype::answer::measure(&mut engine)?
    };
    let ms = start.elapsed().as_secs_f64() * 1000.;
    *stage = soritype::answer::WRONG;
    soritype::answer::validate(rate)?;
    *stage = 5;
    if let Some(hash) = before
        && fingerprint().is_ok_and(|after| after == hash)
        && let Ok(mut file) =
            std::fs::File::create_new(std::env::current_exe()?.with_file_name("self-test.sha256"))
    {
        let _ = file.write_all(hash.as_bytes());
    }
    let _ = writeln!(
        std::io::stdout(),
        "OK: {:?}, {} 1 s silence, Silero {p}, CER={rate:.6} answer_ms={ms:.3}",
        opts.device,
        opts.size.label()
    );
    Ok(())
}
fn main() -> ExitCode {
    if runtime::secure_search().is_err() {
        return ExitCode::from(3);
    }
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let fetch = args.iter().any(|a| a == "--fetch");
    if !fetch
        && args
            .iter()
            .any(|a| a == "--self-test" || a == "--version" || a == "--help" || a == "-h")
    {
        attach_console();
    }
    let mut stage = 2;
    match run(&args, &mut stage) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if fetch {
                let (code, report) = soritype::update::models::error_report(&e, stage);
                let _ = writeln!(std::io::stdout(), "{report}");
                return ExitCode::from(code);
            }
            if stage == 2 {
                attach_console()
            }
            if show_error(stage, &args, has_output()) {
                soritype::ui::error(&format!("{e:#}"));
            }
            let _ = writeln!(std::io::stderr(), "{e:#}");
            ExitCode::from(stage)
        }
    }
}

#[test]
fn strict_options() {
    let mut a = vec![
        "--device",
        "cpu",
        "--models",
        "a b",
        "--self-test",
        "--runtime",
        "한글",
    ];
    let parse_args = |v: &[&str]| parse(&v.iter().map(OsString::from).collect::<Vec<_>>());
    assert!(parse_args(&a).is_ok());
    a[1] = "cuda";
    for size in ["light", "tiny"] {
        let mut args = a.clone();
        args.extend(["--model-size", size]);
        assert_eq!(parse_args(&args).unwrap().device, Device::Cpu);
    }
    assert_eq!(parse_args(&a).is_ok(), runtime::CUDA_SUPPORTED);
    a[1] = "cpu";
    a.push("--device");
    assert!(parse_args(&a).is_err());
}
