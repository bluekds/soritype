use Stroke::*;
use soritype::{clean::Cleaner, job::Job, output::*};
mod support;
use support::*;
fn output(f: &mut Fake) -> &'static str {
    deliver(f, "한글 ", TARGET, false, 0.45).0
}
#[test]
fn transaction() {
    let mut f = Fake::default();
    let old = f.items.clone();
    assert_eq!(
        deliver(&mut f, "한글 ", TARGET, false, 0.45),
        ("pasted", 0.)
    );
    assert_eq!(f.t, 0.45);
    assert_eq!(f.items, old);
    assert_eq!(f.sent, [vec![Down(17), Down(86), Up(86), Up(17)]]);
    assert_eq!(
        f.replaced[0],
        [
            (13, data("한글 ")),
            (60000, vec![0]),
            (60001, vec![0; 4]),
            (60002, vec![0; 4])
        ]
    );
    let mut f = Fake {
        items: vec![],
        ..Fake::default()
    };
    assert_eq!(output(&mut f), "pasted");
    assert!(f.items.is_empty());
    for id in [8, 17] {
        let mut f = Fake {
            items: vec![(2, vec![]), (id, vec![7])],
            ..Fake::default()
        };
        assert_eq!(output(&mut f), "pasted");
        assert_eq!(f.items, [(id, vec![7])]);
    }
}
#[test]
fn user_copy() {
    let mut f = Fake {
        change: Some(|f| f.ours = false),
        ..Fake::default()
    };
    assert_eq!(output(&mut f), "pasted");
    assert_eq!(f.replaced.len(), 1);
    let mut f = Fake {
        change: Some(|f| f.items = vec![(13, data("other"))]),
        ..Fake::default()
    };
    assert_eq!(output(&mut f), "pasted");
    assert_eq!(f.items[0].1, data("other"));
    let mut f = Fake {
        change: Some(|f| f.locked = true),
        ..Fake::default()
    };
    assert_eq!(output(&mut f), "pasted");
    assert_eq!(f.replaced.len(), 1);
}
#[test]
fn fallback() {
    for mut f in [
        Fake {
            locked: true,
            ..Fake::default()
        },
        Fake {
            oversize: true,
            ..Fake::default()
        },
        Fake {
            items: vec![(2, vec![])],
            ..Fake::default()
        },
        Fake {
            items: vec![(51000, data("private"))],
            ..Fake::default()
        },
        Fake {
            fail_once: true,
            ..Fake::default()
        },
    ] {
        let old = f.items.clone();
        assert_eq!(output(&mut f), "typed");
        assert_eq!(old, f.items);
        assert_eq!(f.sent.len(), 1);
    }
    assert_eq!(MAX, 33554432);
    assert!(allowed(15, ""));
    assert!(allowed(60000, "Rich Text Format"));
    assert!(!allowed(60000, "private"));
}
#[test]
fn focus_block_modifiers() {
    let mut f = Fake {
        mods: 0.1,
        ..Fake::default()
    };
    assert_eq!(output(&mut f), "pasted");
    assert!(f.t >= 0.55);
    let mut f = Fake {
        mods: 11.,
        ..Fake::default()
    };
    assert_eq!(output(&mut f), "held");
    assert!((10.0..10.03).contains(&f.t));
    assert_eq!(f.items[0].1, data("한글"));
    let mut f = Fake {
        focus: (1, 3),
        ..Fake::default()
    };
    assert_eq!(output(&mut f), "moved");
    assert!(f.sent.is_empty());
    f.locked = true;
    assert_eq!(output(&mut f), "lost");
    let mut f = Fake {
        blocked: true,
        ..Fake::default()
    };
    assert_eq!(output(&mut f), "blocked");
    assert_eq!(f.items[0].1, data("한글"));
    let mut f = Fake {
        move_on_replace: true,
        ..Fake::default()
    };
    assert_eq!(output(&mut f), "moved");
    assert!(f.sent.is_empty());
    assert_eq!(f.replaced.len(), 3);
}
#[test]
fn batches() {
    let text = format!("{}😀\n", "한".repeat(99));
    let mut f = Fake::default();
    assert_eq!(deliver(&mut f, &text, TARGET, true, 0.).0, "typed");
    assert_eq!(f.sent[0].len(), 100);
    assert_eq!(f.sent[0][99], Char(0xd83d));
    assert_eq!(f.sent[1], [Char(0xde00), Down(13), Up(13)]);
    let mut f = Fake {
        after_send: true,
        ..Fake::default()
    };
    assert_eq!(deliver(&mut f, &text, TARGET, true, 0.).0, "moved");
    assert_eq!(f.sent.len(), 1);
}
#[test]
fn job_log_and_history() {
    let mut job = Job {
        translate: None,
        translate_skip: false,
        audio: vec![0.; 16000],
        probs: Some(vec![1.; 31]),
        released: 0.,
        target: TARGET,
        typing: false,
        language: Default::default(),
        clean: true,
        space: true,
    };
    let mut f = Fake::default();
    let mut c = Cleaner::default();
    let r = job
        .finish(
            &mut f,
            &mut c,
            0.45,
            |_| panic!(),
            |_| Ok("어어 테스트".into()),
        )
        .unwrap();
    assert_eq!(r.how, "pasted");
    assert_eq!(r.text, "테스트");
    assert_eq!(r.release_ms, 0);
    assert_eq!(f.replaced[0][0].1, data("테스트 "));
    assert!(!r.line(false).contains("테스트"));
    assert!(r.line(true).contains("(원문: 어어 테스트)"));
    for (code, want) in [("ja", "語"), ("zh", "語"), ("en", "語 ")] {
        job.language = soritype::language::Language::parse(code).unwrap();
        let mut desk = Fake::default();
        job.finish(&mut desk, &mut c, 0., |_| panic!(), |_| Ok("語".into()))
            .unwrap();
        assert_eq!(desk.replaced[0][0].1, data(want));
    }
    job.audio.truncate(3100);
    assert_eq!(
        job.finish(&mut f, &mut c, 0., |_| panic!(), |_| panic!())
            .unwrap()
            .how,
        "nospeech"
    );
    job.audio.resize(16000, 0.);
    job.probs = None;
    assert_eq!(
        job.finish(&mut f, &mut c, 0., |_| Ok(vec![0.; 31]), |_| panic!())
            .unwrap()
            .how,
        "nospeech"
    );
}

#[test]
fn copy_waits_for_an_insertion() {
    // The hook runs inside the wait after Ctrl+V.
    let mut f = Fake {
        after_send: true,
        change: Some(|f| {
            assert!(!f.sent.is_empty());
            let mut other = Fake::default();
            assert!(!copy(&mut other, "최근 글"));
            assert!(other.replaced.is_empty());
        }),
        ..Fake::default()
    };
    assert_eq!(output(&mut f), "pasted");
    assert!(f.change.is_none());
    let mut f = Fake::default();
    // Other tests in this process can hold the same lock for a moment.
    while !copy(&mut f, "최근 글 ") {
        std::thread::yield_now()
    }
    assert_eq!(f.replaced[0][0].1, data("최근 글"));
    assert_eq!(f.replaced[0].len(), 4);
    assert!(f.sent.is_empty());
}

#[test]
fn modifier_pressed_again_before_next_poll() {
    let mut f = Fake {
        mods: 0.01,
        change: Some(|f| {
            assert!(f.sent.is_empty() && f.t >= f.mods);
            f.mods = 0.25;
        }),
        ..Fake::default()
    };
    let (how, sent) = deliver(&mut f, "ok", TARGET, false, 0.45);
    assert_eq!(how, "pasted");
    assert!((0.25..0.28).contains(&sent));
}

#[test]
fn translation_delivery() {
    for kind in [
        "translated",
        "translatefail",
        "translateskip",
        "moved",
        "lost",
    ] {
        let mut f = Fake::default();
        if kind == "lost" {
            f.locked = true
        }
        let job = Job {
            translate: (kind != "translateskip")
                .then(|| soritype::language::Language::parse("en").unwrap()),
            translate_skip: kind == "translateskip",
            audio: vec![0.; 16000],
            probs: Some(vec![1.; 31]),
            released: 0.,
            target: if kind == "moved" { (777, 888) } else { TARGET },
            typing: false,
            language: soritype::language::Language::parse(if kind == "translateskip" {
                "ja"
            } else {
                "ko"
            })
            .unwrap(),
            clean: false,
            space: true,
        };
        let r = job
            .finish_with(
                &mut f,
                &mut Cleaner::default(),
                0.,
                |_| panic!(),
                |_| Ok("안녕하세요".into()),
                |text| {
                    assert_ne!(kind, "translateskip");
                    assert_eq!(text, "안녕하세요");
                    if matches!(kind, "translatefail" | "lost") {
                        anyhow::bail!("failed")
                    }
                    Ok("Hello".into())
                },
            )
            .unwrap();
        assert_eq!(r.how, kind);
        if kind != "lost" {
            assert_eq!(
                f.replaced[0][0].1,
                data(match kind {
                    "translated" => "Hello ",
                    "moved" => "Hello",
                    _ => "안녕하세요",
                })
            );
        }
        if matches!(kind, "moved" | "translatefail" | "lost") {
            assert!(f.sent.is_empty())
        }
        assert_eq!(
            r.into_text(),
            if matches!(kind, "translated" | "moved") {
                "Hello"
            } else {
                "안녕하세요"
            }
        );
    }
}

#[test]
fn translation_spacing() {
    for (source, target, expected) in [("ko", "ja", "文"), ("de", "zh", "文"), ("ja", "ar", "文 ")]
    {
        let mut f = Fake::default();
        let job = Job {
            translate: soritype::language::Language::parse(target),
            translate_skip: false,
            audio: vec![0.; 16000],
            probs: Some(vec![1.; 31]),
            released: 0.,
            target: TARGET,
            typing: false,
            language: soritype::language::Language::parse(source).unwrap(),
            clean: false,
            space: true,
        };
        let record = job
            .finish_with(
                &mut f,
                &mut Cleaner::default(),
                0.,
                |_| panic!(),
                |_| Ok("Test".into()),
                |_| Ok("文".into()),
            )
            .unwrap();
        assert_eq!(record.how, "translated");
        assert_eq!(f.replaced[0][0].1, data(expected));
    }
}
