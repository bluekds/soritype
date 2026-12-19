//! Known-answer check for functional inference, including translated x64 code.
use crate::engine::Engine;
use anyhow::{Result, ensure};

const REFERENCE: &str = "소방 구조 대원들이 결국 오후 11시 35분까지 불을 껐다.";
const PCM: &[u8; 220800] = include_bytes!("fleurs-ko-58.pcm");
pub const WRONG: u8 = 6;
fn cer(text: &str) -> f64 {
    let (errors, n) = edits(REFERENCE, text);
    errors as f64 / n as f64
}
pub fn edits(label: &str, text: &str) -> (usize, usize) {
    let reference: Vec<_> = label.chars().filter(|c| c.is_alphanumeric()).collect();
    let n = reference.len();
    let mut row: Vec<_> = (0..=n).collect();
    for c in text.chars().filter(|c| c.is_alphanumeric()) {
        let mut prev = row[0];
        row[0] += 1;
        for (j, &target) in reference.iter().enumerate() {
            let old = row[j + 1];
            row[j + 1] = (prev + usize::from(c != target))
                .min(old + 1)
                .min(row[j] + 1);
            prev = old;
        }
    }
    (row[n], n)
}
pub fn measure(engine: &mut Engine) -> Result<f64> {
    let x: Vec<_> = PCM
        .as_chunks::<2>()
        .0
        .iter()
        .map(|a| i16::from_le_bytes([a[0], a[1]]) as f32 / 32768.)
        .collect();
    let text = engine.transcribe(&x)?;
    // Moonshine spells the time in Korean. Keep the same error threshold.
    if matches!(engine, Engine::Moonshine(_)) {
        let (e, n) = edits(
            "소방 구조 대원들이 결국 오후 열한시 삼십오분까지 불을 껐다.",
            &text,
        );
        return Ok(e as f64 / n as f64);
    }
    Ok(cer(&text))
}
pub fn validate(rate: f64) -> Result<()> {
    ensure!(
        rate <= 0.20,
        "음성 인식 자체 시험에서 결과가 틀렸습니다 (CER {rate:.4}). 모델과 장치 호환성을 확인하세요."
    );
    Ok(())
}
#[test]
fn known_answer() {
    assert_eq!(cer("소방구조대원들이 결국 오후 11시35분까지 불을 껐다"), 0.);
    assert!(validate(cer("소방 구조 대원들이 결국 오후 11시 35분까지 불을 껐어")).is_ok());
    assert!(validate(cer("危危危危危危危危")).is_err());
    assert!(validate(cer("")).is_err());
    assert!(
        validate(cer(
            "소방 구조 대원들이 결국 오후 열한시 삼십오분까지 불을 껐다"
        ))
        .is_err()
    );
    assert!(validate(0.2).is_ok());
    assert!(validate(0.201).is_err());
}
