fn trim(vad: &mut crate::vad::Vad, x: &[f32]) -> Result<Vec<f32>> {
    if x.len() < 3200 {
        return Ok(vec![]);
    }
    let p = vad.probabilities(x)?;
    let idx = crate::vad::indices(&crate::vad::regions(&p, x.len()));
    Ok(idx
        .first()
        .zip(idx.last())
        .map(|(a, b)| x[a[0]..b[1]].to_vec())
        .unwrap_or_default())
}
fn cough(n: usize) -> Vec<f32> {
    // deterministic loud broadband burst
    let mut s = 12345u32;
    (0..n)
        .map(|_| {
            s = s.wrapping_mul(1103515245).wrapping_add(12345);
            ((s >> 8) as f32 / 16777216. - 0.5) * 1.8
        })
        .collect()
}
fn wav(path: &Path) -> Result<Vec<f32>> {
    let d = fs::read(path)?;
    let k = d.windows(4).position(|w| w == b"data").context("data")? + 8;
    Ok(d[k..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes(*b) as f32 / 32768.)
        .collect())
}
#[test]
#[ignore = "local short Korean WAV fixtures"]
fn opus2_short() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()?;
    let base = root.join(".cache/tmp/models-v3");
    let mut vad = crate::vad::Vad::new(env(&root), &root.join("dist/soritype/models"))?;
    let mut model = Moonshine::new(env(&root), &base.join("moonshine_tiny"), 4)?;
    let m = &mut model;
    let dir = root.join(".cache/tmp/r170-opus-tmp/short");
    for i in 0..8 {
        let raw = wav(&dir.join(format!("w{i}.wav")))?;
        for sc in [1.0f32, 0.3, 0.1, 0.03] {
            let x: Vec<f32> = raw.iter().map(|v| v * sc).collect();
            let t = trim(&mut vad, &x)?;
            let out = m.transcribe(&t)?;
            eprintln!("w{i} x{sc} {out}");
            assert!(!out.is_empty() && !out.contains('�'));
            assert_eq!(out, m.decode(&t, || false)?);
        }
    }
    Ok(())
}
fn nofilter(m: &mut Moonshine, x: &[f32]) -> Result<String> {
    let mut v = vec![];
    for p in split(x) {
        let s = m.decode(p, || false)?;
        if !s.is_empty() {
            v.push(s)
        }
    }
    Ok(v.join(" "))
}
#[test]
#[ignore = "local FLEURS and Moonshine fixtures"]
fn opus3_floor() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()?;
    let base = root.join(".cache/tmp/models-v3");
    let mut vad = crate::vad::Vad::new(env(&root), &root.join("dist/soritype/models"))?;
    let mut model = Moonshine::new(env(&root), &base.join("moonshine_tiny"), 4)?;
    let m = &mut model;
    let rows = fs::read_to_string(base.join("ko.jsonl"))?
        .lines()
        .map(serde_json::from_str)
        .collect::<serde_json::Result<Vec<(String, String)>>>()?;
    // A: single clip, scale before VAD (as the app sees it)
    {
        let sc = 0.1f32;
        let (mut vadnone, mut te, mut de, mut tc, mut dc, mut tot) = (0, 0, 0, 0, 0, 0);
        for (i, row) in rows.iter().enumerate().take(60) {
            let x: Vec<f32> = audio(&base, i)?.iter().map(|v| v * sc).collect();
            let label = row.0.to_lowercase();
            let n = crate::answer::edits(&label, "").1;
            tot += n;
            let t = trim(&mut vad, &x)?;
            if t.is_empty() {
                vadnone += 1;
                tc += n;
                dc += n;
                continue;
            }
            let a = m.transcribe(&t)?;
            let b = nofilter(m, &t)?;
            te += usize::from(a.trim().is_empty());
            de += usize::from(b.trim().is_empty());
            tc += crate::answer::edits(&label, &a.to_lowercase()).0;
            dc += crate::answer::edits(&label, &b.to_lowercase()).0;
        }
        assert_eq!((te, tc), (de, dc));
        eprintln!(
            "A scale {sc}: VAD none {vadnone}/60 | transcribe empty {te} CER {:.2}% | no-filter empty {de} CER {:.2}%",
            100. * tc as f64 / tot as f64,
            100. * dc as f64 / tot as f64
        );
    }
    // B: three clips concatenated (>24 s), optional loud burst after the first clip, all scaled together
    for with_cough in [false, true] {
        for sc in [1.0f32, 0.3, 0.1] {
            if with_cough && sc == 1. {
                continue;
            }
            let (mut cases, mut skipped_cases, mut skipped_parts, mut tc, mut dc, mut tot) =
                (0, 0, 0, 0, 0, 0);
            for k in 0..20 {
                let ids = [3 * k, 3 * k + 1, 3 * k + 2];
                let mut x = vec![];
                let mut label = String::new();
                for (j, &i) in ids.iter().enumerate() {
                    x.extend(audio(&base, i)?.iter().map(|v| v * sc));
                    if j == 0 && with_cough {
                        x.extend(vec![0.; 1600]);
                        x.extend(cough(4800));
                        x.extend(vec![0.; 4800]);
                    }
                    if !label.is_empty() {
                        label.push(' ')
                    }
                    label += &rows[i].0.to_lowercase();
                }
                let t = trim(&mut vad, &x)?;
                if t.len() <= 24 * SR {
                    continue;
                }
                cases += 1;

                let parts = split(&t);
                let sk = parts.iter().filter(|p| !audible(p, true)).count();
                skipped_parts += sk;
                skipped_cases += usize::from(sk > 0);
                let a = m.transcribe(&t)?;
                let b = nofilter(m, &t)?;
                tot += crate::answer::edits(&label, "").1;
                tc += crate::answer::edits(&label, &a.to_lowercase()).0;
                dc += crate::answer::edits(&label, &b.to_lowercase()).0;
            }
            assert_eq!((cases, skipped_parts, tc), (19, 0, dc));
            eprintln!(
                "B cough={with_cough} scale {sc}: cases {cases}, cases with skip {skipped_cases}, skipped parts {skipped_parts} | transcribe CER {:.2}% | no-filter CER {:.2}%",
                100. * tc as f64 / tot.max(1) as f64,
                100. * dc as f64 / tot.max(1) as f64
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "local FLEURS and Moonshine fixtures"]
fn agy_quiet() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()?;
    let base = root.join(".cache/tmp/models-v3");
    let mut vad = crate::vad::Vad::new(env(&root), &root.join("dist/soritype/models"))?;
    let mut m = Moonshine::new(env(&root), &base.join("moonshine_tiny"), 4)?;
    for n in [4000, 8000, 16000] {
        assert_eq!(m.transcribe(&vec![0.; n])?, "");
    }
    let noise: Vec<_> = cough(12 * SR)
        .as_chunks::<12>()
        .0
        .iter()
        .map(|x| x.iter().sum::<f32>() / 180.)
        .collect();
    assert_eq!(m.transcribe(&noise)?, "");
    eprintln!("silence and noise empty");
    let mut check = |x: &[f32], count| -> Result<()> {
        let parts = split(x);
        assert_eq!(parts.len(), count);
        for p in &parts {
            assert!(audible(p, count > 1));
            let out = m.decode(p, || false)?;
            eprintln!("{} samples {} characters", p.len(), out.chars().count());
            assert!(!out.is_empty() && !out.contains('�'));
        }
        assert_eq!(m.transcribe(x)?, nofilter(&mut m, x)?);
        Ok(())
    };
    let first = audio(&base, 1)?;
    for i in [130, 170, 204] {
        let mut x = first.clone();
        x.extend(vec![0.; SR]);
        let next = audio(&base, i)?;
        x.extend(&next);
        if i == 170 {
            // 14.70 + 1 + 7.14 s does not split. Also exercise a longer pause.
            check(&x, 1)?;
            x.splice(first.len()..first.len(), vec![0.; 2 * SR]);
        }
        check(&x, 2)?;
    }
    let mut x: Vec<_> = (0..3200).map(|i| 0.3 * (i as f32 * 0.1).sin()).collect();
    for i in [0, 2] {
        x.extend(vec![0.; SR]);
        x.extend(trim(&mut vad, &audio(&base, i)?)?.iter().map(|v| v * 0.25));
    }
    check(&x, 2)?;
    let mut key = trim(&mut vad, &audio(&base, 130)?)?;
    key[1600..2240].fill(0.35);
    check(&key, 1)?;
    let tight = &first[24960..28480];
    assert!(!trim(&mut vad, tight)?.is_empty());
    check(tight, 1)
}
