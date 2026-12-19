//! Feature replay and model-backed decoder tests.
use anyhow::Result;
use soritype::dsp::{Mel, split};
use soritype::{
    engine::Cohere as Engine,
    runtime::{self, Device},
};
use std::{fs, path::Path};

#[test]
#[ignore = "requires local CUDA, CPU models and FLEURS"]
fn limits_and_keep_warm() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()?;
    let env = runtime::load(&root.join(".cache/soritype-runtime/cuda"), Device::Cuda)?;
    let pcm = fs::read(root.join(".cache/tmp/parity/0.pcm"))?;
    let x: Vec<_> = pcm[..320000]
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(f32::from_le_bytes)
        .collect();
    assert_eq!(Engine::limit(x.len()), 76);
    assert_eq!(Engine::limit(480000), 376);
    for device in [Device::Cpu, Device::Cuda] {
        let mut engine = Engine::new(
            &env,
            &root.join("dist/soritype/models").join(device.folder()),
            device,
            8,
        )?;
        let ids = engine.token_ids(&x)?;
        assert!(ids.len() > 4);
        let mel = engine.mel.features(&x);
        for limit in [0, 1, 4, ids.len(), ids.len() + 1] {
            assert_eq!(engine.decode(&mel, limit)?, ids[..limit.min(ids.len())]);
        }
        engine.keep_warm()?;
        let checks = std::cell::Cell::new(0);
        engine.warm_until(|| {
            checks.set(checks.get() + 1);
            // Silence can emit EOS on the first step. Interrupt after the encoder.
            true
        })?;
        assert_eq!(checks.get(), 1);
        assert_eq!(engine.token_ids(&x)?, ids);
    }
    Ok(())
}

#[test]
#[ignore = "requires public reference and rust-cpu.jsonl"]
fn replay_mel_errors() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mel = Mel::load(&root.join("../models/int8/mel_filters.npy"))?;
    let dir = root.join("../../../.cache/tmp/parity");
    let reports = fs::read_to_string(dir.join("rust-cpu.jsonl"))?;
    assert_eq!(reports.lines().count(), 302);
    for (i, row) in reports.lines().enumerate() {
        let row: serde_json::Value = serde_json::from_str(row)?;
        let read = |ext: &str| -> Result<Vec<f32>> {
            let bytes = fs::read(dir.join(format!("{i}.{ext}")))?;
            Ok(bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&v| f32::from_le_bytes(v))
                .collect())
        };
        let expected = read("mel")?;
        let actual: Vec<_> = split(&read("pcm")?)
            .into_iter()
            .flat_map(|x| mel.features(x))
            .collect();
        assert_eq!(expected.len(), actual.len());
        let mut max = 0f32;
        let mut sum = 0.;
        for (a, b) in actual.iter().zip(expected) {
            let d = (a - b).abs();
            max = max.max(d);
            sum += (d as f64).powi(2);
        }
        let rmse = (sum / actual.len() as f64).sqrt();
        assert!(rmse <= 1e-5 && max <= 1e-3);
        assert_eq!(row["rmse"], serde_json::json!(rmse), "row {i}");
        assert_eq!(row["max"], serde_json::json!(max), "row {i}");
    }
    Ok(())
}
