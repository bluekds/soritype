use ort::{ep, session::Session, value::Tensor};
use std::{path::PathBuf, time::Instant};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let gpu = match std::env::args().nth(1).as_deref() {
        Some("cuda") => true,
        Some("cpu") => false,
        _ => panic!("cpu | cuda"),
    };
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()?;
    let dll = PathBuf::from(std::env::args_os().nth(2).expect("ORT directory"))
        .join("onnxruntime.dll")
        .canonicalize()?;
    let t = Instant::now();
    let env = ort::init_from(dll)?.build()?;
    let mut b = Session::builder(&env)?
        .with_intra_threads(8)?
        .with_profiling(std::env::temp_dir().join(if gpu { "cuda" } else { "cpu" }))?;
    if gpu {
        b = b.with_execution_providers([ep::CUDA::default().build().error_on_failure()])?;
    }
    let mut s = b.commit_from_file(root.join(if gpu {
        "models/gpu_int8/encoder.onnx"
    } else {
        "models/int8/encoder.onnx"
    }))?;
    println!("load {:?} {:?}", t.elapsed(), s.inputs());
    let x: Vec<f32> = (0..12800).map(|i| (i as f32 * 0.01).sin()).collect();
    let shape = [1, 100, 128];
    let input = if gpu {
        Tensor::from_array((
            shape,
            x.into_iter().map(half::f16::from_f32).collect::<Vec<_>>(),
        ))?
        .into_dyn()
    } else {
        Tensor::from_array((shape, x))?.into_dyn()
    };
    let start = Instant::now();
    {
        let out = s.run(ort::inputs!["input_features"=>input])?;
        println!(
            "run {:?} outputs {} first {:?}",
            start.elapsed(),
            out.len(),
            out[0].dtype()
        );
    }
    println!("profile {:?}", s.end_profiling()?);
    Ok(())
}
