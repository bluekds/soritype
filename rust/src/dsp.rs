use anyhow::{Result, ensure};
use rustfft::{Fft, FftPlanner, num_complex::Complex32};
use std::{f64::consts::PI, path::Path, sync::Arc};

pub const SR: usize = 16000;
pub fn split(x: &[f32]) -> Vec<&[f32]> {
    split_at_silence(x, 30)
}
pub(crate) fn split_at_silence(mut x: &[f32], seconds: usize) -> Vec<&[f32]> {
    let start = (seconds - 5) * SR;
    let mut parts = vec![];
    while x.len() > seconds * SR {
        let mut best = f32::INFINITY;
        let mut cut = start;
        // Python's range stops before the final complete 100 ms window.
        for k in 0..49 {
            let i = start + k * 1600;
            let rms = (pairwise_energy(&x[i..i + 1600]) / 1600.).sqrt();
            if rms < best {
                best = rms;
                cut = i;
            }
        }
        parts.push(&x[..cut]);
        x = &x[cut..];
    }
    if x.len() > 1600 {
        parts.push(x)
    }
    parts
}

// Match NumPy's pairwise sum for contiguous f32 reductions.
fn pairwise_energy(x: &[f32]) -> f32 {
    if x.len() > 128 {
        let mid = x.len() / 2 / 8 * 8;
        return pairwise_energy(&x[..mid]) + pairwise_energy(&x[mid..]);
    }
    let mut acc = [0.; 8];
    let (blocks, rest) = x.as_chunks::<8>();
    for b in blocks {
        for (a, v) in acc.iter_mut().zip(b) {
            *a += v * v
        }
    }
    let n = ((acc[0] + acc[1]) + (acc[2] + acc[3])) + ((acc[4] + acc[5]) + (acc[6] + acc[7]));
    rest.iter().fold(n, |a, v| a + v * v)
}

pub fn resample(x: &[f32], rate: usize) -> Vec<f32> {
    if x.is_empty() || rate == SR {
        return x.to_vec();
    }
    assert!(rate > 0);
    let mut output = vec![];
    Fir::new(rate).convert(x, 0, &mut output, true);
    output
}

pub(crate) struct Fir {
    rate: usize,
    h: [f64; 97],
}
impl Fir {
    pub fn new(rate: usize) -> Self {
        let fc = 0.45 * SR as f64 / rate as f64;
        let mut h = [0.; 97];
        for (k, v) in h.iter_mut().enumerate() {
            let a = 2. * PI * fc * (k as f64 - 48.);
            let sinc = if k == 48 { 1. } else { a.sin() / a };
            *v = 2. * fc * sinc * (0.54 - 0.46 * (2. * PI * k as f64 / 96.).cos());
        }
        let sum = h.iter().sum::<f64>();
        for v in &mut h {
            *v /= sum
        }
        Self { rate, h }
    }
    /// The retained window starts at base, but interpolation uses absolute phase.
    pub fn convert(&self, x: &[f32], base: usize, out: &mut Vec<f32>, finish: bool) {
        let size = base + x.len();
        if size == 0 || (!finish && size < 97) {
            return;
        }
        let rate = self.rate;
        let len = size.max(97);
        let at = |i: usize| {
            let t = i + (size.min(97) - 1) / 2;
            (t.saturating_sub(96)..=t.min(size - 1))
                .map(|j| x[j - base] as f64 * self.h[t - j])
                .sum::<f64>()
        };
        let step = rate as f64 / SR as f64;
        let count = (len as f64 / step).ceil() as usize;
        for k in out.len()..count {
            let p = k as f64 * step;
            let i = (p as usize).min(len - 1);
            if !finish && i + 49 >= len {
                break;
            }
            let a = at(i);
            let v = if rate.is_multiple_of(SR) {
                a
            } else {
                a + (at((i + 1).min(len - 1)) - a) * (p - i as f64)
            };
            out.push(v as f32);
        }
    }
}
pub struct Mel {
    fft: Arc<dyn Fft<f32>>,
    window: [f32; 512],
    filters: Vec<Vec<(usize, f32)>>,
}

impl Mel {
    pub fn load(path: &Path) -> Result<Self> {
        let data = std::fs::read(path)?;
        let np = npyz::NpyFile::new(&data[..])?;
        ensure!(np.shape() == [128, 257], "mel shape");
        let order = np.order();
        let bank = np.into_vec::<f32>()?;
        ensure!(bank.iter().all(|v| v.is_finite()), "invalid filters");
        let filters = (0..128)
            .map(|i| {
                (0..257)
                    .filter_map(|j| {
                        let v = bank[if order == npyz::Order::C {
                            i * 257 + j
                        } else {
                            j * 128 + i
                        }];
                        (v != 0.).then_some((j, v))
                    })
                    .collect()
            })
            .collect();
        let mut window = [0.; 512];
        for (i, w) in window[56..456].iter_mut().enumerate() {
            *w = (0.5 - 0.5 * (2. * PI * i as f64 / 399.).cos()) as f32
        }
        Ok(Self {
            fft: FftPlanner::new().plan_fft_forward(512),
            window,
            filters,
        })
    }

    pub fn features(&self, x: &[f32]) -> Vec<f32> {
        let mut out = self.log_mel(x);
        Self::normalize(&mut out);
        out
    }

    fn log_mel(&self, x: &[f32]) -> Vec<f32> {
        let mut padded = vec![0.; x.len() + 512];
        if let Some(first) = x.first() {
            padded[256] = *first;
        }
        for (i, pair) in x.windows(2).enumerate() {
            padded[257 + i] = pair[1] - 0.97 * pair[0]
        }
        let n = (x.len() / 160).max(2).min(1 + x.len() / 160);
        let mut out = Vec::with_capacity(n * 128);
        let mut scratch = vec![Complex32::default(); self.fft.get_inplace_scratch_len()];
        let mut buf = [Complex32::default(); 512];
        let mut spec = [0.; 257];

        for frame in padded.windows(512).step_by(160).take(n) {
            for i in 0..512 {
                buf[i] = Complex32::new(frame[i] * self.window[i], 0.)
            }
            self.fft.process_with_scratch(&mut buf, &mut scratch);
            for i in 0..257 {
                spec[i] = buf[i].norm_sqr()
            }
            for b in &self.filters {
                let e = b.iter().map(|&(i, v)| v * spec[i]).sum::<f32>();
                let v = (e + 1. / 16777216.).ln();

                out.push(v);
            }
        }
        out
    }

    fn normalize(out: &mut [f32]) {
        if out.is_empty() {
            return;
        }
        let n = out.len() / 128;
        let mut mean = [0.; 128];
        for row in out.as_chunks::<128>().0 {
            for i in 0..128 {
                mean[i] += row[i];
            }
        }
        for m in &mut mean {
            *m /= n as f32
        }
        let mut std = [0.; 128];
        for row in out.as_chunks_mut::<128>().0 {
            for i in 0..128 {
                row[i] -= mean[i];
                std[i] += row[i] * row[i];
            }
        }
        for s in &mut std {
            *s = (*s / n.saturating_sub(1).max(1) as f32).sqrt() + 1e-5
        }
        for row in out.as_chunks_mut::<128>().0 {
            for i in 0..128 {
                row[i] /= std[i]
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boundaries() {
        Mel::normalize(&mut []);
        for (n, lens) in [
            (1599, vec![]),
            (1600, vec![]),
            (1601, vec![1601]),
            (479999, vec![479999]),
            (480000, vec![480000]),
            (480001, vec![400000, 80001]),
        ] {
            assert_eq!(
                split(&vec![0.; n])
                    .iter()
                    .map(|s| s.len())
                    .collect::<Vec<_>>(),
                lens
            )
        }
        let mut x = vec![1.; 480001];
        x[478400..480000].fill(0.);
        assert_eq!(split(&x)[0].len(), 400000);
        x[476800..478400].fill(0.);
        assert_eq!(split(&x)[0].len(), 476800);
    }
    #[test]
    fn fir() {
        assert_eq!(resample(&[1.; 9], 48000).len(), 33);
        assert_eq!(resample(&[1.; 441], 44100).len(), 160);
        assert!(resample(&[], 8000).is_empty())
    }
}

#[cfg(test)]
mod diagnostics {
    use super::Mel;
    use anyhow::Result;
    use std::path::Path;

    #[test]
    #[ignore = "requires reference.py --synthetic and local mel filters"]
    fn low_variance_mel() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mel = Mel::load(&root.join("../models/int8/mel_filters.npy"))?;
        for name in ["silence", "quiet"] {
            let read = |ext: &str| -> Result<Vec<f32>> {
                let bytes =
                    std::fs::read(root.join(format!("../../../.cache/tmp/parity/{name}.{ext}")))?;
                Ok(bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|&v| f32::from_le_bytes(v))
                    .collect())
            };
            let x = read("pcm")?;
            let actual = mel.features(&x);
            let mut raw = read("raw")?;
            let ours = mel.log_mel(&x);
            assert_eq!(ours.len(), raw.len());
            let raw_max = ours
                .iter()
                .zip(&raw)
                .map(|(a, b)| (a - b).abs())
                .fold(0f32, f32::max);
            println!("{name} raw_max={raw_max:e}");
            Mel::normalize(&mut raw);
            assert_eq!(raw, read("mel")?, "Python log mel normalization");
            let expected = read("mel")?;
            assert_eq!(actual.len(), expected.len());
            let mut sum = 0.;
            let mut max = 0f32;
            for (a, b) in actual.iter().zip(expected) {
                let diff = (a - b).abs();
                sum += (diff as f64).powi(2);
                max = max.max(diff);
            }
            let rmse = (sum / actual.len() as f64).sqrt();
            println!("{name} RMSE={rmse:e} max={max:e}");
            assert!(rmse.is_finite() && raw_max <= 4e-6);
            if name == "silence" {
                assert_eq!(max, 0.);
            } else {
                println!(
                    "low variance diagnostic, within speech tolerance = {}",
                    rmse <= 1e-5 && max <= 1e-3
                );
            }
        }
        Ok(())
    }
}

#[test]
fn moonshine_split_prefers_silence() {
    let mut samples = vec![1.; 31 * SR];
    samples[12 * SR..12 * SR + 1600].fill(0.);
    let parts = split_at_silence(&samples, 14);
    assert_eq!(parts[0].len(), 12 * SR);
    assert!(parts.iter().all(|p| p.len() <= 14 * SR));
    assert_eq!(parts.concat(), samples);
}
