//! IDs follow successful check() calls in test_dictate_logic.py, in execution order.
mod support;
use soritype::{
    audio::{Choice, Device, Selection, names},
    clean::Cleaner,
    config::*,
    control::{Effect::*, State::*, *},
    job::Job,
};
use std::collections::BTreeSet;
macro_rules! id {
    ($id:literal,$ok:expr) => {{
        assert!($ok, "check {}: {}", $id, stringify!($ok));
        println!("ID {:02}", $id);
    }};
}
struct Rig {
    c: Control,
    h: Classifier,
    w: World,
    log: Vec<Effect>,
    rep: Repeat,
    queue: Vec<Key>,
    started: f64,
    last_text: String,
}
impl Rig {
    fn new() -> Self {
        Self {
            c: Control::new(Settings::right_ctrl(), 0.3, true),
            h: Classifier::default(),
            w: World {
                focus: (1, 1),
                ..World::default()
            },
            log: vec![],
            rep: Repeat::default(),
            queue: vec![],
            started: 0.,
            last_text: String::new(),
        }
    }
    fn state(&self) -> State {
        self.c.state
    }
    fn record(&mut self, v: Vec<Effect>) {
        for e in v {
            if e == Start {
                self.started = self.w.now
            }
            if let Submit(released, target) = e {
                let mut desk = support::Fake {
                    t: self.w.now,
                    focus: self.w.focus,
                    ..support::Fake::default()
                };
                let job = Job {
                    translate: None,
                    translate_skip: false,
                    audio: vec![0.1; 16000],
                    probs: Some(vec![1.; 31]),
                    target,
                    released,
                    typing: false,
                    language: Default::default(),
                    clean: true,
                    space: true,
                };
                let result = job
                    .finish(
                        &mut desk,
                        &mut Cleaner::default(),
                        0.45,
                        |_| panic!(),
                        |_| Ok("테스트 문장".into()),
                    )
                    .unwrap();
                assert_eq!(
                    result.how,
                    if target == self.w.focus {
                        "pasted"
                    } else {
                        "moved"
                    }
                );
                self.last_text = result.text;
            }
            self.log.push(e)
        }
    }
    fn count(&self) -> usize {
        self.log.iter().filter(|e| matches!(e, Submit(..))).count()
    }
    fn has(&self, e: Effect) -> bool {
        self.log.contains(&e)
    }
    fn taps(&self) -> Vec<u8> {
        self.log
            .iter()
            .filter_map(|e| if let Tap(k) = e { Some(*k) } else { None })
            .collect()
    }
    fn cmd(&mut self, cmd: Command) {
        let v = self.c.command(cmd, self.w.now);
        self.record(v)
    }
    fn tick(&mut self) {
        self.w.seconds = self.w.now - self.started;
        let v = self.c.tick(&self.w);
        self.record(v)
    }
    fn wait(&mut self, t: f64) {
        let end = self.w.now + t;
        while self.w.now + 0.01 < end {
            self.w.now += 0.01;
            self.tick()
        }
        self.w.now = end;
        self.tick()
    }
    fn enqueue(&mut self, k: u8, down: bool, scan: u32) -> bool {
        if down {
            self.w.pressed.insert(k);
        } else {
            self.w.pressed.remove(&k);
        }
        let (e, keep) = self.h.classify(
            Raw {
                k,
                down,
                scan,
                t: self.w.now,
            },
            &self.c.settings,
            || self.rep,
            || self.w.focus,
        );
        self.queue.push(e);
        keep
    }
    fn flush(&mut self) {
        for key in std::mem::take(&mut self.queue) {
            // queued is set below by replay() for delayed batches
            let effects = self.c.event(key, &self.w);
            self.record(effects);
            self.tick()
        }
    }
    fn replay(&mut self) {
        let q = std::mem::take(&mut self.queue);
        let n = q.len();
        for (i, key) in q.into_iter().enumerate() {
            self.w.queued = i + 1 < n;
            let effects = self.c.event(key, &self.w);
            self.record(effects);
            self.tick();
            if self.w.queued {
                assert_eq!(self.count(), 0)
            }
        }
    }
    fn key(&mut self, k: u8, down: bool, scan: u32) -> bool {
        let v = self.enqueue(k, down, scan);
        self.flush();
        v
    }
    fn dn(&mut self, k: u8) {
        self.key(k, true, 0);
    }
    fn up(&mut self, k: u8) {
        self.key(k, false, 0);
    }
    fn nd(&mut self, k: u8) -> bool {
        self.key(k, true, if k == 21 { 242 } else { 241 })
    }
    fn tap(&mut self, k: u8, t: f64) {
        self.dn(k);
        self.wait(t);
        self.up(k)
    }
    fn chord(&mut self, a: u8, b: u8, reps: usize) {
        self.dn(a);
        self.wait(0.05);
        self.dn(b);
        for _ in 0..reps {
            self.wait(0.03);
            self.dn(b)
        }
        self.wait(0.05);
        self.up(b);
        self.up(a)
    }
    fn hg() -> Self {
        let mut r = Self::new();
        r.cmd(Command::Keys(group(21)));
        r
    }
    fn hold(&mut self, k: u8, scan: u32, n: usize) -> Vec<bool> {
        let mut keeps = vec![self.key(k, true, scan)];
        self.wait(self.rep.delay);
        for _ in 0..n {
            keeps.push(self.key(k, true, scan));
            self.wait(self.rep.every)
        }
        keeps
    }
    fn target(&self) -> Vec<Focus> {
        self.log
            .iter()
            .filter_map(|e| if let Submit(_, f) = e { Some(*f) } else { None })
            .collect()
    }
}
#[test]
fn hold_toggle_capture() {
    let mut r = Rig::new();
    r.dn(163);
    for _ in 0..20 {
        r.wait(0.03);
        r.dn(163)
    }
    r.up(163);
    id!(1, r.count() == 1);
    r.tap(163, 0.1);
    id!(2, r.count() == 1);
    r.chord(163, 91, 16);
    r.wait(0.5);
    id!(3, r.state() == Toggled && r.has(Tap(232)));
    id!(
        4,
        r.log
            .iter()
            .rev()
            .take(5)
            .any(|e| e == &Listen(Some("오른쪽 Ctrl + Win".into())))
    );
    r.tap(65, 0.);
    r.tap(163, 0.5);
    id!(5, r.state() == Toggled && r.count() == 1);
    r.chord(92, 163, 0);
    id!(
        6,
        r.count() == 2 && r.last_text.starts_with("테스트") && r.target().last() == Some(&(1, 1))
    );
    r.wait(0.4);
    id!(7, r.state() == Idle);
    r.chord(163, 91, 0);
    r.wait(0.3);
    r.tap(27, 0.);
    id!(
        8,
        r.state() == Idle
            && r.count() == 2
            && r.log.iter().rev().take(3).any(|e| e == &Status("cancel"))
    );
    r.dn(163);
    r.dn(91);
    r.w.pressed.clear();
    r.wait(1.);
    r.chord(163, 91, 0);
    id!(9, r.count() == 3);
    r.cmd(Command::Capture(true));
    r.tap(163, 0.);
    id!(
        10,
        r.state() == Capture && r.has(Rejected("capturesame", "오른쪽 Ctrl".into()))
    );
    r.tap(65, 0.);
    id!(
        11,
        r.state() == Capture && r.has(Rejected("capturebad", "키 0x41".into()))
    );
    r.tap(19, 0.);
    id!(
        12,
        r.state() == Idle && r.c.settings.toggle == vec![vec![19]] && r.has(Save(Field::Toggle))
    );
    r.tap(19, 0.);
    r.wait(0.5);
    r.tap(19, 0.);
    id!(13, r.count() == 4);
    r.cmd(Command::Capture(true));
    r.chord(161, 120, 0);
    id!(
        14,
        r.state() == Idle && chord_name(&r.c.settings.toggle) == "오른쪽 Shift + F9"
    );
    r.cmd(Command::Capture(true));
    r.chord(163, 91, 0);
    id!(15, r.c.settings.toggle == Settings::right_ctrl().toggle);
    r.cmd(Command::Chord(vec![vec![19]]));
    r.cmd(Command::Capture(false));
    r.log.clear();
    r.tap(19, 0.);
    id!(
        16,
        r.state() == Capture && r.has(Rejected("capturesame", "Pause".into()))
    );
    r.tap(27, 0.);
    r.cmd(Command::Chord(vec![]));
    r.chord(163, 91, 0);
    id!(17, r.state() != Toggled && r.count() == 0);
    r.tap(163, 0.6);
    id!(18, r.count() == 1);
}
fn recorded(every: f64) -> bool {
    let mut r = Rig::hg();
    r.rep.every = every;
    let stamps = [
        8382, 8748, 9161, 9499, 10021, 10200, 10372, 10552, 10940, 11192, 11550, 11779, 11967,
        12151, 12490, 12694, 12871, 13059, 13384, 13582, 13759, 13936, 14281, 14492, 14643, 14839,
        15202, 15384, 15568, 15759, 16069, 16261, 16430, 16611, 24353, 24525, 24675, 29694,
    ];
    let mut last = stamps[0];
    let mut kept = 0;
    for t in stamps {
        r.wait((t - last).min(1500) as f64 / 1000.);
        last = t;
        kept += r.nd(21) as usize
    }
    r.wait(1.1);
    kept == 0 && r.count() == 0 && !r.has(Listen(None)) && r.taps().is_empty() && r.state() == Idle
}
#[test]
fn korean() {
    let mut r = Rig::hg();
    let keeps = r.hold(21, 242, 30);
    r.wait(0.3);
    id!(19, r.count() == 1);
    id!(
        20,
        keeps[..2] == [false, false] && keeps[2..].iter().all(|x| *x)
    );
    id!(21, r.taps().is_empty());
    id!(22, r.state() == Idle);
    r.log.clear();
    r.nd(21);
    r.wait(1.1);
    id!(
        23,
        r.count() == 0 && r.state() == Idle && !r.has(Listen(None)) && r.taps().is_empty()
    );
    for _ in 0..2 {
        r.hold(21, 242, 22);
        r.wait(0.3);
    }
    id!(24, r.count() == 2);
    id!(25, recorded(1. / 30.));
    let mut r = Rig::hg();
    r.nd(21);
    r.wait(0.35);
    r.hold(21, 242, 21);
    r.wait(1.);
    id!(26, r.count() == 1);
    r.log.clear();
    r.nd(21);
    r.wait(0.1);
    r.nd(21);
    r.wait(1.);
    id!(27, r.count() == 0 && r.state() == Idle);
    let mut r = Rig::new();
    r.w.pressed.insert(25);
    r.dn(163);
    r.wait(0.6);
    r.w.pressed.remove(&163);
    r.wait(0.4);
    id!(28, r.state() == Idle && r.count() == 0);
    r.nd(25);
    r.wait(1.1);
    r.tap(91, 0.);
    id!(29, r.state() == Idle);
    r.nd(25);
    r.wait(0.05);
    r.tap(91, 0.);
    r.wait(0.4);
    id!(30, r.state() == Toggled);
    r.nd(25);
    r.wait(0.05);
    r.tap(92, 0.);
    r.wait(0.3);
    id!(31, r.count() == 1);
    let mut r = Rig::hg();
    r.cmd(Command::Keyboard(Keyboard::NoUp));
    let keeps = r.hold(21, 0, 21);
    r.wait(0.3);
    id!(
        32,
        r.count() == 1 && keeps[..2] == [false, false] && keeps[2..].iter().all(|x| *x)
    );
    let mut r = Rig::hg();
    let keeps = r.hold(21, 0, 21);
    r.up(21);
    id!(33, r.count() == 1);
    id!(
        34,
        !keeps[0] && keeps[1..].iter().all(|x| *x) && r.taps() == [21]
    );
    r.log.clear();
    for _ in 0..3 {
        assert!(!r.key(21, true, 0));
        r.wait(0.08);
        r.up(21);
        r.wait(0.3)
    }
    id!(
        35,
        r.state() == Idle && r.count() == 0 && r.taps().is_empty() && !r.has(Listen(None))
    );
    r.tap(21, 0.25);
    r.wait(0.1);
    r.hold(21, 0, 21);
    r.up(21);
    id!(36, r.count() == 1);
    let mut r = Rig::hg();
    r.rep.every = 0.1;
    let keeps = r.hold(21, 242, 15);
    r.wait(0.3);
    id!(
        37,
        r.count() == 1 && keeps[..2] == [false, false] && keeps[2..].iter().all(|x| *x)
    );
    id!(38, recorded(0.25));
    let mut r = Rig::hg();
    r.rep.every = 0.05;
    let a = r.nd(21);
    r.wait(0.12);
    let b = r.nd(21);
    r.wait(1.);
    id!(39, !a && !b && r.state() == Idle && r.count() == 0);
    let mut r = Rig::new();
    r.nd(25);
    r.wait(0.05);
    r.dn(91);
    r.wait(0.45);
    for _ in 0..30 {
        r.nd(25);
        r.wait(1. / 30.)
    }
    r.up(91);
    r.wait(1.);
    id!(40, r.state() == Toggled && r.count() == 0);
    r.nd(25);
    r.wait(0.05);
    r.tap(92, 0.);
    id!(41, r.count() == 1);
}
#[test]
fn delayed() {
    let mut r = Rig::hg();
    r.hold(21, 242, 20);
    for _ in 0..10 {
        r.enqueue(21, true, 242);
        r.w.now += 0.031
    }
    r.replay();
    assert_eq!(r.count(), 0);
    for _ in 0..15 {
        r.nd(21);
        r.wait(0.031)
    }
    let end = r.w.now;
    r.wait(0.3);
    id!(
        42,
        r.count() == 1
            && r.log
                .iter()
                .any(|e| matches!(e,Submit(t,_) if *t>=end-0.05))
    );
    let mut r = Rig::hg();
    r.hold(21, 242, 21);
    r.w.focus = (2, 2);
    r.wait(0.3);
    id!(43, r.target() == [(1, 1)]);
    for more in [false, true] {
        let mut r = Rig::hg();
        r.hold(21, 242, 25);
        for _ in 0..5 {
            r.enqueue(21, true, 242);
            r.w.now += 0.031
        }
        r.w.focus = (2, 2);
        r.w.now += 0.2;
        if more {
            r.enqueue(21, true, 242);
            r.w.now += 0.45;
        }
        r.replay();
        r.wait(1.);
        if more {
            id!(45, r.target() == [(1, 1)]);
        } else {
            id!(44, r.target() == [(1, 1)]);
        }
    }
    let mut r = Rig::new();
    r.key(25, true, 29);
    r.key(25, false, 29);
    r.wait(0.4);
    r.hold(25, 241, 21);
    r.wait(0.3);
    id!(46, r.count() == 1);
    let mut r = Rig::new();
    r.cmd(Command::Keys(vec![161]));
    r.cmd(Command::Chord(vec![vec![25]]));
    r.nd(25);
    r.wait(0.3);
    id!(47, r.state() == Toggled);
    r.wait(0.2);
    r.nd(25);
    r.wait(0.3);
    id!(48, r.count() == 1);
    let mut r = Rig::new();
    r.dn(91);
    r.wait(0.05);
    r.nd(25);
    r.wait(0.3);
    id!(49, r.state() == Toggled);
    r.wait(0.2);
    r.nd(25);
    r.wait(0.02);
    r.up(91);
    r.wait(0.3);
    id!(50, r.count() == 1);
    let mut r = Rig::hg();
    r.nd(21);
    r.w.now = 0.35;
    r.enqueue(21, true, 242);
    r.w.now = 0.85;
    for _ in 0..5 {
        r.enqueue(21, true, 242);
        r.w.now += 0.031
    }
    r.replay();
    r.wait(0.3);
    id!(51, r.count() == 1 && (r.c.start - 0.35).abs() < 0.001);
    let mut r = Rig::new();
    r.cmd(Command::Capture(true));
    r.nd(21);
    r.wait(1.1);
    id!(
        52,
        chord_name(&r.c.settings.toggle) == "오른쪽 Alt" && matches!(r.state(), Idle | Combo)
    );
}
#[test]
fn settings() {
    let path = std::env::temp_dir().join(format!("replay-{}.json", std::process::id()));
    let d = Settings::right_ctrl();
    d.save(&path).unwrap();
    id!(53, Settings::load(&path) == d);
    std::fs::remove_file(path).unwrap();
    let p = Settings::parse;
    id!(54, p(r#"{"toggle":[]}"#).toggle.is_empty());
    id!(55, p(r#"{"keyboard":"noup"}"#).keyboard == Keyboard::NoUp);
    id!(56, p(r#"{"keyboard":"x"}"#) == d);
    id!(
        57,
        p(r#"{"keys":[163],"keyboard":[],"clean":null,"space":false,"toggle":"x"}"#)
            == Settings {
                keys: vec![163],
                space: false,
                ..d.clone()
            }
    );
    id!(
        58,
        p(r#"{"keys":[Infinity],"space":false,"toggle":{}}"#)
            == Settings {
                space: false,
                ..d.clone()
            }
    );
    let list: Vec<_> = ["USB Mic", "USB Mic", "USB Mic (2)", "A"]
        .into_iter()
        .enumerate()
        .map(|(i, s)| Device {
            index: i as i32,
            name: s.into(),
            inputs: 1,
            host: 0,
            rate: 16000.,
        })
        .collect();
    id!(
        59,
        names(&list, 0).into_iter().map(|x| x.1).collect::<Vec<_>>()
            == ["USB Mic", "USB Mic (3)", "USB Mic (2)", "A"]
    );
    id!(60, p("[]") == d);
    id!(61, p("\"\"") == d);
    id!(62, p("3") == d);
    id!(
        63,
        p(r#"{"mic":"마이크(Realtek(R) Audio)"}"#).mic.as_deref()
            == Some("마이크(Realtek(R) Audio)")
    );
    id!(64, p(r#"{"mic":3}"#) == d);
    id!(65, p(r#"{"mic":null}"#) == d);
    id!(
        66,
        p(r#"{"update_check":false,"update_checked":1797498047.5,"update_notified":"1.5.1"}"#)
            == Settings {
                update_check: false,
                update_checked: 1797498047.5,
                update_notified: "1.5.1".into(),
                ..d.clone()
            }
    );
    id!(
        67,
        [
            r#"{"update_check":1}"#,
            r#"{"update_checked":5e10}"#,
            r#"{"update_checked":-1}"#,
            r#"{"update_checked":true}"#,
            r#"{"update_checked":"1"}"#,
            r#"{"update_notified":1}"#,
            r#"{"update_notified":"xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"}"#
        ]
        .iter()
        .all(|s| p(s) == d)
    );
    id!(68, p(r#"{"update_checked":NaN}"#) == d);
}
#[test]
fn switches() {
    let mut r = Rig::new();
    let path = std::env::temp_dir().join(format!("switches-{}.json", std::process::id()));
    let saved = |s: &Selection| {
        Settings {
            mic: s.shown.name.clone(),
            ..Settings::default()
        }
        .save_edit(&path, Field::Mic)
        .unwrap();
        Settings::load(&path).mic
    };
    let mut s = Selection::default();
    let choice = |i| Choice {
        index: Some(i),
        name: Some(format!("마이크 {i}")),
    };
    let mut picks = vec![];
    s.request(choice(7), r.c.listening(), |x| {
        picks.push(x);
        Ok(())
    })
    .unwrap();
    id!(
        69,
        r.state() == Idle
            && saved(&s) == choice(7).name
            && s.current == choice(7)
            && s.shown == choice(7)
            && picks == [Some(7)]
    );
    s.start(|_| Ok(()), Ok, |_| {}).unwrap();
    r.dn(163);
    r.wait(0.4);
    s.request(choice(8), r.c.listening(), |_| panic!()).unwrap();
    id!(
        70,
        r.state() == Recording
            && saved(&s) == choice(8).name
            && s.shown == choice(8)
            && s.current == choice(7)
    );
    std::fs::remove_file(path).unwrap();
    r.up(163);
    let opened = s
        .start(
            |x| {
                picks.push(x);
                Ok(())
            },
            Ok,
            |_| {},
        )
        .unwrap();
    id!(
        71,
        opened == Some(8) && s.current == choice(8) && picks == [Some(7), Some(8)]
    );
    let bad = s.request(choice(9), false, |_| anyhow::bail!("gone"));
    id!(
        72,
        bad.unwrap_err().to_string() == "gone" && s.shown == choice(8)
    );
    id!(73, s.start(|_| Ok(()), Ok, |_| {}).unwrap() == Some(8));
    let mut attempt = |indices: &[i32]| {
        for &i in indices {
            s.request(choice(i), false, |_| Ok(())).unwrap()
        }
        let o = s
            .start(
                |_| Ok(()),
                |x| {
                    anyhow::ensure!(x == Some(8));
                    Ok(x)
                },
                |_| {},
            )
            .unwrap();
        o == Some(8) && s.current == choice(8) && s.shown == choice(8)
    };
    id!(74, attempt(&[9]));
    id!(75, attempt(&[9, 10]));
}
#[test]
fn extra_limits_and_shortcuts() {
    let mut r = Rig::new();
    r.dn(163);
    r.wait(120.2);
    assert_eq!(r.state(), Maxed);
    r.dn(163);
    r.up(163);
    assert_eq!(r.count(), 1);
    r.wait(60.1);
    assert!(r.has(Trim));
    r.chord(163, 91, 0);
    r.wait(120.3);
    assert_eq!(r.count(), 2);
    assert_eq!(r.state(), Idle);
    let mut r = Rig::new();
    r.w.pressed = BTreeSet::from([160]);
    r.chord(163, 91, 0);
    assert_eq!(r.count(), 0);
    assert_ne!(r.state(), Toggled);
    r.w.pressed.clear();
    r.dn(163);
    r.wait(0.5);
    r.tap(67, 0.1);
    r.up(163);
    assert_eq!(r.count(), 0);
    r.cmd(Command::Capture(false));
    r.wait(10.1);
    assert!(r.has(Status("capturecancel")));
    r.cmd(Command::Capture(false));
    r.tap(145, 0.);
    r.tap(145, 0.6);
    assert_eq!(r.count(), 1);
    r.tap(163, 0.6);
    assert_eq!(r.count(), 1);
    r.cmd(Command::Keys(group(165)));
    r.tap(165, 0.6);
    assert!(r.has(Tap(232)));
}

#[test]
fn deadlines_and_only_ime_suppression() {
    for k in [163, 25] {
        for (elapsed, expected) in [(0.299, 0), (0.300, 1), (0.301, 1)] {
            let mut r = Rig::new();
            r.dn(k);
            assert_eq!(r.c.deadline(0.), Some(0.1));
            r.w.now = elapsed;
            r.up(k);
            assert_eq!(r.count(), expected);
        }
    }
    let mut r = Rig::hg();
    r.cmd(Command::Keyboard(Keyboard::Normal));
    assert!(!r.nd(21));
    r.wait(0.5);
    assert!(r.nd(21));
    r.up(21);
    assert_eq!(r.taps(), [21]);
    assert_eq!(r.count(), 1);
    r.cmd(Command::Keyboard(Keyboard::Auto));
    r.key(21, false, 242);
    assert!(!r.nd(21));
    r.wait(0.5);
    assert!(r.nd(21));
    r.key(21, false, 242);
    assert_eq!(r.count(), 2);
    for k in [163, 165, 25, 91, 92] {
        let mut r = Rig::new();
        r.cmd(Command::Keys(vec![165]));
        r.key(k, true, 0);
        assert!(!r.key(k, true, 0));
        r.up(k)
    }
    let mut r = Rig::new();
    r.dn(163);
    r.wait(0.4);
    r.cmd(Command::Capture(false));
    assert!(r.has(Status("cancel")));
    r.up(163);
    assert_eq!(r.state(), Capture);
    r.tap(27, 0.);
    assert_eq!(r.state(), Idle);
}

#[test]
fn repeated_chord_and_capture_masks() {
    let mut r = Rig::new();
    r.cmd(Command::Keyboard(Keyboard::NoUp));
    r.cmd(Command::Capture(true));
    r.nd(25);
    r.tap(65, 0.);
    r.wait(1.5);
    assert!(r.has(Rejected("capturebad", "키 0x41".into())));
    assert!(
        r.has(Rejected("capturesame", "오른쪽 Ctrl".into())),
        "{:?}",
        r.log
    );
    let mut r = Rig::new();
    r.cmd(Command::Chord(vec![group(165)]));
    r.dn(165);
    r.dn(165);
    r.up(165);
    assert_eq!(r.state(), Toggled);
    assert_eq!(r.taps(), [232]);
    r.tap(165, 0.1);
    assert_eq!(r.taps(), [232, 232]);
    assert_eq!(r.count(), 1);
    let mut r = Rig::new();
    r.cmd(Command::Chord(vec![group(21)]));
    r.tap(21, 0.1);
    assert_eq!(r.taps(), [21]);
    r.tap(21, 0.1);
    assert_eq!(r.taps(), [21, 21]);
    let mut r = Rig::new();
    r.cmd(Command::Capture(true));
    r.chord(91, 92, 0);
    assert_eq!(r.c.settings.toggle, [group(91)]);
    assert_eq!(r.taps(), [232, 232]);
    r.cmd(Command::Capture(false));
    r.tap(165, 0.1);
    assert_eq!(r.taps(), [232, 232]);
    assert_eq!(r.c.settings.keys, [165]);
}
#[test]
fn no_premature_release_from_queue() {
    let mut r = Rig::new();
    r.dn(163);
    r.wait(0.4);
    r.enqueue(163, false, 0);
    r.w.now += 0.3;
    r.w.queued = true;
    r.tick();
    assert_eq!(r.state(), Recording);
    r.replay();
    assert_eq!(r.count(), 1);
    let mut r = Rig::new();
    r.dn(163);
    r.wait(0.4);
    r.dn(91);
    assert_eq!(r.state(), Toggled);
    assert_eq!(r.log.iter().filter(|e| **e == Start).count(), 1);
    r.cmd(Command::Keys(vec![161]));
    assert_eq!(r.state(), Idle);
    assert_eq!(r.count(), 0);
}

#[test]
fn mixed_physical_keys_submit_then_restart() {
    for (k, scan, second, delay, elapsed) in
        [(25, 0x1d, 0xf1, 0.5, 1.), (21, 0x38, 0xf2, 0.75, 0.33)]
    {
        let mut r = if k == 21 { Rig::hg() } else { Rig::new() };
        r.rep.delay = delay;
        r.key(k, true, scan);
        r.wait(elapsed);
        assert_eq!(r.state(), Recording);
        r.w.focus = (3, 4);
        r.key(k, true, second);
        assert_eq!(r.target(), [(3, 4)]);
        assert!(r.has(Submit(elapsed, (3, 4))));
        assert_eq!(r.state(), Pending);
        assert_eq!(r.log.last(), Some(&Start));
    }
}

#[test]
fn exact_deadlines() {
    let due = |r: &Rig, expected: f64| {
        let d = r.c.deadline(r.w.now).unwrap();
        assert!((d - expected).abs() < 1e-8, "{d} != {expected}");
    };
    let mut r = Rig::new();
    r.dn(163);
    due(&r, 0.1);
    r.w.now = 0.27;
    due(&r, 0.3);
    r.w.now = 0.3;
    r.tick();
    due(&r, 0.4);
    r.up(163);
    due(&r, 60.3);
    r.cmd(Command::Capture(false));
    due(&r, 10.3);
    let mut r = Rig::new();
    r.dn(163);
    r.dn(65);
    due(&r, 0.25);
    let mut r = Rig::new();
    r.nd(25);
    r.w.now = 0.7;
    r.tick();
    due(&r, 0.755);
    let mut r = Rig::new();
    r.nd(25);
    r.w.now = 0.5;
    r.nd(25);
    r.w.now = 0.58;
    due(&r, 0.605);
    r.nd(25);
    assert_eq!(r.state(), Recording);
    r.w.now = 0.59;
    r.nd(25);
    r.w.now = 0.68;
    r.tick();
    due(&r, 0.695);
    let mut r = Rig::new();
    r.nd(21);
    r.w.now = 0.5;
    r.nd(21);
    due(&r, 0.605);
}
#[test]
fn keyboard_modes_on_same_hook() {
    let mut r = Rig::new();
    r.cmd(Command::Keys(vec![165, 21, 21]));
    r.cmd(Command::Chord(vec![vec![163, 25, 163], vec![92, 91]]));
    assert_eq!(r.c.settings.keys, group(21));
    assert_eq!(r.c.settings.toggle, Settings::right_ctrl().toggle);
    for (i, mode) in [Keyboard::NoUp, Keyboard::Auto, Keyboard::Normal]
        .into_iter()
        .enumerate()
    {
        r.cmd(Command::Keyboard(mode));
        r.hold(21, if i == 0 { 0 } else { 242 }, 21);
        assert_eq!(r.state(), Recording);
        if i == 2 {
            r.key(21, false, 242);
        }
        r.wait(1.);
        assert_eq!(r.state(), Idle);
        assert_eq!(r.count(), i + 1);
    }
}

#[test]
fn deferred_first_uses_current_physical_key() {
    let mut r = Rig::hg();
    // Shift makes the first press a combo. Start a normal hold with the same VK
    // while the first repeat from the no-up key is still pending.
    r.dn(160);
    r.nd(21);
    r.up(160);
    r.wait(0.5);
    r.nd(21);
    assert_eq!(r.c.deadline(0.5), Some(0.605));
    r.wait(0.02);
    r.key(21, false, 0x38);
    r.key(21, true, 0x38);
    assert_eq!(r.state(), Pending);
    r.wait(0.1);
    assert_eq!(r.log.iter().filter(|e| **e == Start).count(), 1);
    assert!(!r.has(Stop));
}

/// The default since 1.13.0: Left Ctrl to hold, Left Ctrl + Win to toggle.
fn left() -> Rig {
    let mut r = Rig::new();
    r.c.settings = Settings::default();
    r
}
fn starts(r: &Rig) -> usize {
    r.log.iter().filter(|e| **e == Start).count()
}
#[test]
fn left_ctrl_dictates() {
    let mut r = left();
    r.dn(162);
    r.wait(0.14);
    assert_eq!((r.state(), starts(&r)), (Pending, 0));
    r.wait(0.02);
    assert_eq!((r.state(), starts(&r)), (Pending, 1));
    for _ in 0..20 {
        r.wait(0.03);
        r.dn(162)
    }
    assert_eq!(r.state(), Recording);
    r.up(162);
    assert_eq!((r.state(), starts(&r), r.count()), (Idle, 1, 1));
    // Another key cancels, and Right Ctrl is an ordinary key now.
    for k in [160, 163, 67] {
        r.dn(162);
        r.wait(0.5);
        r.dn(k);
        assert_eq!(r.state(), Combo);
        r.up(k);
        r.up(162);
        r.wait(0.3);
        assert_eq!((r.state(), r.count()), (Idle, 1));
    }
    r.tap(163, 0.6);
    assert_eq!((starts(&r), r.count()), (4, 1));
}
#[test]
fn left_ctrl_shortcuts_leave_the_microphone_alone() {
    let mut r = left();
    for gap in [0., 0.05, 0.14] {
        r.dn(162);
        r.wait(gap);
        r.tap(67, 0.05);
        // Held for the next shortcut, with auto-repeat.
        r.wait(0.5);
        r.dn(162);
        r.tap(86, 0.05);
        r.up(162);
        r.wait(0.3);
        assert_eq!(r.state(), Idle);
    }
    r.tap(162, 0.1);
    assert_eq!((starts(&r), r.count()), (0, 0));
    assert!(!r.has(Status("cancel")));
}
#[test]
fn left_ctrl_gives_way_to_the_mouse() {
    let mut r = left();
    for (before, opened) in [(0.05, 0), (0.2, 1), (0.6, 2)] {
        r.dn(162);
        r.wait(before);
        r.dn(MOUSE);
        assert_eq!(r.state(), Combo);
        r.wait(0.6);
        r.dn(162);
        assert_eq!((r.state(), starts(&r)), (Combo, opened));
        r.up(162);
        r.wait(0.3);
        assert_eq!((r.state(), r.count()), (Idle, 0));
    }
    // The other hold keys keep working while the mouse is used.
    let mut other = Rig::new();
    other.dn(163);
    other.wait(0.5);
    other.dn(MOUSE);
    other.up(163);
    assert_eq!(other.count(), 1);
    // A click never ends a toggled recording or a shortcut capture.
    r.chord(162, 91, 0);
    r.dn(MOUSE);
    assert_eq!(r.state(), Toggled);
    r.tap(27, 0.);
    r.cmd(Command::Capture(false));
    r.log.clear();
    r.dn(MOUSE);
    assert!(r.state() == Capture && r.log.is_empty());
}
#[test]
fn left_ctrl_win_toggles_but_not_with_an_arrow() {
    let mut r = left();
    for (first, second) in [(162, 91), (91, 162)] {
        let (opened, done) = (starts(&r), r.count());
        r.chord(first, second, 3);
        assert_eq!((r.state(), starts(&r)), (Toggled, opened + 1));
        r.wait(1.);
        r.tap(65, 0.);
        assert_eq!(r.state(), Toggled);
        r.chord(first, second, 0);
        r.wait(0.4);
        assert_eq!((r.state(), r.count()), (Idle, done + 1));
    }
    // Ctrl+Win+Right switches the virtual desktop.
    for (a, b) in [(162, 91), (91, 162)] {
        let done = r.count();
        r.log.retain(|e| matches!(e, Submit(..)));
        r.dn(a);
        r.wait(0.05);
        r.dn(b);
        r.wait(0.05);
        r.tap(39, 0.05);
        assert_eq!(r.state(), Combo);
        r.tap(39, 0.05);
        r.up(b);
        r.up(a);
        r.wait(0.3);
        assert_eq!((r.state(), r.count()), (Idle, done));
        assert!(r.has(Stop));
    }
    // Typing right after a single-key toggle is not such a shortcut.
    r.cmd(Command::Chord(vec![vec![19]]));
    r.dn(19);
    r.tap(65, 0.);
    assert_eq!(r.state(), Toggled);
}
#[test]
fn left_ctrl_late_queue_and_lost_release() {
    // The control thread was busy: the key-up is already waiting.
    let mut r = left();
    r.enqueue(162, true, 0);
    r.w.now = 0.5;
    r.enqueue(162, false, 0);
    r.replay();
    assert_eq!((r.state(), starts(&r), r.count()), (Idle, 0, 0));
    // More events keep the queue busy past the hold time.
    r.dn(162);
    r.w.queued = true;
    r.wait(0.5);
    assert_eq!((r.state(), starts(&r)), (Pending, 0));
    r.w.queued = false;
    r.tick();
    assert_eq!((r.state(), starts(&r)), (Recording, 1));
    r.up(162);
    assert_eq!(r.count(), 1);
    // The release never arrives (screen lock).
    r.dn(162);
    r.w.pressed.clear();
    r.wait(0.2);
    assert_eq!((r.state(), starts(&r)), (Pending, 1));
    assert!(r.c.deadline(r.w.now).unwrap() > r.w.now);
    r.wait(0.2);
    assert_eq!((r.state(), r.count()), (Idle, 1));
}
#[test]
fn left_ctrl_deadlines_and_zero_hold() {
    let mut r = left();
    r.dn(162);
    assert_eq!(r.c.deadline(0.), Some(0.1));
    r.w.now = 0.1;
    assert_eq!(r.c.deadline(0.1), Some(0.15));
    r.w.now = 0.15;
    r.tick();
    assert_eq!((r.c.deadline(0.15), starts(&r)), (Some(0.25), 1));
    let mut r = left();
    r.c.hold = 0.;
    r.dn(162);
    assert_eq!((r.state(), starts(&r)), (Recording, 1));
}

#[test]
fn translation_hold() {
    let new = || {
        let mut r = Rig::new();
        r.cmd(Command::TranslateKeys(vec![162]));
        r.log.clear();
        r
    };
    let translated = |r: &Rig| r.log.iter().filter(|e| matches!(e, Translate(..))).count();
    let mut r = new();
    r.tap(162, 0.1);
    assert_eq!(starts(&r), 0);
    r.dn(162);
    r.wait(0.16);
    // The microphone is open, but a short press must not load the model.
    assert!(starts(&r) == 1 && !r.has(Preload));
    r.wait(0.2);
    assert!(r.has(Preload) && r.has(ListenTranslate));
    r.up(162);
    assert_eq!((translated(&r), r.count()), (1, 0));
    for (key, other) in [(162, 65), (162, MOUSE), (162, 163), (163, 162)] {
        let mut r = new();
        r.dn(key);
        r.wait(0.5);
        r.dn(other);
        r.up(key);
        r.up(other);
        assert_eq!((translated(&r), r.count()), (0, 0));
    }
    let mut r = new();
    r.dn(162);
    r.wait(0.4);
    r.tap(163, 0.05);
    r.dn(162);
    r.wait(0.5);
    r.up(162);
    assert_eq!((translated(&r), r.count()), (0, 0));
    let mut r = new();
    r.dn(162);
    r.wait(0.4);
    r.w.now += 121.;
    r.tick();
    r.up(162);
    assert_eq!(translated(&r), 1);
    let mut r = new();
    r.cmd(Command::TranslateKeys(group(21)));
    r.hold(21, 242, 30);
    r.wait(0.3);
    assert_eq!(translated(&r), 1);
    let mut r = new();
    r.cmd(Command::Chord(vec![group(162), group(91)]));
    r.dn(162);
    r.wait(0.5);
    r.dn(91);
    assert_eq!(r.state(), Toggled);
    r.up(91);
    r.up(162);
    r.chord(162, 91, 0);
    assert_eq!((translated(&r), r.count()), (0, 1));
    let mut r = new();
    r.cmd(Command::TranslateKeys(vec![]));
    r.log.clear();
    let mut old = Rig::new();
    for x in [&mut old, &mut r] {
        x.tap(162, 0.5);
        x.tap(163, 0.5)
    }
    assert_eq!(r.log, old.log);
}
#[test]
fn translation_capture_conflicts() {
    let mut r = Rig::new();
    r.cmd(Command::CaptureTranslate);
    r.tap(163, 0.1);
    assert_eq!(r.state(), Capture);
    r.tap(145, 0.1);
    assert_eq!(r.c.settings.translate, [145]);
    for cmd in [
        Command::Keys(vec![145]),
        Command::Chord(vec![vec![145]]),
        Command::TranslateKeys(vec![163]),
    ] {
        assert!(matches!(
            r.c.command(cmd, 1.).as_slice(),
            [Rejected("capturesame", _)]
        ))
    }
    r.cmd(Command::CaptureLanguage);
    r.tap(145, 0.1);
    assert!(r.c.settings.switch_language.is_empty());
}

#[test]
fn translation_requires_destination() {
    let mut r = Rig::new();
    r.cmd(Command::TranslateKeys(vec![162]));
    r.cmd(Command::TranslateTo(r.c.settings.language));
    r.tap(162, 0.55);
    assert!(!r.has(Preload) && r.log.iter().any(|e| matches!(e, Translate(..))));
    r.cmd(Command::TranslateTo(
        soritype::language::Language::parse("ar").unwrap(),
    ));
    r.tap(162, 0.55);
    assert!(r.has(Preload));
}
#[test]
fn translation_chords_use_both_groups() {
    // Left Ctrl dictates, right Alt translates, both together are a chord.
    let new = || {
        let mut r = left();
        r.cmd(Command::TranslateKeys(vec![21, 165]));
        r.c.settings.toggle = vec![vec![145]];
        r.log.clear();
        r
    };
    for (a, b) in [(162, 165), (165, 162)] {
        let mut r = new();
        r.c.settings.toggle = vec![vec![162], vec![21, 165]];
        r.dn(a);
        r.dn(b);
        assert_eq!(r.state(), Toggled);
        r.up(b);
        r.up(a);
        assert_eq!(r.state(), Toggled);
        let mut r = new();
        r.c.settings.switch_language = vec![vec![162], vec![21, 165]];
        r.dn(a);
        r.dn(b);
        assert!(r.has(Status("switchrequest")));
        // Any other pair still cancels.
        let mut r = new();
        r.dn(a);
        r.wait(0.4);
        r.dn(b);
        assert_eq!(r.state(), Combo);
    }
}
#[test]
fn held_keys_do_not_restart_a_recording() {
    // Setting a key and holding it for a second.
    for cmd in [Command::CaptureTranslate, Command::Capture(false)] {
        let mut r = left();
        r.cmd(Command::TranslateKeys(vec![19]));
        r.tap(19, 0.5);
        if matches!(cmd, Command::CaptureTranslate) {
            r.tap(162, 0.5);
        }
        r.cmd(cmd);
        r.log.clear();
        for _ in 0..10 {
            r.dn(145);
            r.wait(0.1);
        }
        r.up(145);
        assert_eq!((r.state(), starts(&r)), (Idle, 0));
        r.dn(145);
        r.wait(0.4);
        assert_eq!(r.state(), Recording);
    }
    // A late release of the other key does not end a recording.
    let mut r = left();
    r.cmd(Command::TranslateKeys(vec![163]));
    r.dn(162);
    r.wait(0.5);
    r.up(163);
    assert_eq!(r.state(), Recording);
    r.up(162);
    assert_eq!(r.count(), 1);
    // A Hangul tap without a release, then the other key.
    for wait in [0.2, 0.6] {
        let mut r = left();
        r.cmd(Command::TranslateKeys(vec![21, 165]));
        r.nd(21);
        r.wait(wait);
        r.log.clear();
        r.tap(162, 0.6);
        assert_eq!((r.state(), r.count()), (Idle, 1));
        assert!(!r.has(Preload));
    }
    // Two overlapping keys: only the first is released.
    let mut r = left();
    r.cmd(Command::TranslateKeys(vec![163]));
    for (a, b) in [(162, 163), (163, 162)] {
        r.dn(a);
        r.wait(0.5);
        r.dn(b);
        r.up(a);
        r.log.clear();
        for _ in 0..10 {
            r.dn(b);
            r.wait(0.1);
        }
        r.up(b);
        assert_eq!((r.state(), starts(&r)), (Idle, 0));
    }
}
