//! One serialized clipboard transaction, including the delay after Ctrl+V.
use crate::control::Focus;
use std::sync::{Mutex, TryLockError};
pub type Items = Vec<(u32, Vec<u8>)>;
pub const MAX: usize = 32 << 20;
pub const EXCLUDE: [&str; 3] = [
    "ExcludeClipboardContentFromMonitorProcessing",
    "CanIncludeInClipboardHistory",
    "CanUploadToCloudClipboard",
];
pub fn allowed(id: u32, name: &str) -> bool {
    matches!(id, 1 | 7 | 8 | 13 | 15 | 16 | 17)
        || EXCLUDE.contains(&name)
        || matches!(
            name,
            "HTML Format"
                | "Rich Text Format"
                | "PNG"
                | "image/png"
                | "text/html"
                | "text/_moz_htmlcontext"
                | "text/x-moz-url-priv"
                | "Chromium internal source URL"
                | "Chromium internal source RFH token"
                | "FileName"
                | "FileNameW"
                | "Preferred DropEffect"
                | "msvcp_text_conversion"
        )
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stroke {
    Down(u16),
    Up(u16),
    Char(u16),
}
pub trait Desktop {
    fn now(&self) -> f64;
    fn sleep(&mut self, seconds: f64);
    fn focus(&self) -> Focus;
    fn modified(&self) -> bool;
    fn send(&mut self, events: &[Stroke]) -> bool;
    fn open(&mut self) -> bool;
    fn close(&mut self);
    fn formats(&self) -> Option<Vec<(u32, String)>>;
    fn register(&self, name: &str) -> u32;
    fn bytes(&self, id: u32, remaining: usize) -> Option<Vec<u8>>;
    fn ours(&self) -> bool;
    fn replace(&mut self, items: &Items) -> bool;
}
pub fn snapshot(d: &impl Desktop) -> Option<Items> {
    let mut remaining = MAX;
    let mut data = vec![];
    let formats = d.formats()?;
    if formats.iter().any(|x| x.0 == 2) && !formats.iter().any(|x| matches!(x.0, 8 | 17)) {
        return None;
    }
    for (id, name) in formats {
        if id == 2 {
            continue;
        }
        if !allowed(id, &name) {
            return None;
        }
        let bytes = d.bytes(id, remaining)?;
        remaining = remaining.checked_sub(bytes.len())?;
        data.push((id, bytes))
    }
    Some(data)
}
pub(crate) fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}
pub fn text_items(d: &impl Desktop, text: &str) -> Option<Items> {
    let mut items = vec![(13, utf16(text))];
    for (i, name) in EXCLUDE.iter().enumerate() {
        let id = d.register(name);
        if id == 0 {
            return None;
        }
        items.push((id, vec![0; if i == 0 { 1 } else { 4 }]))
    }
    Some(items)
}
fn safe(d: &impl Desktop, target: Focus) -> bool {
    target.0 != 0 && d.focus() == target && !d.modified()
}
/// Held while a text is being inserted, which borrows the clipboard.
static LOCK: Mutex<()> = Mutex::new(());
/// Copy on request. Fail during an insertion, or Ctrl+V could pick up this text instead.
pub fn copy(d: &mut impl Desktop, text: &str) -> bool {
    let _guard = match LOCK.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::Poisoned(e)) => e.into_inner(),
        Err(TryLockError::WouldBlock) => return false,
    };
    leave(d, text, "copied") == "copied"
}
pub(crate) fn leave(d: &mut impl Desktop, text: &str, why: &'static str) -> &'static str {
    if !d.open() {
        return "lost";
    }
    let ok = text_items(d, text.trim_end()).is_some_and(|items| d.replace(&items));
    d.close();
    if ok { why } else { "lost" }
}
fn swap(d: &mut impl Desktop, text: &str) -> Option<Items> {
    if !d.open() {
        return None;
    }
    let saved = snapshot(d).and_then(|saved| {
        let items = text_items(d, text)?;
        if d.replace(&items) {
            Some(saved)
        } else {
            d.replace(&saved);
            None
        }
    });
    d.close();
    saved
}
pub fn deliver(
    d: &mut impl Desktop,
    text: &str,
    target: Focus,
    typing: bool,
    delay: f64,
) -> (&'static str, f64) {
    use Stroke::*;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let end = d.now() + 10.;
    while d.modified() && d.now() < end {
        d.sleep(0.02)
    }
    if d.modified() {
        return (leave(d, text, "held"), d.now());
    }
    if !safe(d, target) {
        return (leave(d, text, "moved"), d.now());
    }
    if !typing && let Some(saved) = swap(d, text) {
        let status = if !safe(d, target) {
            "moved"
        } else if d.send(&[Down(17), Down(86), Up(86), Up(17)]) {
            "pasted"
        } else {
            "blocked"
        };
        let sent = d.now();
        if status == "pasted" {
            d.sleep(delay)
        }
        if d.open() {
            if d.ours()
                && d.bytes(13, MAX)
                    .is_some_and(|v| v.starts_with(&utf16(text)))
            {
                d.replace(&saved);
            }
            d.close()
        }
        if status == "pasted" {
            return (status, sent);
        }
        return (leave(d, text, status), d.now());
    }
    let units = text.encode_utf16().collect::<Vec<_>>();
    for chunk in units.chunks(100) {
        if !safe(d, target) {
            return (leave(d, text, "moved"), d.now());
        }
        let mut events = vec![];
        for &u in chunk {
            if u == 10 {
                events.extend([Down(13), Up(13)])
            } else {
                events.push(Char(u))
            }
        }
        if !d.send(&events) {
            return (leave(d, text, "blocked"), d.now());
        }
    }
    ("typed", d.now())
}
