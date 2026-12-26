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
/// Exported packs use an existing text member so older ZIP readers still accept them.
pub fn training_language(dir: &std::path::Path) -> Result<crate::language::Language> {
    Ok(language_tag(dir)?.unwrap_or_default())
}

pub fn language_tag(dir: &std::path::Path) -> Result<Option<crate::language::Language>> {
    use std::io::Read;
    let path = dir.join("NOTICE.txt");
    if !path.try_exists()? {
        return Ok(None);
    }
    crate::update::archive::regular(&path)?;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(65536)
        .read_to_end(&mut bytes)?;
    let notice = String::from_utf8_lossy(&bytes);
    let mut tags = notice
        .lines()
        .filter_map(|s| s.strip_prefix("Training language:"));
    let Some(code) = tags.next() else {
        return Ok(None);
    };
    ensure!(
        tags.next().is_none(),
        crate::text::duplicate_training_language()
    );
    crate::language::Language::parse(code.trim())
        .map(Some)
        .ok_or_else(|| anyhow::anyhow!(crate::text::unknown_training_language()))
}

fn sample(lang: crate::language::Language) -> (&'static [u8], &'static str) {
    match lang.code() {
        "ar" => (
            include_bytes!("fleurs-ar.pcm"),
            "قد يختار هؤلاء الأزواج وضع خطة تبني لأطفالهم.",
        ),
        "de" => (
            include_bytes!("fleurs-de.pcm"),
            "Man darf gespannt sein, was aus der Tastatur werden wird, wenn etwas Neueres daherkommt.",
        ),
        "el" => (
            include_bytes!("fleurs-el.pcm"),
            "Στο θερμό κλίμα της Μέσης Ανατολής, η στέγη δεν ήταν τόσο σημαντική.",
        ),
        "en" => (
            include_bytes!("fleurs-en.pcm"),
            "Television reports show white smoke coming from the plant.",
        ),
        "es" => (
            include_bytes!("fleurs-es.pcm"),
            "Los luchadores compañeros de Luna también le rindieron homenaje.",
        ),
        "fr" => (
            include_bytes!("fleurs-fr.pcm"),
            "Une bombe a explosé devant le bureau du gouverneur général.",
        ),
        "it" => (
            include_bytes!("fleurs-it.pcm"),
            "Eppure gli uccelli hanno molte caratteristiche che li accomunano ai dinosauri.",
        ),
        "ja" => (
            include_bytes!("fleurs-ja.pcm"),
            "群島や湖では、必ずしもヨットは必要ありません。",
        ),
        "nl" => (
            include_bytes!("fleurs-nl.pcm"),
            "Je kunt de skiroute zien als een wandelroute.",
        ),
        "pl" => (
            include_bytes!("fleurs-pl.pcm"),
            "Dom nie odgrywał szczególnie istotnej roli w ciepłym klimacie Bliskiego Wschodu.",
        ),
        "pt" => (
            include_bytes!("fleurs-pt.pcm"),
            "A zona Schengen, no entanto, funciona como um país nesse aspecto.",
        ),
        "vi" => (
            include_bytes!("fleurs-vi.pcm"),
            "Tuy nhiên loài chim vẫn có rất nhiều điểm giống với khủng long.",
        ),
        "zh" => (
            include_bytes!("fleurs-zh.pcm"),
            "他随后被转送到剑桥的阿登布鲁克医院。",
        ),
        _ => unreachable!("missing language sample"),
    }
}

pub fn measure_pack(engine: &mut Engine, dir: &std::path::Path) -> Result<f64> {
    // Import validates the notice strictly. Older installations may have unreadable metadata.
    let lang = training_language(dir).unwrap_or_default();
    if lang.korean() {
        return measure(engine);
    }
    let (pcm, label) = sample(lang);
    let x: Vec<_> = pcm.iter().map(|&b| b as i8 as f32 / 128.).collect();
    let text = engine.dictate(&x, lang, false)?;
    Ok(sample_error(lang, label, &text))
}

fn sample_error(lang: crate::language::Language, label: &str, text: &str) -> f64 {
    let text = text.to_lowercase();
    let rate = |reference: &str| {
        let (e, n) = edits(reference, &text);
        e as f64 / n as f64
    };
    let score = rate(&label.to_lowercase());
    if lang.code() == "zh" {
        score.min(rate("他隨後被轉送到劍橋的阿登布魯克醫院。"))
    } else {
        score
    }
}

#[test]
fn chinese_scripts() {
    let lang = crate::language::Language::parse("zh").unwrap();
    let (_, label) = sample(lang);
    for text in [label, "他隨後被轉送到劍橋的阿登布魯克醫院。"] {
        assert_eq!(sample_error(lang, label, text), 0.);
    }
}

#[test]
fn all_samples_reject_noise() {
    for lang in crate::language::Language::all().filter(|l| !l.korean()) {
        let (pcm, label) = sample(lang);
        assert!(!pcm.is_empty());
        for wrong in ["", "xyz xyz xyz", "危危危危危危危危"] {
            assert!(validate(sample_error(lang, label, wrong)).is_err());
        }
    }
}

pub fn validate(rate: f64) -> Result<()> {
    ensure!(
        rate <= 0.20,
        crate::text::speech_test_failed_cer_check_model(rate)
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

#[test]
#[ignore = "local original packs and CUDA runtime"]
fn original_languages() -> Result<()> {
    use crate::runtime::{self, Device};
    let w = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let env = runtime::load(&w.join(".cache/soritype-runtime/cuda"), Device::Cuda)?;
    let stage = crate::update::archive::Stage::new(&std::env::temp_dir())?;
    for dev in [Device::Cpu, Device::Cuda] {
        let mut e = Engine::new(
            &env,
            &w.join("dist/soritype/models").join(dev.folder()),
            dev,
            8,
        )?;
        for invalid in [
            "Training language: zz",
            "Training language: en\nTraining language: vi",
        ] {
            std::fs::write(stage.0.join("NOTICE.txt"), invalid)?;
            assert!(training_language(&stage.0).is_err());
            validate(measure_pack(&mut e, &stage.0)?)?;
        }
        let notice = stage.0.join("NOTICE.txt");
        std::fs::remove_file(&notice)?;
        std::fs::create_dir(&notice)?;
        assert!(training_language(&stage.0).is_err());
        validate(measure_pack(&mut e, &stage.0)?)?;
        std::fs::remove_dir(&notice)?;
        for lang in crate::language::Language::all() {
            std::fs::write(
                stage.0.join("NOTICE.txt"),
                format!("Training language: {}", lang.code()),
            )?;
            let rate = measure_pack(&mut e, &stage.0)?;
            println!("{dev:?} {} {rate}", lang.code());
            validate(rate)?;
        }
    }
    Ok(())
}
