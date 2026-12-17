//! Never wait for a console selection or a slow pipe on a real-time path.
use crossbeam_channel::{Receiver, Sender, bounded};
use std::{
    io::Write,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

#[derive(Clone)]
pub(crate) struct Reporter {
    pub ui: Option<crate::ui::Bus>,
    tx: Sender<(bool, String)>,
    lost: Arc<AtomicUsize>,
}
impl Reporter {
    pub(crate) fn channel() -> (Self, Receiver<(bool, String)>) {
        let (tx, rx) = bounded(128);
        (
            Self {
                ui: None,
                tx,
                lost: Arc::default(),
            },
            rx,
        )
    }
    pub fn start() -> std::io::Result<Self> {
        let (log, rx) = Self::channel();
        let lost = log.lost.clone();
        std::thread::Builder::new()
            .name("console-writer".into())
            .spawn(move || {
                for (error, line) in rx {
                    if error {
                        let _ = writeln!(std::io::stderr(), "{line}");
                    } else {
                        let _ = writeln!(std::io::stdout(), "{line}");
                    }
                    let n = lost.swap(0, Ordering::Relaxed);
                    if n != 0 {
                        let _ = writeln!(std::io::stderr(), "출력 {n}건 생략");
                    }
                }
            })?;
        Ok(log)
    }
    pub fn emit(&self, event: crate::ui::UiEvent) {
        if let Some(bus) = &self.ui {
            bus.post(event)
        }
    }
    pub fn send(&self, error: bool, line: String) {
        if self.tx.try_send((error, line)).is_err() {
            self.lost.fetch_add(1, Ordering::Relaxed);
        }
    }
}
#[test]
fn blocked_console_drops_excess() {
    let (log, rx) = Reporter::channel();
    for _ in 0..1000 {
        log.send(true, String::new())
    }
    assert_eq!(rx.len(), 128);
    assert_eq!(log.lost.load(Ordering::Relaxed), 872);
}
