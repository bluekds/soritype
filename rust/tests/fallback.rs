//! Run separately with CUDA_VISIBLE_DEVICES=-1. Never mask a strict self-test.
use anyhow::Result;
use soritype::{
    engine::Engine,
    runtime::{self, Device},
};
use std::path::Path;

#[test]
#[ignore = "requires local runtime, models and CUDA_VISIBLE_DEVICES=-1"]
fn auto_fallback() -> Result<()> {
    assert_eq!(std::env::var("CUDA_VISIBLE_DEVICES")?, "-1");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()?;
    let rt = root.join(".cache/soritype-runtime");
    // An incomplete directory must not pin the process to it.
    assert!(runtime::load(&rt.join("cpu"), Device::Cuda).is_err());
    let env = runtime::load(&rt.join("cuda"), Device::Cuda)?;
    let (mut engine, reason) = Engine::open_auto(&env, &root.join("dist/soritype/models"), 8)?;
    assert_eq!(engine.device(), Device::Cpu);
    println!(
        "CUDA unavailable, switched to CPU: {:#}",
        reason.expect("missing fallback notice")
    );
    engine.transcribe(&[0.; 16000])?;
    Ok(())
}
