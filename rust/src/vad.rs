use anyhow::{Result, ensure};
use ort::{environment::Environment, session::Session, value::Tensor};
use std::path::Path;
pub const FRAME: usize = 512;
pub struct Vad {
    session: Session,
    state: Vec<f32>,
    ctx: [f32; 64],
}
impl Vad {
    pub fn new(env: &Environment, models: &Path) -> Result<Self> {
        let session = Session::builder(env)?
            .with_intra_threads(1)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .with_inter_threads(1)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .commit_from_file(models.join("silero_vad.onnx"))?;
        Ok(Self {
            session,
            state: vec![0.; 256],
            ctx: [0.; 64],
        })
    }
    pub fn reset(&mut self) {
        self.state.fill(0.);
        self.ctx.fill(0.)
    }
    pub fn step(&mut self, frame: &[f32]) -> Result<f32> {
        ensure!(frame.len() == FRAME, "expected 512 samples");
        let x = Tensor::from_array(([1, 576], [&self.ctx[..], frame].concat()))?;
        let s = Tensor::from_array(([2, 1, 128], self.state.clone()))?;
        let sr = Tensor::from_array((Vec::<usize>::new(), vec![16000i64]))?;
        let out = self
            .session
            .run(ort::inputs!["input"=>x,"state"=>s,"sr"=>sr])?;
        ensure!(out.len() == 2, "invalid VAD outputs");
        let state = out[1].try_extract_tensor::<f32>()?.1;
        let p = out[0].try_extract_tensor::<f32>()?.1;
        ensure!(
            state.len() == 256 && p.len() == 1 && p[0].is_finite(),
            "invalid VAD result"
        );
        self.state.copy_from_slice(state);
        self.ctx.copy_from_slice(&frame[448..]);
        Ok(p[0])
    }
    pub fn probabilities(&mut self, x: &[f32]) -> Result<Vec<f32>> {
        self.reset();
        x.as_chunks::<FRAME>()
            .0
            .iter()
            .map(|f| self.step(f))
            .collect()
    }
}

// Dictation thresholds. Keep the Python f64 ordering, including truncation after padding.
pub fn regions(probs: &[f32], samples: usize) -> Vec<[f64; 2]> {
    let dur = samples as f64 / 16000.;
    let mut out = vec![];
    let mut start = None;
    let mut quiet = 0usize;
    for (k, &p) in probs.iter().enumerate() {
        let t = (k * FRAME) as f64 / 16000.;
        match start {
            None if p >= 0.5 => {
                start = Some(t);
                quiet = 0;
            }
            Some(a) if (p as f64) < 0.35 => {
                quiet += 1;
                if (quiet * FRAME) as f64 / 16000. >= 0.5 {
                    let end = t - ((quiet - 1) * FRAME) as f64 / 16000.;
                    if end - a >= 0.15 {
                        out.push([a, end]);
                    }
                    start = None;
                }
            }
            _ => quiet = 0,
        }
    }
    if let Some(a) = start {
        out.push([a, dur]);
    }
    for r in &mut out {
        r[0] = (r[0] - 0.25).max(0.);
        r[1] = (r[1] + 0.25).min(dur)
    }
    out
}
pub fn indices(rs: &[[f64; 2]]) -> Vec<[usize; 2]> {
    rs.iter()
        .map(|r| r.map(|v| (v * 16000.) as usize))
        .collect()
}

#[test]
fn threshold() {
    let mut p = vec![0.5; 5];
    p.extend([0.; 15]);
    assert_eq!(regions(&p, 10240), vec![[0., 0.64]]);
    p.push(0.);
    assert_eq!(regions(&p, 10752), vec![[0., 0.41000000000000003]]);
}
