//! CPU-only diagnostic for the public FLEURS verification kit.
use anyhow::{Result, ensure};
use soritype::{
    answer::edits,
    engine::Cohere as Engine,
    runtime::{self, Device},
};
use std::{
    fs,
    io::{self, Write},
    path::Path,
    time::Instant,
};
fn floats(p: &Path) -> Result<Vec<f32>> {
    let b = fs::read(p)?;
    ensure!(b.len().is_multiple_of(4), "truncated PCM");
    Ok(b.as_chunks::<4>()
        .0
        .iter()
        .map(|&v| f32::from_le_bytes(v))
        .collect())
}

fn mark(stage: &str) -> Result<()> {
    println!("MEM {} {stage}", std::process::id());
    io::stdout().flush()?;
    let mut ack = String::new();
    io::stdin().read_line(&mut ack)?;
    ensure!(ack.trim() == "ok", "sampler stopped");
    Ok(())
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.
}
fn main() -> Result<()> {
    runtime::secure_search()?;
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    ensure!(
        args.len() == 4,
        "samples runtime models reference|default|8"
    );
    let reference = args[3] == "reference";
    ensure!(reference || args[3] == "default" || args[3] == "8");
    let threads = if args[3] == "8" { 8 } else { 0 };
    let p = Path::new(&args[0]);
    let labels: Vec<String> = serde_json::from_slice(&fs::read(p.join("labels.json"))?)?;
    ensure!(labels.len() == 30);
    let t = Instant::now();
    let env = runtime::load(Path::new(&args[1]), Device::Cpu)?;
    let dll = ms(t);
    let t = Instant::now();
    let mut e = Engine::new(
        &env,
        &Path::new(&args[2]).join("int8"),
        Device::Cpu,
        threads,
    )?;
    let session = ms(t);
    let t = Instant::now();
    e.transcribe(&[0.; 16000])?;
    println!(
        "arch={} logical={} mode={} dll_ms={dll:.2} session_ms={session:.2} first_warm_ms={:.2}",
        std::env::consts::ARCH,
        std::thread::available_parallelism()?,
        args[3].to_string_lossy(),
        ms(t)
    );
    if !reference {
        mark("warm")?;
        let mut clip = vec![];
        for i in 0..30 {
            clip.extend(floats(&p.join(format!("{i}.pcm")))?);
            if clip.len() >= 480000 {
                break;
            }
        }
        ensure!(clip.len() >= 480000);
        for seconds in [5, 30] {
            let mut times = vec![];
            for _ in 0..5 {
                let t = Instant::now();
                e.transcribe(&clip[..seconds * 16000])?;
                times.push(ms(t));
            }
            times.sort_by(f64::total_cmp);
            println!("{seconds}s median_ms={:.2} sorted_ms={times:.2?}", times[2]);
            mark(&format!("{seconds}s"))?;
        }
    }
    let mut tokens = vec![];
    let (mut errors, mut n) = (0, 0);
    for (i, label) in labels.iter().enumerate() {
        let x = floats(&p.join(format!("{i}.pcm")))?;
        let ids = e.token_ids(&x)?;
        let text = e.text(std::slice::from_ref(&ids))?;
        let (a, b) = edits(label, &text);
        errors += a;
        n += b;
        tokens.push(ids);
    }
    let file = p.join("x64.json");
    if reference {
        ensure!(cfg!(target_arch = "x86_64"));
        fs::write(&file, serde_json::to_vec(&(tokens, errors, n))?)?;
        println!("reference edits={errors}/{n}");
    } else {
        let (baseline, original, len): (Vec<Vec<usize>>, usize, usize) =
            serde_json::from_slice(&fs::read(file)?)?;
        ensure!(len == n && n > 0 && baseline.len() == tokens.len());
        let same = baseline.iter().zip(&tokens).filter(|(a, b)| a == b).count();
        let percent = 100. / n as f64;
        println!(
            "token_matches={same}/30 edits={errors}/{n} CER_pct={:.4} x64_CER_pct={:.4} delta_pp={:.4}",
            errors as f64 * percent,
            original as f64 * percent,
            (errors as f64 - original as f64) * percent
        );
    }
    Ok(())
}
