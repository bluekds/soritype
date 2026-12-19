use super::*;
use serde_json::{Value, json};

pub struct Moonshine {
    enc: Session,
    dec: Session,
    vocab: Vec<String>,
}

// Accept the published BPE decoder only. Any changed pipeline needs a new parity check.
fn vocabulary(data: &[u8]) -> Result<Vec<String>> {
    let t: Value = serde_json::from_slice(data)?;
    ensure!(
        t["model"]["type"] == "BPE"
            && t["model"]["byte_fallback"] == true
            && t["decoder"]
                == json!({"type":"Sequence","decoders":[
 {"type":"Replace","pattern":{"String":"▁"},"content":" "},{"type":"ByteFallback"},{"type":"Fuse"},{"type":"Strip","content":" ","start":1,"stop":0}]}),
        "unsupported Moonshine tokenizer"
    );
    let mut vocab = vec![String::new(); 32768];
    for (piece, id) in t["model"]["vocab"]
        .as_object()
        .context("missing vocabulary")?
    {
        *vocab
            .get_mut(id.as_u64().context("token")? as usize)
            .context("token range")? = piece.replace('▁', " ");
    }
    for token in t["added_tokens"].as_array().context("added tokens")? {
        let entry = vocab
            .get_mut(token["id"].as_u64().context("added id")? as usize)
            .context("added range")?;
        if token["special"] == true {
            entry.clear()
        } else {
            *entry = token["content"]
                .as_str()
                .context("added token")?
                .replace('▁', " ");
        }
    }
    Ok(vocab)
}
fn flush(text: &mut String, bytes: &mut Vec<u8>) {
    for chunk in bytes.utf8_chunks() {
        text.push_str(chunk.valid());
    }
    bytes.clear()
}
fn byte(piece: &str) -> Option<u8> {
    let hex = piece.strip_prefix("<0x")?.strip_suffix('>')?;
    if hex.len() != 2 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u8::from_str_radix(hex, 16).ok()
}
const SR: usize = 16000;
const FRAME: usize = 320;
fn energy(x: &[f32]) -> f32 {
    x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32
}
// Ignore up to three impact frames. Never compare separate pieces or
// impose a fixed microphone gain. The app already ran Silero on the input.
fn audible(x: &[f32], divided: bool) -> bool {
    if x.len() <= 1600 {
        return false;
    }
    let mut levels: Vec<_> = x.as_chunks::<FRAME>().0.iter().map(|c| energy(c)).collect();
    let peak = *levels.select_nth_unstable_by(3, |a, b| b.total_cmp(a)).1;
    if peak == 0. {
        return false;
    }
    // Only split pieces need their own pause check. For a single utterance
    // reject sustained broadband noise, preserving tightly cropped vowels.
    if !divided
        && (x.len() < SR / 2
            || x.windows(2)
                .filter(|w| w[0].is_sign_positive() != w[1].is_sign_positive())
                .count()
                < x.len() / 3)
    {
        return true;
    }
    levels.iter().filter(|&&v| v < peak * 0.4).take(2).count() == 2
}
// Search for the longest quiet run in 20 ms frames, reserving three seconds for the tail.
fn split(mut x: &[f32]) -> Vec<&[f32]> {
    let mut parts = vec![];
    while x.len() > 24 * SR {
        let end = (24 * SR).min(x.len() - 3 * SR);
        let start = 8 * SR;
        let frames = x[start..end]
            .as_chunks::<FRAME>()
            .0
            .iter()
            .map(|c| energy(c))
            .collect::<Vec<_>>();
        let threshold = (frames.iter().copied().fold(0., f32::max) * 0.001).clamp(0.000001, 0.0001);
        let mut best = 0;
        let mut run = 0;
        let mut quiet = f32::INFINITY;
        let mut cut = start;
        for (i, &v) in frames.iter().enumerate() {
            if v < threshold {
                run += 1
            } else {
                run = 0
            }
            if run > best {
                best = run;
                cut = start + (i + 1 - run / 2) * FRAME;
            }
            if best == 0 && v < quiet {
                quiet = v;
                cut = start + i * FRAME;
            }
        }
        parts.push(&x[..cut]);
        x = &x[cut..];
    }
    if !x.is_empty() {
        parts.push(x)
    }
    parts
}
fn check(
    ports: &[ort::value::Outlet],
    name: &str,
    ty: TensorElementType,
    shape: &[i64],
) -> Result<()> {
    let port = ports
        .iter()
        .find(|p| p.name() == name)
        .with_context(|| format!("Moonshine missing {name}"))?;
    ensure!(
        port.dtype().tensor_type() == Some(ty)
            && port.dtype().tensor_shape().is_some_and(|s| &s[..] == shape),
        "Moonshine {name}: expected {ty:?} {shape:?}, got {:?}",
        port.dtype()
    );
    Ok(())
}
fn validate(enc: &Session, dec: &Session) -> Result<()> {
    use TensorElementType::{Bool, Float32 as F, Int64};
    ensure!(
        enc.inputs().len() == 1
            && enc.outputs().len() == 1
            && dec.inputs().len() == 27
            && dec.outputs().len() == 25,
        "unexpected Moonshine Tiny input/output count"
    );
    check(enc.inputs(), "input_values", F, &[-1, -1])?;
    check(enc.outputs(), "last_hidden_state", F, &[-1, -1, 288])?;
    check(dec.inputs(), "encoder_hidden_states", F, &[-1, -1, 288])?;
    check(dec.inputs(), "input_ids", Int64, &[-1, -1])?;
    check(dec.inputs(), "use_cache_branch", Bool, &[1])?;
    check(dec.outputs(), "logits", F, &[-1, -1, 32768])?;
    for i in 0..6 {
        for side in ["decoder", "encoder"] {
            for kind in ["key", "value"] {
                let key = format!("{i}.{side}.{kind}");
                check(
                    dec.inputs(),
                    &format!("past_key_values.{key}"),
                    F,
                    &[-1, 8, -1, 36],
                )?;
                check(
                    dec.outputs(),
                    &format!("present.{key}"),
                    F,
                    &[-1, 8, -1, 36],
                )?;
            }
        }
    }
    Ok(())
}
impl Moonshine {
    pub(super) fn new(env: &Environment, dir: &Path, threads: usize) -> Result<Self> {
        let threads = if threads == 0 {
            (std::thread::available_parallelism().map_or(2, usize::from) / 2).clamp(1, 8)
        } else {
            threads
        };
        let path = moonshine_path(dir).context("incomplete Moonshine model")?;
        let model = Self {
            vocab: vocabulary(&std::fs::read(dir.join("tokenizer.json"))?)?,
            enc: session(env, &path.join("encoder_model.onnx"), Device::Cpu, threads)?,
            dec: session(
                env,
                &path.join("decoder_model_merged.onnx"),
                Device::Cpu,
                threads,
            )?,
        };
        validate(&model.enc, &model.dec)?;
        Ok(model)
    }
    pub fn transcribe(&mut self, x: &[f32]) -> Result<String> {
        let parts = split(x);
        let divided = parts.len() > 1;
        let parts = parts
            .into_iter()
            .filter(|p| audible(p, divided))
            .map(|p| self.decode(p, || false))
            .collect::<Result<Vec<_>>>()?;
        Ok(parts
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" "))
    }
    pub(super) fn decode(&mut self, x: &[f32], stop: impl Fn() -> bool) -> Result<String> {
        let input = Tensor::from_array(([1, x.len()], x.to_vec()))?;
        let inputs = ort::inputs!["input_values"=>input];
        let mut opts = ort::session::RunOptions::new()?;
        let hidden = if x.len() > 10 * SR {
            opts.set("memory.enable_memory_arena_shrinkage", "cpu:0")?;
            self.enc.run_with_options(inputs, &opts)?
        } else {
            self.enc.run(inputs)?
        };
        let cpu = MemoryInfo::new(
            AllocationDevice::CPU,
            0,
            AllocatorType::Arena,
            MemoryType::Default,
        )?;
        let allocator = Allocator::new(&self.dec, cpu.to_owned())?;
        let mut cache = vec![];
        for layer in 0..6 {
            for side in ["decoder", "encoder"] {
                for kind in ["key", "value"] {
                    let name = format!("{layer}.{side}.{kind}");
                    cache.push((
                        format!("past_key_values.{name}"),
                        format!("present.{name}"),
                        side == "decoder",
                        Tensor::<f32>::new(&allocator, [1usize, 8, 0, 36])?.into_dyn(),
                    ));
                }
            }
        }
        let mut io = self.dec.create_binding()?;
        io.bind_input(
            "encoder_hidden_states",
            hidden
                .get("last_hidden_state")
                .context("missing hidden state")?,
        )?;
        let mut id = 1i64;
        let mut text = String::new();
        let mut bytes = vec![];
        for step in 0..(x.len() * 16 / 16000).saturating_sub(1) {
            if stop() {
                break;
            }
            io.clear_outputs();
            io.bind_input("input_ids", &Tensor::from_array(([1, 1], vec![id]))?)?;
            io.bind_input(
                "use_cache_branch",
                &Tensor::from_array(([1], vec![step > 0]))?,
            )?;
            io.bind_output_to_device("logits", &cpu)?;
            for (past, present, _, v) in &cache {
                io.bind_input(past, v)?;
                io.bind_output_to_device(present, &cpu)?;
            }
            let mut out = self.dec.run_binding(&io)?;
            let next = argmax(
                out.get("logits")
                    .context("missing logits")?
                    .try_extract_tensor::<f32>()?
                    .1,
            )?;
            if next == 2 {
                break;
            }
            id = next as i64;
            let piece = self.vocab.get(next).context("unknown token")?;
            if !piece.is_empty() {
                if let Some(b) = byte(piece) {
                    bytes.push(b);
                } else {
                    flush(&mut text, &mut bytes);
                    text.push_str(piece);
                }
            }
            // The cached branch emits empty cross-attention tensors. Keep the first ones.
            for (_, present, decoder, v) in &mut cache {
                if step == 0 || *decoder {
                    *v = out.remove(present.as_str()).context("missing present")?;
                }
            }
        }
        flush(&mut text, &mut bytes);
        Ok(text.strip_prefix(' ').unwrap_or(&text).to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, time::Instant};
    #[test]
    fn byte_edges() {
        let mut bytes = vec![byte("<0xEB>").unwrap(), byte("<0x82>").unwrap()];
        let mut text = String::new();
        flush(&mut text, &mut bytes);
        assert!(text.is_empty());
        bytes.extend([65, 255, 66]);
        flush(&mut text, &mut bytes);
        assert_eq!(text, "AB");
        assert_eq!(byte("<0xZZ>"), None);
        assert!(vocabulary(b"{}").is_err());
        for n in [0, 1600, 4000, 16000] {
            assert!(!audible(&vec![0.; n], false));
        }
        let mut x = vec![0.1; 50 * SR];
        x[13 * SR..15 * SR].fill(0.);
        let parts = split(&x);
        assert_eq!(parts[0].len(), 14 * SR);
        assert!(parts.iter().all(|q| (3 * SR..=24 * SR).contains(&q.len())));
    }
    // Match an extra suffix after the unsplit ending even when punctuation or
    // an earlier word changed. Do not count a recovered reference ending.
    fn added_tail(label: &str, raw: &str, out: &str) -> bool {
        let clean = |s: &str| {
            s.chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
                .to_lowercase()
        };
        let r = clean(raw);
        let a = clean(out);
        let anchor = r
            .char_indices()
            .rev()
            .nth(7)
            .map_or(r.as_str(), |(i, _)| &r[i..]);
        // With paired utterances the unsplit decoder sometimes drops the
        // second sentence. Its restored opening is not an invented suffix.
        let reference = clean(label);
        !anchor.is_empty()
            && a.rsplit_once(anchor).is_some_and(|(_, tail)| {
                let start = tail.chars().take(4).collect::<String>();
                !tail.is_empty()
                    && !reference.ends_with(tail)
                    && !(start.chars().count() == 4 && reference.contains(&start))
            })
    }
    #[test]
    fn tail_regression() {
        assert!(added_tail("죽었다", "죽었다.", "죽었다 나"));
        assert!(added_tail("밝혔다", "밝혔다.", "밝혔다 그래서 저는 그런"));
        assert!(!added_tail("말했다", "말했", "말했다"));
    }
    #[test]
    #[ignore = "recheck stored test300 outputs without loading ORT"]
    fn replay_tails() -> Result<()> {
        for group in ["raw", "vad", "pairs"] {
            let rows: Vec<[String; 4]> = serde_json::from_slice(&fs::read(
                std::env::temp_dir().join(format!("170-final-{group}.json")),
            )?)?;
            assert_eq!(rows.len(), if group == "pairs" { 150 } else { 300 });
            let mut counts = [0; 3];
            for row in rows {
                for (j, out) in row[1..].iter().enumerate() {
                    assert!(!out.contains('�'));
                    counts[j] += usize::from(added_tail(&row[0], &row[1], out));
                }
            }
            eprintln!("{group}: {counts:?}");
            assert_eq!(counts[2], 0);
        }
        Ok(())
    }
    include!("../../tests/fixtures/moonshine.rs");
    fn env(root: &Path) -> &'static Environment {
        static ENV: std::sync::OnceLock<Environment> = std::sync::OnceLock::new();
        ENV.get_or_init(|| {
            crate::runtime::load(&root.join(".cache/soritype-runtime/cpu"), Device::Cpu).unwrap()
        })
    }
    #[test]
    #[ignore = "local public FLEURS fixtures"]
    fn test300() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../..")
            .canonicalize()?;
        let base = root.join(".cache/tmp/models-v3");
        let env = env(&root);
        let rows = fs::read_to_string(base.join("ko.jsonl"))?
            .lines()
            .map(serde_json::from_str)
            .collect::<serde_json::Result<Vec<(String, String)>>>()?;
        assert_eq!(rows.len(), 300);
        let mut vad = crate::vad::Vad::new(env, &root.join("dist/soritype/models"))?;
        let mut m = Moonshine::new(env, &base.join("moonshine_tiny"), 4)?;
        for group in ["raw", "vad", "pairs"] {
            let mut stats = [(0, 0, 0); 3];
            let mut total = 0;
            let count = if group == "pairs" { 150 } else { 300 };
            let mut records = vec![];
            for k in 0..count {
                let i = if group == "pairs" { k * 2 } else { k };
                let mut x = audio(&base, i)?;
                let mut label = rows[i].0.clone();
                if group == "pairs" {
                    x.extend(audio(&base, i + 1)?);
                    label.push_str(&rows[i + 1].0);
                }
                if group == "vad" {
                    let p = vad.probabilities(&x)?;
                    let idx = crate::vad::indices(&crate::vad::regions(&p, x.len()));
                    x = x[idx.first().context("no speech")?[0]..idx.last().unwrap()[1]].to_vec();
                }
                let raw = m.decode(&x, || false)?;
                // The Python reference exhausted its 13/s budget only on FLEURS test index 21.
                if group == "raw" && i != 21 {
                    assert_eq!(raw, rows[i].1, "reference {i}");
                }
                let divided = x.len() > 14 * SR;
                let old = if x.len() > 14 * SR {
                    crate::dsp::split_at_silence(&x, 14)
                        .into_iter()
                        .filter(|p| audible(p, divided))
                        .map(|p| m.decode(p, || false))
                        .collect::<Result<Vec<_>>>()?
                        .join(" ")
                } else {
                    raw.clone()
                };
                let app = if x.len() > 24 * SR || !audible(&x, false) {
                    m.transcribe(&x)?
                } else {
                    raw.clone()
                };
                for (j, out) in [&raw, &old, &app].iter().enumerate() {
                    let (e, n) = crate::answer::edits(&label.to_lowercase(), &out.to_lowercase());
                    if j == 0 {
                        total += n
                    }
                    stats[j].0 += e;
                    stats[j].1 += out.matches('�').count();
                    if added_tail(&label, &raw, out) {
                        stats[j].2 += 1;
                    }
                }
                records.push((label, raw, old, app));
            }
            fs::write(
                std::env::temp_dir().join(format!("170-final-{group}.json")),
                serde_json::to_vec(&records)?,
            )?;
            eprintln!("{group} {total} raw/14/24 {stats:?}");
            assert!(
                stats[2].0
                    <= match group {
                        "raw" => 1234,
                        "vad" => 1209,
                        _ => 1340,
                    }
            );
            assert_eq!(stats[2].1, 0);
            assert_eq!(stats[2].2, 0);
        }
        Ok(())
    }
    #[test]
    #[ignore = "local public FLEURS fixtures"]
    fn light300() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../..")
            .canonicalize()?;
        let base = root.join(".cache/tmp/models-v3");
        let mut e = Engine::new(env(&root), &base.join("int4"), Device::Cpu, 4)?;
        let (mut errors, mut n) = (0, 0);
        for (i, row) in fs::read_to_string(base.join("ko.jsonl"))?
            .lines()
            .enumerate()
        {
            let (label, _): (String, String) = serde_json::from_str(row)?;
            let (a, b) = crate::answer::edits(
                &label.to_lowercase(),
                &e.transcribe(&audio(&base, i)?)?.to_lowercase(),
            );
            errors += a;
            n += b;
        }
        assert_eq!(n, 14049);
        assert!((100. * errors as f64 / n as f64 - 4.43).abs() <= 0.05);
        Ok(())
    }
    fn audio(base: &Path, i: usize) -> Result<Vec<f32>> {
        Ok(fs::read(base.join(format!("{i}.pcm")))?
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect())
    }
    #[test]
    #[ignore = "only on idle host with local packs"]
    fn latency_5s() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../..")
            .canonicalize()?;
        let base = root.join(".cache/tmp/models-v3");
        let env = env(&root);
        let audio = audio(&base, 0)?;
        let x = &audio[..80000];
        for dir in [
            root.join("dist/soritype/models/int8"),
            base.join("int4"),
            base.join("moonshine_tiny"),
        ] {
            let mut e = Engine::new(env, &dir, Device::Cpu, 4)?;
            crate::answer::validate(crate::answer::measure(&mut e)?)?;
            for _ in 0..3 {
                e.transcribe(x)?;
            }
            let mut samples = vec![];
            for _ in 0..20 {
                let start = Instant::now();
                e.transcribe(x)?;
                samples.push(start.elapsed().as_secs_f64() * 1000.);
            }
            samples.sort_by(f64::total_cmp);
            eprintln!(
                "{:?} {:.2} ms",
                dir.file_name(),
                (samples[9] + samples[10]) / 2.
            );
        }
        Ok(())
    }
}
