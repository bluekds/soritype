//! Development only: parity <cpu|cuda> <runtime> <models> <fixtures> <label> [limit]
use anyhow::{Context, Result, ensure};
use serde_json::{Value, from_value, json};
use soritype::{
    dsp,
    engine::Cohere as Engine,
    runtime::{self, Device},
    vad::{self, Vad},
};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Write},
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

fn fir(p: &Path) -> Result<f32> {
    let cases: Vec<(usize, Vec<f32>, Vec<f32>)> =
        serde_json::from_slice(&fs::read(p.join("fir.json"))?)?;
    let mut max = 0f32;
    for (rate, x, y) in cases {
        let got = dsp::resample(&x, rate);
        ensure!(got.len() == y.len(), "FIR length at {rate}");
        for (a, b) in got.iter().zip(y) {
            max = max.max((a - b).abs());
        }
    }
    Ok(max)
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    ensure!(
        (5..=6).contains(&args.len()),
        "parity cpu|cuda runtime models fixtures label [limit]"
    );
    let device = Device::parse(&args[0])?;
    let rt = Path::new(&args[1]);
    let models = Path::new(&args[2]);
    let path = Path::new(&args[3]);
    let label = &args[4];
    let limit = args.get(5).map(|v| v.parse()).transpose()?.unwrap_or(302);
    let env = runtime::load(rt, device)?;
    let mut engine = Engine::new(&env, &models.join(device.folder()), device, 8)?;
    let mut vad = Vad::new(&env, models)?;
    let rows = BufReader::new(File::open(path.join(format!("{}.jsonl", args[0])))?);
    let mut report = File::create(path.join(format!("rust-{label}.jsonl")))?;
    let start = Instant::now();
    let mut count = 0;
    for (i, row) in rows.lines().take(limit).enumerate() {
        let row: Value = serde_json::from_str(&row?)?;
        let x = floats(&path.join(format!("{i}.pcm")))?;
        if i == 0 {
            let clip = &x[..80000];
            for _ in 0..4 {
                engine.transcribe(clip)?;
            }
            let mut times = vec![];
            for _ in 0..20 {
                let t = Instant::now();
                engine.transcribe(clip)?;
                times.push(t.elapsed().as_secs_f64() * 1000.);
            }
            times.sort_by(f64::total_cmp);
            let bench = json!({"ms":times,"median":(times[9]+times[10])/2.,"fir":fir(path)?});
            println!("{label} {bench}");
            fs::write(
                path.join(format!("rust-{label}-bench.json")),
                bench.to_string(),
            )?;
        }
        let mel = floats(&path.join(format!("{i}.mel")))?;
        let mut off = 0;
        let mut injected = vec![];
        let mut native = vec![];
        let mut sum = 0.;
        let mut max = 0f32;
        let parts = dsp::split(&x);
        let lengths = parts.iter().map(|c| c.len()).collect::<Vec<_>>();
        ensure!(
            json!(lengths) == row["lens"],
            "split mismatch at {i}: {lengths:?}"
        );
        for chunk in parts {
            let features = engine.mel.features(chunk);
            let py = mel.get(off..off + features.len()).context("mel length")?;
            off += features.len();
            for (&a, &b) in features.iter().zip(py) {
                let diff = (a - b).abs();
                ensure!(diff.is_finite(), "nonfinite mel");
                sum += (diff as f64).powi(2);
                max = max.max(diff);
            }
            injected.push(engine.decode(py, Engine::limit(chunk.len()))?);
            native.push(engine.decode(&features, Engine::limit(chunk.len()))?);
        }
        ensure!(off == mel.len(), "mel length");
        let text = engine.text(&native)?;
        if i >= 300 {
            ensure!(text == engine.transcribe(&x)?, "transcribe mismatch");
        }
        let probs = vad.probabilities(&x)?;
        let reference: Vec<f32> = from_value(row["probs"].clone())?;
        ensure!(probs.len() == reference.len(), "frame count");
        let dp = probs
            .iter()
            .zip(&reference)
            .map(|(a, b)| (a - b).abs())
            .fold(0f32, f32::max);
        let same = vad::regions(&reference, x.len());
        let actual = vad::regions(&probs, x.len());
        let result = json!({"id":row["id"],"lens":lengths,"injected":injected,"injected_text":engine.text(&injected)?,
 "native":native,"text":text,"rmse":(sum/off as f64).sqrt(),"max":max,"vad":dp,
 "same":same,"same_samples":vad::indices(&same),"regions":actual,"samples":vad::indices(&actual)});
        writeln!(report, "{result}")?;
        count += 1;
        if i % 25 == 0 || i >= 300 {
            println!("{label} {i} {:?}", start.elapsed())
        }
    }
    ensure!(count == limit, "expected {limit} rows");
    Ok(())
}
