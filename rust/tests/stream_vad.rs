//! With fixtures ready: cargo test --test stream_vad -- --ignored
use anyhow::Result;
use soritype::{
    audio::{Recording, Ring},
    job::Job,
    runtime::{self, Device},
    vad::{FRAME, Vad, regions},
};
use std::path::Path;

#[test]
#[ignore = "requires local ORT and public FLEURS fixtures"]
fn irregular_callback_sizes() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()?;
    let env = runtime::load(&root.join(".cache/soritype-runtime/cpu"), Device::Cpu)?;
    let mut vad = Vad::new(&env, &root.join("dist/soritype/models"))?;
    for i in (0..10).chain(300..302) {
        let pcm = std::fs::read(root.join(format!(".cache/tmp/parity/{i}.pcm")))?;
        let x: Vec<_> = pcm
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&b| f32::from_le_bytes(b))
            .collect();
        let offline = vad.probabilities(&x)?;
        vad.reset();
        let mut rec = Recording::new(16000);
        let ring = Ring::new(16000)?;
        let mut live = Vad::new(&env, &root.join("dist/soritype/models"))?;
        let mut pending = vec![];
        let mut streaming = vec![];
        let mut left = &x[..];
        for size in [160, 77, 2048, 13, 513, 4096].into_iter().cycle() {
            if left.is_empty() {
                break;
            }
            let (new, rest) = left.split_at(size.min(left.len()));
            left = rest;
            ring.push(new, false, 0);
            if !rest.is_empty() {
                rec.drain(&ring, Some(&mut live))
            }
            pending.extend_from_slice(new);
            let (frames, tail) = pending.as_chunks::<FRAME>();
            for f in frames {
                streaming.push(vad.step(f)?);
            }
            pending = tail.to_vec();
        }
        assert_eq!(pending.len(), x.len() % FRAME);
        assert_eq!(offline, streaming);
        let (audio, probs) = rec.finish(&ring, Some(&mut live));
        assert_eq!(probs.as_deref(), Some(offline.as_slice()));
        let mut job = Job {
            audio,
            probs,
            released: 0.,
            target: (1, 2),
            typing: false,
            clean: true,
            space: true,
        };
        let slice = job
            .speech(|_| panic!("unexpected offline fallback"))?
            .map(<[f32]>::to_vec);
        job.probs = None;
        assert_eq!(slice.as_deref(), job.speech(|x| vad.probabilities(x))?);
        assert_eq!(regions(&offline, x.len()), regions(&streaming, x.len()));
    }
    Ok(())
}
