use soritype::{audio::*, dsp::resample};
#[test]
fn catalog() {
    for r in [0., -1., 1., f64::NAN, f64::INFINITY, 1e9] {
        assert!(rate(r).is_err())
    }
    assert!(names(&[], -1).is_empty());
    let devices: Vec<_> = [
        "사운드 매퍼",
        "USB",
        "USB",
        "USB (2)",
        "Sound Mapper",
        "other",
        "speaker",
    ]
    .into_iter()
    .enumerate()
    .map(|(i, n)| Device {
        index: i as i32,
        name: n.into(),
        host: i32::from(i == 5),
        inputs: i32::from(i != 6),
        rate: 48000.,
    })
    .collect();
    let v = names(&devices, 0);
    assert_eq!(
        v,
        [
            (1, "USB".into()),
            (2, "USB (3)".into()),
            (3, "USB (2)".into())
        ]
    );
    assert!(names(&devices, -1).is_empty());
    assert_eq!(
        Choice::resolve(&v, None, Some("USB (3)".into())).index,
        Some(2)
    );
    let gone = Choice::resolve(&v, None, Some("gone".into()));
    assert_eq!(gone.index, None);
    assert_eq!(gone.name.as_deref(), Some("gone"));
    assert_eq!(
        Choice::resolve(&v, Some(1), Some("USB (3)".into())).index,
        Some(1)
    );
}
#[test]
fn overflow() {
    let r = Ring::new(16000).unwrap();
    assert!(r.first_us().is_none());
    r.push(&[1.; 32], false, 937);
    r.push(&vec![0.; 160000], false, 1000);
    assert_eq!(r.first_us(), Some(937));
    assert_eq!(r.loss(), (1, 32));
    assert!(r.seconds() > 10.);
    let mut rec = Recording::new(16000);
    rec.drain(&r, None);
    r.push(&[2.; 80], true, 20);
    let (x, p) = rec.finish(&r, None);
    assert_eq!(x.len(), 160080);
    assert_eq!(x[0], 1.);
    assert_eq!(x.last(), Some(&2.));
    assert!(p.is_none());
    assert_eq!(r.loss(), (2, 32));
}
fn compare(hz: usize, n: usize) {
    let ring = Ring::new(hz).unwrap();
    let mut rec = Recording::new(hz);
    let x: Vec<_> = (0..n)
        .map(|i| ((i * 59 % 101) as f32 - 50.) / 60.)
        .collect();
    let mut offset = 0;
    for size in [1, 77, 513, hz / 10, 2048, hz / 11].into_iter().cycle() {
        if offset == n {
            break;
        }
        let next = n.min(offset + size);
        ring.push(&x[offset..next], false, 3000 + offset);
        if next != n {
            rec.drain(&ring, None)
        }
        offset = next
    }
    let (out, _) = rec.finish(&ring, None);
    let y = resample(&x, hz);
    assert_eq!(out.len(), y.len());
    assert!(out == y, "{hz} {n}");
    assert_eq!(ring.loss(), (0, 0));
    assert_eq!(ring.seconds(), n as f64 / hz as f64);
}
#[test]
fn boundaries() {
    for hz in [8000, 16000, 44100, 48000, 96000, 192000] {
        for n in [0, 1, 96, 97, 98, 321, 8001] {
            compare(hz, n)
        }
    }
}
#[test]
#[ignore = "120s across six rates, use --release"]
fn long() {
    for hz in [8000, 16000, 44100, 48000, 96000, 192000] {
        compare(hz, 120 * hz)
    }
}
