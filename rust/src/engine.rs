use crate::{
    dsp::{Mel, split},
    runtime::Device,
};
use anyhow::{Context, Result, ensure};
use half::f16;
use ort::{
    environment::Environment,
    ep,
    memory::{AllocationDevice, Allocator, AllocatorType, MemoryInfo, MemoryType},
    session::{Session, builder::GraphOptimizationLevel},
    value::{DynValue, Tensor, TensorElementType},
};
use std::path::Path;

// ▁ <|startofcontext|> <|startoftranscript|> <|pnc|> <|verbatim|> <|ko|>
pub const PROMPT: [i64; 6] = [13764, 7, 4, 5, 221, 110];
pub struct Cohere {
    enc: Session,
    dec: Session,
    device: Device,
    half: bool,
    cross: Vec<String>,
    past: Vec<String>,
    outputs: Vec<String>,
    kv: [usize; 4],
    pub mel: Mel,
    vocab: Vec<String>,
}

#[derive(Debug)]
pub struct ProviderError;
impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CUDA EP")
    }
}

fn session(env: &Environment, path: &Path, device: Device, threads: usize) -> Result<Session> {
    std::fs::File::open(path).with_context(|| path.display().to_string())?;
    let builder = || -> Result<_> {
        Session::builder(env)?
            .with_optimization_level(GraphOptimizationLevel::All)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .with_intra_threads(threads)
            .map_err(|e| anyhow::anyhow!("{e}"))
    };
    let mut b = if device == Device::Cuda {
        builder().context(ProviderError)?
    } else {
        builder()?
    };
    // CPU fallback can reuse a CUDA environment with a small non-spinning pool.
    if device == Device::Cpu {
        b = b
            .with_independent_thread_pool()
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }
    if device == Device::Cpu
        && (path.ends_with("encoder.onnx") || path.ends_with("encoder_model.onnx"))
    {
        b = b
            .with_intra_op_spinning(false)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }
    if device == Device::Cuda {
        b = b
            .with_execution_providers([ep::CUDA::default().build().error_on_failure()])
            .map_err(|e| anyhow::anyhow!("{e}"))
            .context(ProviderError)?;
    }
    match b.commit_from_file(path) {
        Err(e)
            if device == Device::Cuda
                && !matches!(
                    e.code(),
                    ort::error::ErrorCode::NoSuchFile
                        | ort::error::ErrorCode::InvalidProtobuf
                        | ort::error::ErrorCode::InvalidGraph
                ) =>
        {
            Err(e).context(ProviderError)
        }
        result => Ok(result?),
    }
}

fn detok(pieces: &[String], ids: &[usize]) -> Result<String> {
    let mut bytes = vec![];
    for &id in ids {
        if id <= 254 {
            continue;
        }
        let p = pieces.get(id).context("token outside vocab")?;
        if p.len() == 6 && p.starts_with("<0x") && p.ends_with('>') {
            bytes.push(u8::from_str_radix(&p[3..5], 16)?)
        } else {
            bytes.extend(p.replace('▁', " ").as_bytes())
        }
    }
    let text = String::from_utf8_lossy(&bytes);
    Ok(text.strip_prefix(' ').unwrap_or(&text).to_owned())
}

fn argmax<T: PartialOrd>(v: &[T]) -> Result<usize> {
    ensure!(!v.is_empty(), "no logits");
    let mut best = 0;
    for i in 1..v.len() {
        if v[i] > v[best] {
            best = i
        }
    }
    Ok(best)
}
mod moonshine;
use moonshine::Moonshine;
pub enum Engine {
    Cohere(Box<Cohere>),
    Moonshine(Box<Moonshine>),
}
pub fn is_moonshine(dir: &Path) -> bool {
    moonshine_path(dir).is_some()
}
fn moonshine_path(dir: &Path) -> Option<std::path::PathBuf> {
    let has = |p: &Path| {
        ["encoder_model.onnx", "decoder_model_merged.onnx"]
            .iter()
            .all(|n| p.join(n).is_file())
    };
    if !dir.join("tokenizer.json").is_file() {
        return None;
    }
    [dir.to_owned(), dir.join("onnx")]
        .into_iter()
        .find(|p| has(p))
}
impl Engine {
    pub fn new(env: &Environment, model: &Path, device: Device, threads: usize) -> Result<Self> {
        if is_moonshine(model) {
            Ok(Self::Moonshine(Box::new(Moonshine::new(
                env, model, threads,
            )?)))
        } else {
            ensure!(
                [
                    "encoder.onnx",
                    "decoder.onnx",
                    "mel_filters.npy",
                    "vocab.json"
                ]
                .iter()
                .all(|name| model.join(name).is_file()),
                "incomplete Cohere or Moonshine model: {}",
                model.display()
            );
            Ok(Self::Cohere(Box::new(Cohere::new(
                env, model, device, threads,
            )?)))
        }
    }
    pub fn device(&self) -> Device {
        match self {
            Self::Cohere(e) => e.device(),
            Self::Moonshine(_) => Device::Cpu,
        }
    }
    pub fn dictate(
        &mut self,
        x: &[f32],
        language: crate::language::Language,
        clean: bool,
    ) -> Result<String> {
        match self {
            Self::Cohere(e) => e.dictate(x, language, clean),
            Self::Moonshine(e) => {
                anyhow::ensure!(language.korean(), crate::text::tiny_language_error());
                e.transcribe(x)
            }
        }
    }
    pub fn transcribe(&mut self, x: &[f32]) -> Result<String> {
        match self {
            Self::Cohere(e) => e.transcribe(x),
            Self::Moonshine(e) => e.transcribe(x),
        }
    }
    /// Run real inference even when transcription would skip silent audio.
    pub fn warm_up(&mut self) -> Result<()> {
        match self {
            Self::Cohere(e) => e.transcribe(&[0.; 16000]).map(drop),
            Self::Moonshine(_) => self.keep_warm(),
        }
    }
    pub fn keep_warm(&mut self) -> Result<()> {
        self.warm_until(|| false)
    }
    pub fn warm_until(&mut self, stop: impl Fn() -> bool) -> Result<()> {
        match self {
            Self::Cohere(e) => e.warm_until(stop),
            Self::Moonshine(e) => e.decode(&[0.; 4000], stop).map(drop),
        }
    }
    pub fn limit(n: usize) -> usize {
        Cohere::limit(n)
    }

    /// Try the GPU sessions and warm-up against an already loaded GPU runtime.
    /// The caller surfaces the fallback reason. Strict self-tests call new directly.
    pub fn open_auto(
        env: &Environment,
        models: &Path,
        threads: usize,
    ) -> Result<(Self, Option<anyhow::Error>)> {
        let open = |device: Device| -> Result<Self> {
            let mut engine = Self::new(env, &models.join(device.folder()), device, threads)?;
            engine.transcribe(&[0.; 16000])?;
            crate::answer::validate(crate::answer::measure_pack(
                &mut engine,
                &models.join(device.folder()),
            )?)?;
            Ok(engine)
        };
        if !crate::runtime::CUDA_SUPPORTED {
            return Ok((open(Device::Cpu)?, None));
        }
        match open(Device::Cuda) {
            Ok(gpu) => Ok((gpu, None)),
            Err(reason) => Ok((
                open(Device::Cpu).with_context(|| format!("CPU fallback after {reason:#}"))?,
                Some(reason),
            )),
        }
    }
}
impl Cohere {
    pub fn device(&self) -> Device {
        self.device
    }

    pub fn new(env: &Environment, model: &Path, device: Device, threads: usize) -> Result<Self> {
        let threads = if threads == 0 {
            (std::thread::available_parallelism().map_or(2, usize::from) / 2).clamp(1, 8)
        } else {
            threads
        };
        let mel = Mel::load(&model.join("mel_filters.npy"))?;
        let vocab: Vec<String> = serde_json::from_slice(&std::fs::read(model.join("vocab.json"))?)?;
        ensure!(vocab.len() > 13764, "invalid vocab");
        let (enc, dec) = std::thread::scope(|scope| -> Result<_> {
            let decoder =
                scope.spawn(|| session(env, &model.join("decoder.onnx"), device, threads.min(4)));
            let enc = session(env, &model.join("encoder.onnx"), device, threads)?;
            Ok((
                enc,
                decoder
                    .join()
                    .map_err(|_| anyhow::anyhow!("decoder initialization panic"))??,
            ))
        })?;
        let input = enc.inputs().first().context("missing encoder input")?;
        let half = match input.dtype().tensor_type() {
            Some(TensorElementType::Float16) => true,
            Some(TensorElementType::Float32) => false,
            _ => anyhow::bail!("unsupported model dtype"),
        };
        let cross: Vec<_> = enc.outputs().iter().map(|o| o.name().to_owned()).collect();
        let past: Vec<_> = dec
            .inputs()
            .iter()
            .filter(|i| i.name().starts_with("past_"))
            .collect();
        let shape = past
            .first()
            .context("no KV cache")?
            .dtype()
            .tensor_shape()
            .context("invalid KV cache")?;
        ensure!(
            shape.len() == 4 && shape[1] > 0 && shape[3] > 0,
            "invalid KV shape"
        );
        let kv = [1, shape[1] as usize, 0, shape[3] as usize];
        let past: Vec<_> = past.iter().map(|i| i.name().to_owned()).collect();
        let outputs: Vec<_> = dec.outputs().iter().map(|o| o.name().to_owned()).collect();
        ensure!(
            !cross.is_empty()
                && outputs.len() == 1 + past.len()
                && outputs[0] == "logits"
                && past
                    .iter()
                    .zip(&outputs[1..])
                    .all(|(p, o)| p.strip_prefix("past_") == o.strip_prefix("present_")),
            "incompatible decoder layout"
        );
        Ok(Self {
            enc,
            dec,
            device,
            half,
            cross,
            past,
            outputs,
            kv,
            mel,
            vocab,
        })
    }
    pub fn decode(&mut self, features: &[f32], limit: usize) -> Result<Vec<usize>> {
        self.decode_until(features, limit, features.len() > 1000 * 128, PROMPT, || {
            false
        })
    }
    fn decode_until(
        &mut self,
        features: &[f32],
        limit: usize,
        shrink: bool,
        prompt: [i64; 6],
        stop: impl Fn() -> bool,
    ) -> Result<Vec<usize>> {
        ensure!(
            !features.is_empty() && features.len().is_multiple_of(128),
            "invalid mel"
        );
        let shape = [1, features.len() / 128, 128];
        let feats = if self.half {
            Tensor::from_array((
                shape,
                features
                    .iter()
                    .copied()
                    .map(f16::from_f32)
                    .collect::<Vec<_>>(),
            ))?
            .into_dyn()
        } else {
            Tensor::from_array((shape, features.to_vec()))?.into_dyn()
        };
        let gpu = self.device == Device::Cuda;
        let cpu = MemoryInfo::new(
            AllocationDevice::CPU,
            0,
            AllocatorType::Arena,
            MemoryType::Default,
        )?;
        let mem = if gpu {
            MemoryInfo::new(
                AllocationDevice::CUDA,
                0,
                AllocatorType::Device,
                MemoryType::Default,
            )?
        } else {
            cpu.to_owned()
        };
        let mut eio = self.enc.create_binding()?;
        eio.bind_input("input_features", &feats)?;
        for n in &self.cross {
            eio.bind_output_to_device(n, &mem)?
        }
        let cross = if shrink {
            let mut opts = ort::session::RunOptions::new()?;
            opts.set(
                "memory.enable_memory_arena_shrinkage",
                if gpu { "cpu:0;gpu:0" } else { "cpu:0" },
            )?;
            self.enc.run_binding_with_options(&eio, &opts)?
        } else {
            self.enc.run_binding(&eio)?
        };
        if stop() {
            return Ok(Vec::new());
        }
        let allocator = Allocator::new(&self.dec, mem.to_owned())?;
        // The initial zero-length past is opaque; do not construct a slice from it.
        let mut past: Vec<DynValue> = Vec::new();
        for _ in &self.past {
            past.push(if self.half {
                Tensor::<f16>::new(&allocator, self.kv)?.into_dyn()
            } else {
                Tensor::<f32>::new(&allocator, self.kv)?.into_dyn()
            });
        }
        let mut io = self.dec.create_binding()?;
        let mut tokens = Vec::with_capacity(limit.min(376));
        let mut ids = prompt.to_vec();
        for n in &self.cross {
            io.bind_input(n, &cross[n.as_str()])?;
        }
        for _ in 0..limit {
            if stop() {
                break;
            }
            io.clear_outputs();
            let input = Tensor::from_array(([1, ids.len()], ids))?;
            io.bind_input("input_ids", &input)?;
            for (n, v) in self.past.iter().zip(&past) {
                io.bind_input(n, v)?;
            }
            for (i, n) in self.outputs.iter().enumerate() {
                io.bind_output_to_device(n, if i == 0 { &cpu } else { &mem })?;
            }
            let mut out = self.dec.run_binding(&io)?;
            let logits = &out["logits"];
            ensure!(
                logits
                    .dtype()
                    .tensor_shape()
                    .is_some_and(|s| s.len() == 2 && s[0] == 1 && s[1] == self.vocab.len() as i64),
                "unexpected logits shape: {:?}",
                logits.dtype()
            );
            let next = if logits.dtype().tensor_type() == Some(TensorElementType::Float16) {
                argmax(logits.try_extract_tensor::<f16>()?.1)?
            } else {
                argmax(logits.try_extract_tensor::<f32>()?.1)?
            };
            if next == 3 {
                break;
            }
            tokens.push(next);
            for (v, n) in past.iter_mut().zip(&self.outputs[1..]) {
                *v = out.remove(n).context("missing present")?;
            }
            ids = vec![next as i64];
        }
        Ok(tokens)
    }
    pub fn token_ids(&mut self, x: &[f32]) -> Result<Vec<usize>> {
        self.tokens(x, PROMPT)
    }
    fn tokens(&mut self, x: &[f32], prompt: [i64; 6]) -> Result<Vec<usize>> {
        self.decode_until(
            &self.mel.features(x),
            Self::limit(x.len()),
            x.len() > 10 * crate::dsp::SR,
            prompt,
            || false,
        )
    }
    pub fn limit(n: usize) -> usize {
        (n as f64 / 16000. * 12.) as usize + 16
    }
    pub fn text(&self, parts: &[Vec<usize>]) -> Result<String> {
        self.join_text(parts, Default::default())
    }
    fn join_text(
        &self,
        parts: &[Vec<usize>],
        language: crate::language::Language,
    ) -> Result<String> {
        let strings = parts
            .iter()
            .map(|v| detok(&self.vocab, v))
            .collect::<Result<Vec<_>>>()?;
        Ok(join_segments(&strings, language))
    }

    pub fn transcribe(&mut self, x: &[f32]) -> Result<String> {
        self.dictate(x, Default::default(), false)
    }
    fn dictate(
        &mut self,
        x: &[f32],
        language: crate::language::Language,
        clean: bool,
    ) -> Result<String> {
        let ids = split(x)
            .iter()
            .map(|c| self.tokens(c, language.prompt(clean)))
            .collect::<Result<Vec<_>>>()?;
        self.join_text(&ids, language)
    }
    pub fn keep_warm(&mut self) -> Result<()> {
        self.warm_until(|| false)
    }
    pub fn warm_until(&mut self, stop: impl Fn() -> bool) -> Result<()> {
        self.decode_until(&self.mel.features(&[0.; 1600]), 4, false, PROMPT, stop)?;
        Ok(())
    }
}

#[test]
fn ties_and_bytes() {
    assert_eq!(argmax(&[1, 2, 2]).unwrap(), 1);
    let mut p = vec![String::new(); 259];
    p[255] = "▁가".into();
    p[256] = "<0xEB>".into();
    p[257] = "<0x82>".into();
    p[258] = "<0x98>".into();
    assert_eq!(detok(&p, &[3, 255, 256, 257, 258]).unwrap(), "가나");
}

#[test]
fn nested_graph_pair_is_atomic() -> Result<()> {
    let tmp = crate::update::archive::Stage::new(&std::env::temp_dir())?;
    let dir = &tmp.0;
    std::fs::create_dir(dir.join("onnx"))?;
    for name in [
        "tokenizer.json",
        "encoder_model.onnx",
        "onnx/encoder_model.onnx",
        "onnx/decoder_model_merged.onnx",
    ] {
        std::fs::write(dir.join(name), [])?;
    }
    assert_eq!(moonshine_path(dir), Some(dir.join("onnx")));
    std::fs::write(dir.join("decoder_model_merged.onnx"), [])?;
    assert_eq!(moonshine_path(dir), Some(dir.clone()));
    Ok(())
}

fn join_segments(strings: &[String], language: crate::language::Language) -> String {
    strings
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(language.separator())
}
#[test]
fn segment_spacing() {
    for (code, want) in [
        ("ja", "日本語"),
        ("zh", "日本語"),
        ("en", "日本 語"),
        ("ko", "日本 語"),
    ] {
        assert_eq!(
            join_segments(
                &[" 日本 ".into(), "".into(), " 語 ".into()],
                crate::language::Language::parse(code).unwrap()
            ),
            want
        )
    }
}
