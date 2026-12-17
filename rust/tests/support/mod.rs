use soritype::{control::Focus, output::*};
pub const TARGET: Focus = (1, 2);
pub struct Fake {
    pub t: f64,
    pub mods: f64,
    pub focus: Focus,
    pub blocked: bool,
    pub locked: bool,
    pub ours: bool,
    pub open: bool,
    pub items: Items,
    pub replaced: Vec<Items>,
    pub sent: Vec<Vec<Stroke>>,
    pub change: Option<fn(&mut Fake)>,
    pub after_send: bool,
    pub move_on_replace: bool,
    pub fail_once: bool,
    pub oversize: bool,
}
pub fn data(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}
impl Default for Fake {
    fn default() -> Self {
        Self {
            t: 0.,
            mods: 0.,
            focus: TARGET,
            blocked: false,
            locked: false,
            ours: false,
            open: false,
            items: vec![(13, data("sentinel")), (50000, vec![1, 2, 3])],
            replaced: vec![],
            sent: vec![],
            change: None,
            after_send: false,
            move_on_replace: false,
            fail_once: false,
            oversize: false,
        }
    }
}
impl Desktop for Fake {
    fn now(&self) -> f64 {
        self.t
    }
    fn sleep(&mut self, t: f64) {
        self.t += t;
        if let Some(change) = self.change.take() {
            change(self)
        }
    }
    fn focus(&self) -> Focus {
        self.focus
    }
    fn modified(&self) -> bool {
        self.t < self.mods
    }
    fn send(&mut self, e: &[Stroke]) -> bool {
        assert!(!self.open);
        self.sent.push(e.to_vec());
        if self.after_send {
            self.focus = (1, 3)
        }
        !self.blocked
    }
    fn open(&mut self) -> bool {
        assert!(!self.open);
        self.open = !self.locked;
        self.open
    }
    fn close(&mut self) {
        assert!(self.open);
        self.open = false
    }
    fn formats(&self) -> Option<Vec<(u32, String)>> {
        Some(
            self.items
                .iter()
                .map(|(id, _)| {
                    (
                        *id,
                        if *id == 50000 {
                            "HTML Format".into()
                        } else {
                            String::new()
                        },
                    )
                })
                .collect(),
        )
    }
    fn register(&self, name: &str) -> u32 {
        60000 + EXCLUDE.iter().position(|n| *n == name).unwrap() as u32
    }
    fn bytes(&self, id: u32, left: usize) -> Option<Vec<u8>> {
        assert!(self.open);
        let x = &self.items.iter().find(|x| x.0 == id)?.1;
        (!self.oversize && x.len() <= left).then(|| x.clone())
    }
    fn ours(&self) -> bool {
        self.ours
    }
    fn replace(&mut self, items: &Items) -> bool {
        assert!(self.open);
        self.ours = true;
        self.items = items.clone();
        self.replaced.push(items.clone());
        if self.move_on_replace {
            self.focus = (2, 2)
        }
        !std::mem::take(&mut self.fail_once)
    }
}
