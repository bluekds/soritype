use super::*;
use crate::config::chord_name;
use windows_sys::Win32::UI::Shell::*;
pub const LANG_MENU: u16 = 204;
pub const LANG_FIRST: u16 = 300;
pub const RECENT_MENU: u16 = 205;
pub const RECENT_FIRST: u16 = 400;
pub const SETTINGS: u16 = 201;
pub const QUIT: u16 = 202;
pub const UPDATE: u16 = 203;
const IMAGES: [&[u8]; 3] = [
    include_bytes!("../../../assets/tray_idle.png"),
    include_bytes!("../../../assets/tray_rec.png"),
    include_bytes!("../../../assets/tray_busy.png"),
];
pub fn copy(dst: &mut [u16], s: &str) {
    dst.fill(0);
    let mut pos = 0;
    for c in s.chars() {
        if pos + c.len_utf16() >= dst.len() {
            break;
        }
        pos += c.encode_utf16(&mut dst[pos..]).len();
    }
}
/// The last ten texts, newest first. They stay in memory and are gone when the app exits.
/// An open menu works on its own copy, so a dictation that ends meanwhile cannot shift the choice.
#[derive(Default, Clone)]
pub struct Recent(std::collections::VecDeque<String>);
impl Recent {
    pub fn push(&mut self, text: String) {
        self.0.truncate(9);
        self.0.push_front(text);
    }
    pub fn get(&self, id: u16) -> Option<&str> {
        let at = id.checked_sub(RECENT_FIRST)?;
        self.0.get(usize::from(at)).map(String::as_str)
    }
    /// One line per text. A single & would underline the next letter.
    pub fn labels(&self) -> Vec<(u16, String)> {
        (RECENT_FIRST..)
            .zip(&self.0)
            .map(|(id, s)| {
                let line = s.split_whitespace().collect::<Vec<_>>().join(" ");
                let mut label = line.chars().take(30).collect::<String>();
                if line.chars().nth(30).is_some() {
                    label.push('…')
                }
                (id, label.replace('&', "&&"))
            })
            .collect()
    }
}
#[derive(Default, Clone, PartialEq, Eq)]
pub struct Menu {
    pub language: crate::language::Language,
    pub blocked: bool,
    pub hold: String,
    pub toggle: String,
    pub version: Option<String>,
    pub device: String,
}
impl Menu {
    pub fn from(m: &SettingsModel) -> Self {
        Self {
            language: m.values.language,
            blocked: m.language_block().is_some(),
            hold: hold_name(&m.values),
            toggle: if m.values.toggle.is_empty() {
                String::new()
            } else {
                chord_name(&m.values.toggle)
            },
            version: m.version.clone(),
            device: m.device().into(),
        }
    }
    pub fn tip(&self) -> String {
        self.ready().replacen(
            crate::text::hold_suffix(),
            crate::text::short_hold_suffix(),
            1,
        )
    }
    pub fn ready(&self) -> String {
        let mut t = crate::text::tray_hold(&self.hold);
        if !self.toggle.is_empty() {
            t += &crate::text::to_toggle(&self.toggle)
        }
        t
    }
    pub fn languages(&self) -> Vec<(u16, String, bool)> {
        let ko = self.language.korean();
        crate::language::Language::choices(ko)
            .into_iter()
            .map(|l| {
                (
                    LANG_FIRST
                        + crate::language::Language::all()
                            .position(|x| x == l)
                            .unwrap() as u16,
                    l.name(ko),
                    l == self.language,
                )
            })
            .collect()
    }
    pub fn entries(&self) -> Vec<(u16, String)> {
        let mut v = vec![];
        if let Some(ver) = &self.version {
            v.push((UPDATE, crate::text::update_to(ver)))
        }
        v.push((0, crate::text::tray_hold_device(&self.hold, &self.device)));
        if !self.toggle.is_empty() {
            v.push((0, crate::text::tray_toggle(&self.toggle)))
        }
        v.extend([
            (0, "".into()),
            (RECENT_MENU, crate::text::recent().into()),
            (LANG_MENU, crate::text::dictation_language().into()),
            (SETTINGS, crate::text::settings().into()),
            (DICT, crate::text::open_replacements().into()),
            (0, "".into()),
            (QUIT, crate::text::quit().into()),
        ]);
        v
    }
}
pub(super) struct Tray {
    data: NOTIFYICONDATAW,
    icons: [HICON; 3],
    old: Option<(Menu, usize)>,
    pub(super) registered: bool,
    retry: Option<Instant>,
}
impl Tray {
    pub(super) fn new(h: HWND, id: u32) -> Result<Self> {
        let mut t = Self {
            data: NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as _,
                hWnd: h,
                uID: id,
                uCallbackMessage: TRAY,
                ..Default::default()
            },
            icons: [null_mut(); 3],
            old: None,
            registered: false,
            retry: None,
        };
        for (slot, img) in t.icons.iter_mut().zip(IMAGES) {
            *slot = unsafe {
                CreateIconFromResourceEx(
                    img.as_ptr(),
                    img.len() as _,
                    1,
                    0x30000,
                    0,
                    0,
                    LR_DEFAULTSIZE,
                )
            };
            ensure!(!slot.is_null(), crate::text::tray_icon_error())
        }
        Ok(t)
    }
    pub fn update(&mut self, menu: Menu, icon: usize, reset: bool) -> Result<()> {
        if !reset && self.retry.is_some_and(|at| at.elapsed().as_secs() < 1) {
            return Ok(());
        }
        if reset || self.retry.is_some() {
            if self.registered || self.retry.is_some() {
                unsafe {
                    Shell_NotifyIconW(NIM_DELETE, &self.data);
                }
            }
            self.registered = false;
        }
        if self.registered
            && self
                .old
                .as_ref()
                .is_some_and(|(m, i)| m == &menu && icon == *i)
        {
            return Ok(());
        }
        self.data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        self.data.hIcon = self.icons[icon];
        copy(
            &mut self.data.szTip,
            &format!(
                "soritype {VERSION} {} {}",
                if crate::text::ko() { "—" } else { "·" },
                menu.tip()
            ),
        );
        let op = if self.registered { NIM_MODIFY } else { NIM_ADD };
        if unsafe { Shell_NotifyIconW(op, &self.data) } == 0 {
            self.registered = false;
            self.retry = Some(Instant::now());
            self.old = None;
            return Ok(());
        }
        self.retry = None;
        self.registered = true;
        self.old = Some((menu, icon));
        Ok(())
    }
    pub fn balloon(&mut self, s: &str) {
        self.data.uFlags = NIF_INFO;
        self.data.dwInfoFlags = NIIF_INFO;
        copy(&mut self.data.szInfoTitle, "soritype");
        copy(&mut self.data.szInfo, s);
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &self.data);
        }
    }
}
pub(super) fn build(menu: &Menu, recent: &Recent) -> HMENU {
    unsafe {
        let m = CreatePopupMenu();
        if m.is_null() {
            return m;
        }
        for (id, s) in menu.entries() {
            if id == RECENT_MENU {
                let sub = CreatePopupMenu();
                if sub.is_null() {
                    continue;
                }
                let labels = recent.labels();
                for (item, label) in &labels {
                    AppendMenuW(sub, MF_STRING, *item as _, wide(label).as_ptr());
                }
                if AppendMenuW(
                    m,
                    MF_POPUP | if labels.is_empty() { MF_GRAYED } else { 0 },
                    sub as _,
                    wide(&s).as_ptr(),
                ) == 0
                {
                    DestroyMenu(sub);
                }
                continue;
            }
            if id == LANG_MENU {
                let sub = CreatePopupMenu();
                if sub.is_null() {
                    continue;
                }
                let mut selected = 0;
                for (item, name, checked) in menu.languages() {
                    AppendMenuW(sub, MF_STRING, item as _, wide(&name).as_ptr());
                    if checked {
                        selected = item;
                    }
                }
                CheckMenuRadioItem(
                    sub,
                    LANG_FIRST.into(),
                    (LANG_FIRST + 13).into(),
                    selected.into(),
                    MF_BYCOMMAND,
                );
                if AppendMenuW(
                    m,
                    MF_POPUP | if menu.blocked { MF_GRAYED } else { 0 },
                    sub as _,
                    wide(&s).as_ptr(),
                ) == 0
                {
                    DestroyMenu(sub);
                }
                continue;
            }
            AppendMenuW(
                m,
                if s.is_empty() {
                    MF_SEPARATOR
                } else if id == 0 {
                    MF_GRAYED
                } else {
                    MF_STRING
                },
                id as _,
                wide(&s).as_ptr(),
            );
        }
        SetMenuDefaultItem(m, SETTINGS.into(), 0);
        m
    }
}
pub(super) fn popup(h: HWND, menu: &Menu, recent: &Recent) -> u16 {
    let m = build(menu, recent);
    if m.is_null() {
        return 0;
    }
    unsafe {
        let mut pt = POINT::default();
        GetCursorPos(&mut pt);
        SetForegroundWindow(h);
        let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, null());
        PostMessageW(h, WM_NULL, 0, 0);
        DestroyMenu(m);
        id as u16
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            if self.registered || self.retry.is_some() {
                Shell_NotifyIconW(NIM_DELETE, &self.data);
            }
            for i in self.icons {
                if !i.is_null() {
                    DestroyIcon(i);
                }
            }
        }
    }
}
