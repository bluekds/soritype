//! Development only. tests/memory.ps1 samples this PID while each checkpoint waits.
use anyhow::{Result, ensure};
use soritype::{
    engine::Engine,
    runtime::{self, Device},
    vad::{self, Vad},
};
use std::{
    io::{self, Write},
    path::Path,
    time::Duration,
};

fn mark(stage: &str) -> Result<()> {
    println!("MEM {} {stage}", std::process::id());
    io::stdout().flush()?;
    let mut ack = String::new();
    io::stdin().read_line(&mut ack)?;
    ensure!(ack.trim() == "ok", "sampler stopped");
    Ok(())
}

#[link(name = "psapi")]
unsafe extern "system" {
    fn EmptyWorkingSet(process: *mut std::ffi::c_void) -> i32;
}
fn trim() -> Result<()> {
    // SAFETY: -1 is the current process pseudo-handle, never another process.
    ensure!(
        unsafe { EmptyWorkingSet(std::ptr::without_provenance_mut(usize::MAX)) } != 0,
        "trim failed"
    );
    Ok(())
}
fn main() -> Result<()> {
    runtime::secure_search()?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()?;
    let models = root.join("dist/soritype/models");
    let name = std::env::args().nth(1).unwrap_or_default();
    let device = Device::parse(&name)?;
    let env = runtime::load(&root.join(".cache/soritype-runtime").join(name), device)?;
    let mut asr = Engine::new(&env, &models.join(device.folder()), device, 8)?;
    mark("engine")?;
    let mut vad = Vad::new(&env, &models)?;
    mark("vad")?;
    for _ in 0..2 {
        asr.transcribe(&[0.; 16000])?;
    }
    if device == Device::Cuda {
        trim()?;
        asr.transcribe(&[0.; 16000])?;
    }
    mark("warm")?;
    let mut bytes = vec![0u8; 320000];
    std::io::Read::read_exact(
        &mut std::fs::File::open(root.join(".cache/tmp/parity/0.pcm"))?,
        &mut bytes,
    )?;
    let x: Vec<_> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(f32::from_le_bytes)
        .collect();
    drop(bytes);
    for _ in 0..5 {
        let parts = vad::indices(&vad::regions(&vad.probabilities(&x)?, x.len()));
        ensure!(!parts.is_empty(), "no speech");
        let (a, b) = (parts[0][0], parts.last().unwrap()[1]);
        ensure!(!asr.transcribe(&x[a..b])?.is_empty(), "empty transcript");
        println!("CLIP {a} {b}");
    }
    mark("speech")?;
    std::thread::sleep(Duration::from_secs(10));
    mark("idle")?;
    trim()?;
    std::thread::sleep(Duration::from_secs(10));
    mark("trim")
}
