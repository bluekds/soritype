use super::*;
use std::{cell::Cell, collections::BTreeMap, rc::Rc};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
fn tabs() -> [&'static str; 6] {
    [
        crate::text::shortcuts(),
        crate::text::dictation(),
        crate::text::mic_startup(),
        crate::text::updates(),
        crate::text::models(),
        crate::text::mt_title(),
    ]
}
const STYLE: u32 = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
// Logical pixels at 96 DPI. Colors use Win32 COLORREF (BGR).
const WIDTH: i32 = 744;
const HEIGHT: i32 = 504;
const GAP: i32 = 8;
const MARGIN: i32 = 2 * GAP;
const PAGE_W: i32 = WIDTH - 2 * MARGIN;
const PAGE_H: i32 = 376;
const PAD: i32 = 20;
const LINE: i32 = PAGE_W - 2 * PAD;
const FIELD: i32 = 176;
const VALUE_W: i32 = PAGE_W - PAD - FIELD;
const GLYPH: i32 = 20;
const INDENT: i32 = PAD + GLYPH;
const LABEL_W: i32 = 150;
pub(super) const BACK: u32 = 0xf0f0f0;
const WHITE: u32 = 0xffffff;
pub(super) const BORDER: u32 = 0xe9e1dc;
pub(super) const MUTED: u32 = 0x695847;
pub(super) const TITLE: u32 = 0x5c3619;
const RADIUS: i32 = 9;
const PAGE_ID: usize = 200;
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, IsWindowEnabled};

#[derive(Default, Clone, Copy, PartialEq)]
struct Flow {
    tiny: bool,
    mic: i32,
    source: i32,

    status: i32,
}
impl Flow {
    fn cards(self, page: usize) -> [(i32, i32); 3] {
        let shift = self.mic;
        match page {
            5 => [(0, 150), (158, 270), (278, 376)],
            0 => [(0, 260), (268, 376), (0, 0)],
            1 => [(0, 176), (184, 282), (290, 392)],
            2 => [
                (0, 96 + shift),
                (104 + shift, 176 + shift),
                (184 + shift, 288 + shift),
            ],
            4 => [
                (0, 224 + self.source),
                (232 + self.source, 332 + self.source),
                (0, 0),
            ],
            _ => [(0, 104), (112, 328 + self.status), (0, 0)],
        }
    }
    fn dividers(self, page: usize) -> [i32; 2] {
        match page {
            0 => [92, 182],
            1 if self.tiny => [60, 117],
            1 => [46, 110],
            4 => [48 + self.source, 164 + self.source],
            3 => [181, 262 + self.status],
            _ => [0, 0],
        }
    }
    fn extra(self, page: usize) -> i32 {
        match page {
            1 => 16,
            2 => self.mic,
            3 => (self.status - 48).max(0),
            4 => (self.source - 24).max(0),
            _ => 0,
        }
    }
}
// Stable address through DestroyWindow, also during synchronous child paints inside sync().
struct Paint {
    dpi: Cell<i32>,
    flow: Cell<Flow>,
    contrast: Cell<bool>,
    title: Cell<HFONT>,
    note: Cell<HFONT>,
    focus: Cell<HWND>,
    background: HBRUSH,
    paper: HBRUSH,
    pen: Cell<HPEN>,
    buffered: bool,
}
pub(super) fn high_contrast() -> bool {
    // HIGHCONTRASTW layout (the Accessibility bindings are optional).
    #[repr(C)]
    struct Contrast {
        size: u32,
        flags: u32,
        scheme: *mut u16,
    }
    let mut data = Contrast {
        size: std::mem::size_of::<Contrast>() as _,
        flags: 0,
        scheme: null_mut(),
    };
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            data.size,
            (&mut data as *mut Contrast).cast(),
            0,
        ) != 0
            && data.flags & 1 != 0
    }
}
fn border(dpi: i32) -> HPEN {
    unsafe { CreatePen(PS_SOLID, (dpi + 48) / 96, BORDER) }
}
impl Drop for Paint {
    fn drop(&mut self) {
        unsafe {
            if self.buffered {
                BufferedPaintUnInit();
            }
            DeleteObject(self.background);
            DeleteObject(self.paper);
            DeleteObject(self.pen.get());
        }
    }
}
impl Paint {
    fn draw(&self, h: HWND, dc: HDC, page: Option<usize>) {
        unsafe {
            let mut r = RECT::default();
            GetClientRect(h, &mut r);
            if self.contrast.get() {
                FillRect(dc, &r, GetSysColorBrush(COLOR_WINDOW));
                return;
            }
            FillRect(dc, &r, self.background);
            let Some(i) = page else { return };
            let px = |v: i32| v * self.dpi.get() / 96;
            let old = SelectObject(dc, self.pen.get());
            let brush = SelectObject(dc, self.paper);
            let flow = self.flow.get();
            for (top, bottom) in flow.cards(i) {
                if bottom > top {
                    RoundRect(
                        dc,
                        0,
                        px(top),
                        px(PAGE_W),
                        px(bottom),
                        px(2 * RADIUS),
                        px(2 * RADIUS),
                    );
                }
            }
            for y in flow.dividers(i) {
                if y != 0 {
                    MoveToEx(dc, px(PAD), px(y), null_mut());
                    LineTo(dc, px(PAGE_W - PAD), px(y));
                }
            }
            SelectObject(dc, brush);
            SelectObject(dc, old);
        }
    }
}
fn forward_colors(h: HWND) {
    unsafe {
        let mut child = GetWindow(h, GW_CHILD);
        while !child.is_null() {
            SendMessageW(child, WM_SYSCOLORCHANGE, 0, 0);
            child = GetWindow(child, GW_HWNDNEXT);
        }
    }
}

pub(super) fn paint_message(h: HWND, msg: u32, w: usize, l: isize) -> Option<isize> {
    unsafe {
        let p = (GetWindowLongPtrW(h, GWLP_USERDATA) as *const Paint).as_ref()?;
        let page = (GetWindowLongW(h, GWL_STYLE) as u32 & WS_CHILD != 0)
            .then(|| GetDlgCtrlID(h) as usize - PAGE_ID);
        match msg {
            WM_ACTIVATE | WM_SETFOCUS if page.is_none() => {
                if msg == WM_ACTIVATE && w as u16 == WA_INACTIVE as u16 {
                    let f = GetFocus();
                    if IsChild(h, f) != 0 {
                        p.focus.set(f);
                    }
                } else if IsIconic(h) == 0 {
                    let f = p.focus.get();
                    let target =
                        if IsChild(h, f) != 0 && IsWindowVisible(f) != 0 && IsWindowEnabled(f) != 0
                        {
                            f
                        } else {
                            GetDlgItem(h, 99)
                        };
                    if !target.is_null() && GetFocus() != target {
                        SetFocus(target);
                    }
                }
                Some(0)
            }
            WM_SYSCOLORCHANGE if page.is_some() => {
                forward_colors(h);
                None
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE if page.is_none() => {
                p.contrast.set(high_contrast());
                if msg == WM_SYSCOLORCHANGE {
                    forward_colors(h);
                }
                RedrawWindow(h, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
                None
            }
            WM_ERASEBKGND => Some(1),
            WM_PRINTCLIENT => {
                p.draw(h, w as _, page);
                Some(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                let mut target = null_mut();
                let buffer = if p.buffered && page.is_some() {
                    BeginBufferedPaint(dc, &ps.rcPaint, BPBF_COMPATIBLEBITMAP, null(), &mut target)
                } else {
                    0
                };
                if buffer != 0 {
                    p.draw(h, target, page);
                    EndBufferedPaint(buffer, 1);
                } else {
                    p.draw(h, dc, page);
                }
                EndPaint(h, &ps);
                Some(0)
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                let (bg, fg, brush) = if p.contrast.get() {
                    (
                        GetSysColor(COLOR_WINDOW),
                        GetSysColor(COLOR_WINDOWTEXT),
                        GetSysColorBrush(COLOR_WINDOW),
                    )
                } else {
                    let fg = if SendMessageW(l as _, WM_GETFONT, 0, 0) == p.title.get() as isize {
                        TITLE
                    } else if SendMessageW(l as _, WM_GETFONT, 0, 0) == p.note.get() as isize {
                        MUTED
                    } else {
                        GetSysColor(COLOR_WINDOWTEXT)
                    };
                    if page.is_some() {
                        (WHITE, fg, p.paper)
                    } else {
                        (BACK, fg, p.background)
                    }
                };
                SetBkColor(w as _, bg);
                SetTextColor(w as _, fg);
                Some(brush as _)
            }
            _ => None,
        }
    }
}
#[derive(Default, Clone, Copy)]
pub(super) struct Escape {
    pub listening: bool,
    // Either shortcut capture or dictation can post cancellation before WM_KEYDOWN.
    pub cancel: Option<u32>,
}
#[derive(Debug, PartialEq)]
enum KeyAction {
    Pass,
    Swallow,
    Close,
    Switch,
}
fn shortcut_action(
    win: HWND,
    msg: &MSG,
    child: bool,
    capture: bool,
    dropped: bool,
    ctrl: bool,
    escape: Escape,
) -> KeyAction {
    if msg.message != WM_KEYDOWN || (msg.hwnd != win && !child) || capture || dropped {
        return KeyAction::Pass;
    }
    match msg.wParam {
        9 if ctrl => KeyAction::Switch,
        27 if escape.listening
            || msg.lParam & (1 << 30) != 0
            || escape
                .cancel
                .is_some_and(|time| time.wrapping_sub(msg.time) < 2000) =>
        {
            KeyAction::Swallow
        }
        27 => KeyAction::Close,
        _ => KeyAction::Pass,
    }
}

pub(super) struct View {
    pub win: Window,
    pub tabs: HWND,
    language_hint: HWND,
    language_value: HWND,
    tiny: bool,
    pub pages: Vec<HWND>,
    paint: Rc<Paint>,
    heading: Font,
    current: HWND,
    source: HWND,
    source_text: String,
    model_hint: HWND,
    import_hint: HWND,
    hints: [&'static str; 2],
    mic_note: HWND,
    mic_name: String,
    font: Font,
    note: Font,
    pub controls: BTreeMap<u16, HWND>,
    items: BTreeMap<u16, Vec<String>>,
    pub dpi: i32,
    pub clipped: Vec<String>,
    extra: i32,
    scroll: i32,
    limit: i32,
    descriptions: Vec<(HWND, String, i32)>,
    layout: Vec<(HWND, [i32; 4], bool)>,
    footer: HWND,
    last_footer: String,
    mt_status: HWND,
    status: HWND,
    hint: HWND,
    last: String,
    rendered_status: String,
    hidden: bool,
}
fn position(area: RECT, w: i32, h: i32, previous: Option<RECT>) -> (i32, i32) {
    let (aw, ah) = (area.right - area.left, area.bottom - area.top);
    previous.map_or(
        (
            area.left + ((aw - w) / 2).max(0),
            area.top + ((ah - h) / 3).max(0),
        ),
        |r| {
            (
                r.left.clamp(area.left, (area.right - w).max(area.left)),
                r.top.clamp(area.top, (area.bottom - h).max(area.top)),
            )
        },
    )
}
#[test]
fn monitor_work_area() {
    let left = RECT {
        left: -1920,
        top: -100,
        right: 0,
        bottom: 920,
    };
    let old = Some(RECT {
        left: -1234,
        top: 14,
        ..Default::default()
    });
    assert_eq!(position(left, 800, 600, old), (-1234, 14));
    assert_eq!(position(left, 2400, 1200, old), (-1920, -100));
    let primary = RECT {
        left: 0,
        top: 40,
        right: 1280,
        bottom: 768,
    };
    assert_eq!(position(primary, 800, 600, old), (0, 40));
    assert_eq!(position(left, 800, 600, Some(primary)), (-800, 40));
}
impl View {
    pub fn create(m: &SettingsModel, dpi: i32, hidden: bool) -> Result<Self> {
        Self::create_at(m, dpi, hidden, None)
    }
    pub fn rebuild(&self, m: &SettingsModel) -> Result<Self> {
        let mut rect = RECT::default();
        ensure!(unsafe { GetWindowRect(self.win.0, &mut rect) } != 0);
        Self::create_at(m, self.dpi, self.hidden, Some(rect))
    }
    fn create_at(
        m: &SettingsModel,
        dpi: i32,
        hidden: bool,
        previous: Option<RECT>,
    ) -> Result<Self> {
        unsafe {
            let px = |v: i32| v * dpi / 96;
            let mut r = RECT {
                left: 0,
                top: 0,
                right: px(WIDTH),
                bottom: px(HEIGHT),
            };
            AdjustWindowRectExForDpi(&mut r, STYLE, 0, 0, dpi as _);
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let area = if let Some(rect) = previous {
                let mut info = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as _,
                    ..Default::default()
                };
                ensure!(
                    GetMonitorInfoW(MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST), &mut info)
                        != 0
                );
                info.rcWork
            } else {
                primary()?.0.rcWork
            };
            let ah = area.bottom - area.top;
            let (x, y) = if hidden {
                (-16000, -16000)
            } else {
                position(area, w, h, previous)
            };
            let limit = if hidden { 0 } else { (h - ah).max(0) };
            let win = window(
                crate::text::soritype_settings(),
                STYLE | WS_CLIPCHILDREN | if limit > 0 { WS_VSCROLL } else { 0 },
                if hidden {
                    WS_EX_NOACTIVATE | WS_EX_CONTROLPARENT
                } else {
                    WS_EX_CONTROLPARENT
                },
                w,
                h - limit,
            )?;
            let hwnd = win.0;
            SetWindowPos(
                hwnd,
                null_mut(),
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            if limit > 0 {
                SetScrollRange(hwnd, SB_VERT, 0, limit, 1);
            }
            // DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND (ignored on Windows 10).
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as _,
                (&DWMWCP_ROUND as *const i32).cast(),
                4,
            );
            let heading = Font::weighted(10, dpi, 700)?;
            let note = Font::new(9, dpi)?;
            let paint = Rc::new(Paint {
                note: Cell::new(note.0),
                focus: Cell::default(),
                dpi: Cell::new(dpi),
                flow: Cell::default(),
                contrast: Cell::new(high_contrast()),
                title: Cell::new(heading.0),
                background: CreateSolidBrush(BACK),
                paper: CreateSolidBrush(WHITE),
                pen: Cell::new(border(dpi)),
                buffered: BufferedPaintInit() >= 0,
            });
            ensure!(
                !paint.pen.get().is_null() && !paint.background.is_null() && !paint.paper.is_null()
            );
            let ptr = &*paint as *const Paint as isize;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr);
            let mut v = Self {
                paint,
                heading,
                current: null_mut(),
                source: null_mut(),
                source_text: String::new(),
                model_hint: null_mut(),
                import_hint: null_mut(),
                hints: ["", ""],
                mic_note: null_mut(),
                mic_name: String::new(),
                win,
                tabs: null_mut(),
                language_hint: null_mut(),
                language_value: null_mut(),
                tiny: false,
                pages: vec![],
                font: Font::new(10, dpi)?,
                note,
                controls: BTreeMap::new(),
                items: BTreeMap::new(),
                dpi,
                clipped: vec![],
                extra: 0,
                scroll: 0,
                limit,
                descriptions: vec![],
                layout: vec![],
                footer: null_mut(),
                last_footer: m.footer(),
                mt_status: null_mut(),
                status: null_mut(),
                hint: null_mut(),
                last: String::new(),
                rendered_status: String::new(),
                hidden,
            };
            v.tabs = v.child(
                hwnd,
                "SysTabControl32",
                "",
                WS_TABSTOP | WS_GROUP | TCS_FIXEDWIDTH,
                99,
                [MARGIN, 12, PAGE_W, 42],
            )?;
            SendMessageW(v.tabs, TCM_SETPADDING, 0, (px(14) | (px(7) << 16)) as _);
            SendMessageW(v.tabs, TCM_SETITEMSIZE, 0, (px(116) | (px(34) << 16)) as _);
            for (i, title) in tabs().iter().enumerate() {
                let label = extent(v.tabs, &v.font, title, px(116), false);
                if label.right > px(112) || label.bottom > px(31) {
                    v.clipped.push(title.to_string())
                }
                let mut text = wide(title);
                let item = TCITEMW {
                    mask: TCIF_TEXT,
                    pszText: text.as_mut_ptr(),
                    ..Default::default()
                };
                ensure!(
                    SendMessageW(v.tabs, TCM_INSERTITEMW, i, &item as *const _ as isize)
                        == i as isize
                );
                let page = CreateWindowExW(
                    WS_EX_CONTROLPARENT,
                    wide(CLASS).as_ptr(),
                    null(),
                    WS_CHILD | WS_GROUP | WS_CLIPCHILDREN,
                    px(MARGIN),
                    px(64),
                    px(PAGE_W),
                    px(PAGE_H),
                    hwnd,
                    (i + PAGE_ID) as _,
                    module(),
                    null(),
                );
                ensure!(!page.is_null());
                SetWindowLongPtrW(page, GWLP_USERDATA, ptr);
                v.pages.push(page);
                v.layout.push((page, [MARGIN, 64, PAGE_W, PAGE_H], false));
            }
            let mut tabrect = RECT::default();
            SendMessageW(v.tabs, TCM_GETITEMRECT, 0, &mut tabrect as *mut _ as _);
            ensure!(tabrect.bottom <= px(42), "tab too tall");
            let p = v.pages[0];
            for (id, y, label, note) in [
                (
                    HOLD,
                    9,
                    crate::text::hold_label(),
                    crate::text::hold_the_key_to_speak_release(),
                ),
                (
                    TOGGLE,
                    99,
                    crate::text::toggle(),
                    crate::text::press_once_to_start_again_to(),
                ),
                (
                    SWITCH,
                    189,
                    crate::text::switch_label(),
                    crate::text::switch_note(),
                ),
                (
                    KEYBOARD,
                    279,
                    crate::text::keyboard_type(),
                    crate::text::only_for_korean_keyboards_auto_checks(),
                ),
            ] {
                v.label(p, label, [PAD, y + 4, LABEL_W, 24])?;
                v.combo(
                    p,
                    id,
                    [
                        FIELD,
                        y,
                        if id == KEYBOARD {
                            VALUE_W
                        } else {
                            VALUE_W - 184
                        },
                        290,
                    ],
                )?;
                if id != KEYBOARD {
                    v.button(
                        p,
                        crate::text::set_shortcut(),
                        match id {
                            HOLD => CAP_HOLD,
                            SWITCH => CAP_SWITCH,
                            _ => CAP_TOGGLE,
                        },
                        0,
                        [PAGE_W - PAD - 176, y - 3, 176, 32],
                    )?;
                }
                v.label(
                    p,
                    note,
                    [
                        PAD,
                        y + 34,
                        LINE,
                        if id == KEYBOARD {
                            54
                        } else if id == SWITCH {
                            30
                        } else {
                            48
                        },
                    ],
                )?;
            }
            let p = v.pages[1];
            v.label(p, crate::text::language(), [PAD, 13, LABEL_W, 24])?;
            v.combo(p, LANGUAGE, [FIELD, 8, 260, 340])?;
            v.language_value = v.child(
                p,
                "STATIC",
                crate::text::korean(),
                SS_NOPREFIX,
                0,
                [FIELD, 13, VALUE_W, 24],
            )?;
            v.language_hint = v.child(
                p,
                "STATIC",
                crate::text::tiny_is_available_only_for_korean(),
                SS_NOPREFIX,
                0,
                [PAD, 37, LINE, 20],
            )?;
            v.button(
                p,
                crate::text::remove_fillers_and_repeats(),
                CLEAN,
                BS_AUTOCHECKBOX,
                [PAD, 50, 360, 28],
            )?;
            v.label(p, crate::text::clean_help(), [INDENT, 78, LINE - GLYPH, 24])?;
            v.button(
                p,
                crate::text::add_a_trailing_space(),
                SPACE,
                BS_AUTOCHECKBOX,
                [PAD, 114, 360, 28],
            )?;
            v.label(
                p,
                crate::text::space_help(),
                [INDENT, 142, LINE - GLYPH, 24],
            )?;
            v.label(p, crate::text::insert_text(), [PAD, 200, LABEL_W, 24])?;
            v.button(
                p,
                crate::text::paste_fast(),
                PASTE,
                BS_AUTORADIOBUTTON,
                [FIELD, 194, 144, 30],
            )?;
            v.button(
                p,
                crate::text::type_without_clipboard(),
                TYPE,
                BS_AUTORADIOBUTTON,
                [FIELD + 152, 194, 330, 30],
            )?;
            v.label(
                p,
                crate::text::paste_help(),
                [FIELD + GLYPH, 226, VALUE_W - GLYPH, 52],
            )?;
            v.label(p, crate::text::replacements(), [PAD, 305, LABEL_W, 24])?;
            v.button(p, crate::text::open(), DICT, 0, [FIELD, 298, 116, 32])?;
            v.label(p, crate::text::dictionary_help(), [PAD, 336, LINE, 48])?;
            let p = v.pages[2];
            v.label(p, crate::text::microphone(), [PAD, 24, LABEL_W, 24])?;
            v.combo(p, MIC, [FIELD, 20, VALUE_W, 300])?;
            v.mic_note = v.child(p, "STATIC", "", SS_NOPREFIX, 0, [PAD, 52, LINE, 1])?;
            ShowWindow(v.mic_note, SW_HIDE);
            v.label(
                p,
                crate::text::changes_apply_next_time_you_dictate(),
                [PAD, 60, LINE, 26],
            )?;
            v.button(
                p,
                crate::text::start_soritype_with_windows(),
                AUTO,
                BS_AUTOCHECKBOX,
                [PAD, 114, 550, 32],
            )?;
            v.label(
                p,
                crate::text::settings_are_saved_automatically(),
                [INDENT, 148, LINE - GLYPH, 24],
            )?;
            v.button(
                p,
                crate::text::copy_diagnostics(),
                128,
                0,
                [PAD, 200, 152, 34],
            )?;
            v.label(
                p,
                crate::text::copies_version_languages_model_type_and(),
                [PAD, 244, LINE, 32],
            )?;
            let p = v.pages[3];
            v.button(
                p,
                crate::text::notify_me_of_new_versions(),
                UPDATES,
                BS_AUTOCHECKBOX,
                [PAD, 24, 550, 30],
            )?;
            v.label(
                p,
                crate::text::checks_github_once_a_day_for(),
                [INDENT, 60, LINE - GLYPH, 36],
            )?;
            v.label(p, crate::text::installed(), [PAD, 150, LABEL_W, 24])?;
            v.child(
                p,
                "STATIC",
                VERSION,
                SS_NOPREFIX,
                0,
                [FIELD, 150, VALUE_W, 24],
            )?;
            v.label(p, crate::text::available(), [PAD, 194, LABEL_W, 24])?;
            v.last = m.update_text();
            v.status = v.child(p, "STATIC", "", SS_NOPREFIX, 0, [FIELD, 194, VALUE_W, 24])?;

            let y = 222;
            for (i, text) in [
                crate::text::check_now(),
                crate::text::update_button(),
                crate::text::release_notes(),
            ]
            .iter()
            .enumerate()
            {
                let b = v.button(
                    p,
                    text,
                    120 + i as u16,
                    0,
                    [FIELD + 140 * i as i32, y, 132, 32],
                )?;
                EnableWindow(b, m.update_buttons(true)[i] as _);
            }
            v.label(p, &m.update_hint(), [PAD, 276, LINE, 48])?;
            v.hint = v.layout.last().unwrap().0;
            let p = v.pages[4];
            v.label(p, crate::text::current_model(), [PAD, 14, LABEL_W, 24])?;
            v.current = v.child(
                p,
                "STATIC",
                &m.description(),
                SS_NOPREFIX,
                0,
                [FIELD, 14, VALUE_W, 24],
            )?;
            v.source = v.child(
                p,
                "STATIC",
                "",
                SS_NOPREFIX | 0x4000,
                0,
                [FIELD, 38, VALUE_W, 22],
            )?;
            ShowWindow(v.source, SW_HIDE);
            v.label(p, crate::text::choose_model(), [PAD, 66, LABEL_W, 24])?;
            v.combo(p, SIZE, [FIELD, 62, VALUE_W, 240])?;
            v.button(p, crate::text::apply_button(), 123, 0, [FIELD, 98, 368, 32])?;
            v.button(
                p,
                crate::text::remove_model(),
                127,
                0,
                [FIELD + 376, 98, 140, 32],
            )?;
            v.model_hint = v.child(p, "STATIC", "", SS_NOPREFIX, 0, [FIELD, 136, VALUE_W, 24])?;
            v.label(p, crate::text::device(), [PAD, 184, LABEL_W, 24])?;
            v.combo(p, DEVICE, [FIELD, 180, VALUE_W, 120])?;
            v.label(p, crate::text::add_a_model(), [PAD, 250, LABEL_W, 24])?;
            v.import_hint = v.child(p, "STATIC", "", SS_NOPREFIX, 0, [FIELD, 250, VALUE_W, 24])?;
            for (id, title, x, w) in [
                (124, crate::text::folder(), FIELD, 144),
                (125, "ZIP…", FIELD + 152, 144),
                (126, "Hugging Face…", FIELD + 304, 212),
            ] {
                v.button(p, title, id, 0, [x, 282, w, 34])?;
            }
            let p = v.pages[5];
            use crate::text as t;
            v.label(p, t::mt_intro(), [PAD, 9, LINE, 24])?;
            v.label(p, t::mt_to(), [PAD, 41, LABEL_W, 24])?;
            v.combo(p, MT_TO, [FIELD, 37, 320, 340])?;
            v.label(p, t::mt_hint(), [FIELD, 70, VALUE_W, 24])?;
            v.label(p, t::mt_key(), [PAD, 108, LABEL_W, 24])?;
            v.combo(p, MT, [FIELD, 104, 320, 240])?;
            v.button(p, t::set_shortcut(), CAP_MT, 0, [FIELD + 328, 102, 188, 32])?;
            v.label(p, t::mt_model(), [PAD, 169, LABEL_W, 24])?;
            v.mt_status = v.child(
                p,
                "STATIC",
                "",
                SS_NOPREFIX | 0x4000,
                0,
                [FIELD, 169, VALUE_W, 24],
            )?;
            let mb = crate::update::translator::package()
                .bytes()
                .div_ceil(1_000_000);
            let size = if mb >= 1000 {
                format!("{},{:03}", mb / 1000, mb % 1000)
            } else {
                mb.to_string()
            };
            v.button(
                p,
                &t::mt_download(&size),
                DOWNLOAD_MT,
                0,
                [FIELD, 197, 206, 32],
            )?;
            v.button(p, t::mt_cancel(), CANCEL_MT, 0, [FIELD + 214, 197, 120, 32])?;
            v.button(p, t::mt_delete(), DELETE_MT, 0, [FIELD + 342, 197, 120, 32])?;
            v.label(p, t::mt_memory(), [PAD, 237, LINE, 26])?;
            v.label(p, t::mt_terms(), [PAD, 298, LABEL_W, 24])?;
            v.button(p, t::mt_open(), TERMS, 0, [FIELD, 292, 206, 32])?;
            v.label(p, t::mt_sample(), [PAD, 338, LINE, 28])?;
            v.label(hwnd, &m.footer(), [24, 464, 576, 32])?;
            v.footer = v.layout.last().unwrap().0;
            v.button(hwnd, crate::text::close(), CLOSE, 0, [616, 456, 112, 32])?;
            v.reflow(true);
            v.select(m.tab);
            v.sync(m, u64::MAX);
            if hidden {
                for id in MT_TO..=DEVICE {
                    let c = v.controls[&id];
                    let mut r = RECT::default();
                    GetClientRect(c, &mut r);
                    for s in &v.items[&id] {
                        let size = extent(c, &v.font, s, r.right, false);
                        if size.right > r.right - px(30) || size.bottom > r.bottom {
                            v.clipped.push(s.clone());
                        }
                    }
                }
                let caption = crate::text::press_keys_now();
                let size = extent(hwnd, &v.font, caption, px(175), false);
                if size.right > px(154) || size.bottom > px(30) {
                    v.clipped.push(caption.into());
                }
            }
            ensure!(SetTimer(hwnd, 1, 250, None) != 0);
            Ok(v)
        }
    }
    fn child(
        &mut self,
        p: HWND,
        class: &str,
        label: &str,
        style: u32,
        id: u16,
        b: [i32; 4],
    ) -> Result<HWND> {
        unsafe {
            let [x, y, w, h] = b.map(|n| n * self.dpi / 96);
            let c = CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(label).as_ptr(),
                WS_VISIBLE | WS_CHILD | style,
                x,
                y,
                w,
                h,
                p,
                id as usize as _,
                module(),
                null(),
            );
            ensure!(!c.is_null(), crate::text::cannot_create_control(class));
            // Version values use body text while retaining their STATIC control IDs.
            let note = id == 0
                && !(self.pages.get(1) == Some(&p) && b[0] == FIELD && b[1] == 13)
                && !(self.pages.get(3) == Some(&p) && b[0] == FIELD)
                && !(self.pages.get(4) == Some(&p) && b[1] == 14 && b[0] == FIELD);
            self.layout.push((c, b, note));
            let font = self.font_for(note, b);
            SendMessageW(c, WM_SETFONT, font.0 as usize, 0);
            if !label.is_empty() {
                let width = w - if id == 0 { 0 } else { 30 * self.dpi / 96 };
                let r = extent(c, font, label, width, id == 0);
                if r.right > width || r.bottom > h {
                    self.clipped.push(label.into())
                }
            }
            if id != 0 {
                self.controls.insert(id, c);
            }
            Ok(c)
        }
    }
    fn font_for(&self, note: bool, b: [i32; 4]) -> &Font {
        if !note {
            &self.font
        } else if b[0] == PAD && b[2] == LABEL_W {
            &self.heading
        } else {
            &self.note
        }
    }
    fn label(&mut self, p: HWND, s: &str, b: [i32; 4]) -> Result<()> {
        let h = self.child(p, "STATIC", s, SS_NOPREFIX, 0, b)?;
        if p != self.win.0 && self.font_for(true, b).0 == self.note.0 {
            self.descriptions.push((h, s.to_owned(), b[2]));
        }
        Ok(())
    }
    fn button(&mut self, p: HWND, s: &str, id: u16, style: i32, b: [i32; 4]) -> Result<HWND> {
        self.child(
            p,
            "BUTTON",
            s,
            style as u32 | if id == TYPE { 0 } else { WS_GROUP | WS_TABSTOP },
            id,
            b,
        )
    }
    fn combo(&mut self, p: HWND, id: u16, b: [i32; 4]) -> Result<()> {
        let c = self.child(
            p,
            "COMBOBOX",
            "",
            WS_GROUP | WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
            id,
            b,
        )?;
        unsafe {
            SendMessageW(c, CB_SETDROPPEDWIDTH, (620 * self.dpi / 96) as _, 0);
        }
        Ok(())
    }
    pub fn select(&mut self, i: usize) {
        unsafe {
            SendMessageW(self.tabs, TCM_SETCURSEL, i, 0);
            if self.extra != self.paint.flow.get().extra(i) {
                self.reflow(false);
            }
            for (j, h) in self.pages.iter().enumerate() {
                SetWindowPos(
                    *h,
                    self.tabs,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE
                        | SWP_NOSIZE
                        | SWP_NOACTIVATE
                        | if j == i {
                            SWP_SHOWWINDOW
                        } else {
                            SWP_HIDEWINDOW
                        },
                );
            }
        }
    }
    // Pretranslate only settings keystrokes. Native combos keep Escape while open.
    pub fn shortcut(
        &mut self,
        m: &mut SettingsModel,
        msg: &MSG,
        ctrl: bool,
        shift: bool,
        escape: Escape,
    ) -> bool {
        unsafe {
            let dropped = self.controls.iter().any(|(&id, &h)| {
                (MT_TO..=DEVICE).contains(&id) && SendMessageW(h, CB_GETDROPPEDSTATE, 0, 0) != 0
            });
            match shortcut_action(
                self.win.0,
                msg,
                IsChild(self.win.0, msg.hwnd) != 0,
                m.capture.is_some(),
                dropped,
                ctrl,
                escape,
            ) {
                KeyAction::Switch => {
                    m.tab = (m.tab + if shift { 5 } else { 1 }) % tabs().len();
                    self.select(m.tab);
                    if !self.hidden {
                        SetFocus(self.tabs);
                        self.follow_focus(GetFocus());
                    }
                }
                KeyAction::Close => {
                    PostMessageW(self.win.0, WM_CLOSE, 0, 0);
                }
                KeyAction::Swallow => {}
                KeyAction::Pass => return false,
            }
            true
        }
    }
    pub fn show(&self) {
        if !self.hidden {
            unsafe {
                ShowWindow(self.win.0, SW_RESTORE);
                SetWindowPos(
                    self.win.0,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE,
                );
                SetForegroundWindow(self.win.0);
                SetFocus(self.tabs);
                SetTimer(self.win.0, 2, 400, None);
            }
        }
    }
    pub fn scroll(&mut self, code: usize) {
        let next = match code & 65535 {
            0 => self.scroll - 24,
            1 => self.scroll + 24,
            2 => 0,
            3 => self.limit,
            4 | 5 => (code >> 16) as i32,
            _ => return,
        }
        .clamp(0, self.limit);
        unsafe {
            ScrollWindowEx(
                self.win.0,
                0,
                self.scroll - next,
                null(),
                null(),
                null_mut(),
                null_mut(),
                SW_SCROLLCHILDREN | SW_INVALIDATE | SW_ERASE,
            );
            SetScrollPos(self.win.0, SB_VERT, next, 1);
        }
        self.scroll = next;
    }
    // STATIC breaks Korean inside words. Measure complete words first, then
    // split only identifiers that cannot fit even on an empty line.
    fn wrapped(&self, text: &str, width: i32, font: &Font) -> String {
        let fits = |s: &str| extent(self.win.0, font, s, width, false).right <= width;
        let mut out = String::new();
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                out.push('\n');
            }
            let mut start = out.len();
            for word in line.split_inclusive(' ') {
                let prev = out.len();
                out.push_str(word);
                if fits(out[start..].trim_end()) {
                    continue;
                }
                out.truncate(prev);
                if prev > start {
                    if out.ends_with(' ') {
                        out.pop();
                    }
                    out.push('\n');
                    start = out.len();
                }
                if fits(word.trim_end()) {
                    out.push_str(word);
                    continue;
                }
                for ch in word.chars() {
                    out.push(ch);
                    if !fits(out[start..].trim_end()) {
                        out.pop();
                        out.push('\n');
                        start = out.len();
                        out.push(ch);
                    }
                }
            }
        }
        out
    }
    fn reflow(&mut self, scale: bool) {
        unsafe {
            let dpi = self.dpi;
            let px = |n: i32| n * dpi / 96;
            if scale {
                for (h, text, width) in &self.descriptions {
                    SetWindowTextW(
                        *h,
                        wide(&self.wrapped(text, px(*width), &self.note)).as_ptr(),
                    );
                }
            }
            let height = |text: &str, width, font: &Font| {
                (extent(self.win.0, font, text, px(width), true).bottom * 96 + dpi - 1) / dpi
            };
            let long = extent(self.win.0, &self.font, &self.mic_name, px(VALUE_W), false).right
                > px(VALUE_W - 32);
            let status = self.wrapped(&self.last, px(VALUE_W), &self.font);
            let mic = self.wrapped(&self.mic_name, px(LINE), &self.note);
            if scale || self.rendered_status != status {
                self.rendered_status.clone_from(&status);
                SetWindowTextW(self.status, wide(&status).as_ptr());
            }
            let f = Flow {
                tiny: self.tiny,
                source: 24 * self.source_text.lines().count() as i32,
                mic: if long {
                    height(&mic, LINE, &self.note) + GAP
                } else {
                    0
                },
                status: (height(&status, VALUE_W, &self.font) - 20).max(0),
            };
            let old = self.paint.flow.replace(f);
            if long {
                SetWindowTextW(self.mic_note, wide(&mic).as_ptr());
            }
            if long != (old.mic > 0) {
                ShowWindow(
                    self.mic_note,
                    if long { SW_SHOWNOACTIVATE } else { SW_HIDE },
                );
            }
            let page = SendMessageW(self.tabs, TCM_GETCURSEL, 0, 0) as usize;
            let extra = f.extra(page);
            if !scale && old == f && self.extra == extra {
                return;
            }
            let mut client = RECT::default();
            GetClientRect(self.win.0, &mut client);
            self.extra = extra;
            // Hidden DPI probes still have the host monitor's nonclient metrics.
            if scale && self.hidden && self.limit == 0 {
                let mut r = RECT::default();
                GetWindowRect(self.win.0, &mut r);
                SetWindowPos(
                    self.win.0,
                    null_mut(),
                    0,
                    0,
                    px(WIDTH) + r.right - r.left - client.right,
                    px(HEIGHT) + r.bottom - r.top - client.bottom,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
                GetClientRect(self.win.0, &mut client);
            }
            // Spend up to one grid unit on either side of the footer before scrolling.
            let footer_shift = extra - extra.min(2 * GAP) / 2;
            // Keep the scrollbar and horizontal origin stable across tabs.
            let largest = f.extra(2).max(f.extra(3));
            let overflow =
                |growth: i32| (px(HEIGHT + (growth - 2 * GAP).max(0)) - client.bottom).max(0);
            let reserve = overflow(largest) > 0;
            self.limit = overflow(extra);
            self.scroll = self.scroll.min(self.limit);
            let info = SCROLLINFO {
                cbSize: size_of::<SCROLLINFO>() as _,
                fMask: SIF_RANGE | SIF_POS | if reserve { SIF_DISABLENOSCROLL } else { 0 },
                nMax: self.limit,
                nPos: self.scroll,
                ..Default::default()
            };
            SetScrollInfo(self.win.0, SB_VERT, &info, 1);
            let dictation = scale || old.tiny != f.tiny;
            let audio = scale || old.mic != f.mic;
            let update = scale || old.status != f.status;
            for &(h, b, note) in &self.layout {
                let parent = GetParent(h);
                let id = GetDlgCtrlID(h);
                let [mut x, mut y, width, mut height] = b;
                if parent == self.win.0 {
                    if let Some(i) = self.pages.iter().position(|&page| page == h) {
                        height += f.extra(i);
                    } else if h != self.tabs {
                        y += footer_shift;
                    }
                    if reserve {
                        x -= GAP;
                    }
                } else if parent == self.pages[1] && dictation && (50..=142).contains(&y) {
                    // Divide the extra line between the two checkbox rows.
                    if f.tiny {
                        y += if y < 110 { 14 } else { 7 };
                    }
                } else if h == self.source {
                    height = (f.source - 2).max(1);
                } else if parent == self.pages[4] && y >= 48 && (scale || old.source != f.source) {
                    y += f.source;
                } else if parent == self.pages[2] && audio {
                    if h == self.mic_note {
                        height = f.mic.max(1);
                    } else if y >= 60 {
                        y += f.mic;
                    }
                } else if parent == self.pages[3] && update {
                    if h == self.status {
                        height += f.status;
                    }
                    if (120..=122).contains(&id) || h == self.hint {
                        y += f.status;
                    }
                } else if !scale {
                    continue;
                }
                if scale {
                    SendMessageW(h, WM_SETFONT, self.font_for(note, b).0 as _, 1);
                    if (MT_TO..=DEVICE).contains(&(id as u16)) {
                        SendMessageW(
                            h,
                            CB_SETDROPPEDWIDTH,
                            px(if id as u16 == LANGUAGE { 260 } else { 620 }) as _,
                            0,
                        );
                    }
                }
                let top = px(y) - if parent == self.win.0 { self.scroll } else { 0 };
                SetWindowPos(
                    h,
                    null_mut(),
                    px(x),
                    top,
                    px(width),
                    px(height),
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            for (i, changed) in [
                (1, dictation),
                (2, audio),
                (3, update),
                (4, old.source != f.source),
            ] {
                if changed {
                    InvalidateRect(self.pages[i], null(), 0);
                }
            }
            if scale {
                SendMessageW(self.tabs, TCM_SETPADDING, 0, (px(14) | (px(7) << 16)) as _);
                SendMessageW(
                    self.tabs,
                    TCM_SETITEMSIZE,
                    0,
                    (px(116) | (px(34) << 16)) as _,
                );
                RedrawWindow(
                    self.win.0,
                    null(),
                    null_mut(),
                    RDW_INVALIDATE | RDW_ALLCHILDREN,
                );
            }
        }
    }
    pub fn rescale(&mut self, dpi: i32, rect: RECT) -> Result<()> {
        unsafe {
            let m = MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as _,
                ..Default::default()
            };
            ensure!(GetMonitorInfoW(m, &mut info) != 0);
            let mut bounds = RECT {
                right: WIDTH * dpi / 96,
                bottom: HEIGHT * dpi / 96,
                ..Default::default()
            };
            AdjustWindowRectExForDpi(&mut bounds, STYLE, 0, 0, dpi as _);
            let height = bounds.bottom - bounds.top;
            let area = info.rcWork;
            self.limit = if self.hidden {
                0
            } else {
                (height - (area.bottom - area.top)).max(0)
            };
            self.scroll = 0;
            let h = self.win.0;
            SetScrollRange(h, SB_VERT, 0, self.limit, 1);
            SetScrollPos(h, SB_VERT, 0, 1);
            SetWindowPos(
                h,
                null_mut(),
                rect.left,
                rect.top
                    .clamp(area.top, (area.bottom - height).max(area.top)),
                bounds.right - bounds.left,
                height - self.limit,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );
            if self.dpi == dpi {
                self.reflow(true);
                return Ok(());
            }
            let fonts = (
                Font::new(10, dpi)?,
                Font::new(9, dpi)?,
                Font::weighted(10, dpi, 700)?,
            );
            let pen = border(dpi);
            ensure!(!pen.is_null());
            DeleteObject(self.paint.pen.replace(pen));
            self.paint.dpi.set(dpi);
            self.paint.title.set(fonts.2.0);
            self.paint.note.set(fonts.1.0);
            let old = (
                std::mem::replace(&mut self.font, fonts.0),
                std::mem::replace(&mut self.note, fonts.1),
                std::mem::replace(&mut self.heading, fonts.2),
            );
            self.dpi = dpi;
            self.reflow(true);
            drop(old);
            Ok(())
        }
    }
    pub fn follow_focus(&mut self, f: HWND) {
        if self.limit == 0 {
            return;
        }
        unsafe {
            if IsChild(self.win.0, f) == 0 {
                return;
            }
            let mut r = RECT::default();
            GetWindowRect(f, &mut r);
            MapWindowPoints(null_mut(), self.win.0, (&mut r as *mut RECT).cast(), 2);
            let mut client = RECT::default();
            GetClientRect(self.win.0, &mut client);
            let delta = r.top.min(0) + (r.bottom - client.bottom).max(0);
            if delta != 0 {
                self.scroll(4 | (((self.scroll + delta).max(0) as usize) << 16));
            }
        }
    }
    #[cfg(feature = "measure")]
    pub(super) fn force_contrast(&self, on: bool) {
        self.paint.contrast.set(on || high_contrast());
    }
    #[cfg(feature = "measure")]
    pub(super) fn resized_fixture(&mut self) {
        self.limit = 1;
        self.reflow(true);
    }
    #[cfg(feature = "measure")]
    pub(super) fn cards(&self, i: usize) -> [RECT; 3] {
        self.paint.flow.get().cards(i).map(|(top, bottom)| RECT {
            left: 0,
            right: PAGE_W * self.dpi / 96,
            top: top * self.dpi / 96,
            bottom: bottom * self.dpi / 96,
        })
    }
    pub fn task_matches(&self, label: &str) -> bool {
        let mut text = [0; 96];
        let n = unsafe { GetWindowTextW(self.controls[&123], text.as_mut_ptr(), 96) };
        String::from_utf16_lossy(&text[..n as usize]) == label
    }
    pub fn sync(&mut self, m: &SettingsModel, now: u64) {
        unsafe {
            let mut changed = false;
            // Disabled dropdowns can render without their selected text in WM_PRINT.
            // Use a read-only value and explanation while Tiny locks the language.
            let locked =
                m.values.model_size == ModelSize::Tiny || m.selection == Some(ModelSize::Tiny);
            changed |= self.tiny != locked;
            self.tiny = locked;
            ShowWindow(
                self.language_value,
                if locked { SW_SHOWNOACTIVATE } else { SW_HIDE },
            );
            ShowWindow(
                self.language_hint,
                if locked { SW_SHOWNOACTIVATE } else { SW_HIDE },
            );
            ShowWindow(
                self.controls[&LANGUAGE],
                if locked { SW_HIDE } else { SW_SHOWNOACTIVATE },
            );
            for id in MT_TO..=DEVICE {
                let c = self.controls[&id];
                if SendMessageW(c, CB_GETDROPPEDSTATE, 0, 0) != 0 {
                    continue;
                }
                if let Some((list, i)) = m.combo(id, now) {
                    if self.items.get(&id) != Some(&list) {
                        SendMessageW(c, CB_RESETCONTENT, 0, 0);
                        for name in &list {
                            SendMessageW(c, CB_ADDSTRING, 0, wide(name).as_ptr() as _);
                        }
                        self.items.insert(id, list);
                    }
                    if id == MIC && self.mic_name != self.items[&id][i] {
                        self.mic_name.clone_from(&self.items[&id][i]);
                        changed = true;
                    }
                    if SendMessageW(c, CB_GETCURSEL, 0, 0) != i as isize {
                        SendMessageW(c, CB_SETCURSEL, i, 0);
                    }
                }
            }
            for id in [CLEAN, SPACE, PASTE, TYPE, AUTO, UPDATES] {
                let c = self.controls[&id];
                let Some(on) = m.sync_check(id, now) else {
                    continue;
                };
                if (SendMessageW(c, BM_GETCHECK, 0, 0) != 0) != on {
                    SendMessageW(c, BM_SETCHECK, on as _, 0);
                }
            }
            for id in [PASTE, TYPE] {
                let c = self.controls[&id];
                let style = GetWindowLongW(c, GWL_STYLE) as u32;
                let active = SendMessageW(c, BM_GETCHECK, 0, 0) != 0;
                if active != (style & WS_TABSTOP != 0) {
                    SetWindowLongW(
                        c,
                        GWL_STYLE,
                        ((style & !WS_TABSTOP) | if active { WS_TABSTOP } else { 0 }) as _,
                    );
                }
            }
            let focus = windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus();
            for (&id, &h) in &self.controls {
                if (120..=122).contains(&id) {
                    continue;
                }
                let mt_allowed = !m.preparing
                    && m.restarting.is_none()
                    && !matches!(
                        m.update,
                        UpdateState::Downloading(_) | UpdateState::Installing
                    );
                let enabled = match id {
                    SIZE | DEVICE | 123..=127 if m.translation.busy() => false,
                    DELETE_MT | DOWNLOAD_MT if !mt_allowed => false,
                    MT_TO | MT | CAP_MT => m.translation == Translation::Ready,
                    DOWNLOAD_MT => {
                        cfg!(target_arch = "x86_64")
                            && matches!(
                                m.translation,
                                Translation::Missing | Translation::Failed(_)
                            )
                    }
                    CANCEL_MT => matches!(m.translation, Translation::Downloading(_)),
                    DELETE_MT => {
                        matches!(m.translation, Translation::Ready | Translation::Failed(_))
                    }
                    _ => true,
                } && (id != LANGUAGE || m.language_block().is_none())
                    && (id != SPACE || !m.values.language.separator().is_empty())
                    && (!m.loading
                        || id == CLOSE
                        || (m.recovering && matches!(id, SIZE | DEVICE | 123..=127)))
                    && (id != DEVICE || m.values.model_size == crate::config::ModelSize::Standard)
                    && (id != DEVICE || m.fixed_device.is_none())
                    && (id != 123 || !m.gpu_task.is_empty())
                    && (id != 127
                        || (m.chosen().is_some() && m.chosen() != m.values.custom_model.as_ref()))
                    && (!matches!(id, SIZE | 124..=127)
                        || (!m.explicit_model && !m.preparing && m.restarting.is_none()))
                    && (id != DEVICE
                        || (m.selection.is_none() && !m.preparing && m.restarting.is_none()));
                if focus == h && (!enabled || (id == 123 && m.gpu_task.is_empty())) {
                    SetFocus(self.tabs);
                }
                EnableWindow(h, enabled as _);
            }
            let label = if m.gpu_task.is_empty() {
                crate::text::apply_button()
            } else {
                &m.gpu_task
            };
            if !self.task_matches(label) {
                SetWindowTextW(self.controls[&123], wide(label).as_ptr());
            }
            let source = m.source_label();
            if source != self.source_text {
                // SS_ENDELLIPSIS forces one line even with an explicit line break.
                let style = GetWindowLongW(self.source, GWL_STYLE);
                let ellipsis = if source.contains('\n') { 0 } else { 0x4000 };
                SetWindowLongW(self.source, GWL_STYLE, (style & !0x4000) | ellipsis);
                self.source_text = source;
                SetWindowTextW(self.source, wide(&self.source_text).as_ptr());
                ShowWindow(
                    self.source,
                    if self.source_text.is_empty() {
                        SW_HIDE
                    } else {
                        SW_SHOWNOACTIVATE
                    },
                );
                changed = true;
            }
            let hints = [
                if m.chosen().is_some() && m.chosen() == m.values.custom_model.as_ref() {
                    crate::text::apply_a_different_model_before_removing()
                } else if m.selection.unwrap_or(m.values.model_size) == ModelSize::Tiny {
                    crate::text::cpu_only_restart_required_powered_by()
                } else if m.selection.unwrap_or(m.values.model_size) == ModelSize::Light {
                    crate::text::cpu_only_restarts_after_dictation_and()
                } else {
                    crate::text::restarts_after_dictation_and_typing_finish()
                },
                if m.import_test_failed {
                    crate::text::recognition_test_failed_model_was_not()
                } else {
                    crate::text::import_a_fine_tuned_model_source()
                },
            ];
            for (i, h) in [self.model_hint, self.import_hint].into_iter().enumerate() {
                if hints[i] != self.hints[i] {
                    SetWindowTextW(h, wide(hints[i]).as_ptr());
                }
            }
            self.hints = hints;
            for (i, on) in m.update_buttons(true).into_iter().enumerate() {
                let h = self.controls[&(120 + i as u16)];
                if focus == h && (!on || m.loading) {
                    SetFocus(self.tabs);
                }
                EnableWindow(h, (on && !m.loading) as _);
            }
            let footer = m.footer();
            if footer != self.last_footer {
                SetWindowTextW(self.current, wide(&m.description()).as_ptr());
                SetWindowTextW(self.footer, wide(&footer).as_ptr());
                self.last_footer = footer;
            }
            let status = m.update_text();
            if status != self.last {
                self.last = status;
                if let Some((_, text, width)) = self
                    .descriptions
                    .iter_mut()
                    .find(|(h, _, _)| *h == self.hint)
                {
                    *text = m.update_hint();
                    let (text, width) = (text.clone(), *width);
                    let wrapped = self.wrapped(&text, width * self.dpi / 96, &self.note);
                    SetWindowTextW(self.hint, wide(&wrapped).as_ptr());
                }
                changed = true;
            }
            if changed {
                self.reflow(false);
            }
            SetWindowTextW(self.mt_status, wide(&m.translation.label()).as_ptr());
            for id in [CAP_HOLD, CAP_TOGGLE, CAP_SWITCH, CAP_MT] {
                let c = self.controls[&id];
                let mut text = [0; 80];
                let n = GetWindowTextW(c, text.as_mut_ptr(), 80);
                if String::from_utf16_lossy(&text[..n as usize]) != m.caption(id) {
                    SetWindowTextW(c, wide(m.caption(id)).as_ptr());
                }
            }
        }
    }
}
impl Drop for View {
    fn drop(&mut self) {
        unsafe {
            KillTimer(self.win.0, 1);
            KillTimer(self.win.0, 2);
        }
    }
}

#[test]
fn settings_keys() {
    use KeyAction::*;
    let win = std::ptr::without_provenance_mut(1);
    let mut key = MSG {
        hwnd: win,
        message: WM_KEYDOWN,
        wParam: 27,
        time: 100,
        ..Default::default()
    };
    let decide = |k: &MSG, child, capture, dropped, ctrl, escape| {
        shortcut_action(win, k, child, capture, dropped, ctrl, escape)
    };
    let idle = Escape::default();
    let esc = |k: &MSG, e| decide(k, false, false, false, false, e);
    assert_eq!(esc(&key, idle), Close);
    assert_eq!(decide(&key, false, true, false, false, idle), Pass);
    assert_eq!(decide(&key, false, false, true, false, idle), Pass);
    assert_eq!(
        esc(
            &key,
            Escape {
                listening: true,
                ..idle
            }
        ),
        Swallow
    );
    // capturecancel and cancel share the same timestamp filter.
    for (time, action) in [(99, Close), (100, Swallow), (101, Swallow)] {
        assert_eq!(
            esc(
                &key,
                Escape {
                    cancel: Some(time),
                    ..idle
                }
            ),
            action
        );
    }
    for (cancel, sent, action) in [
        (u32::MAX - 5, 10, Close),
        (10, u32::MAX - 5, Swallow),
        (100, 100 + (1 << 31) + 1, Close),
        (100, 5100, Close),
        (2099, 100, Swallow),
        (2100, 100, Close),
    ] {
        key.time = sent;
        assert_eq!(
            esc(
                &key,
                Escape {
                    cancel: Some(cancel),
                    ..idle
                }
            ),
            action
        );
    }
    key.time = 100;
    key.lParam = 1 << 30;
    assert_eq!(esc(&key, idle), Swallow);
    key.lParam = 0;
    key.hwnd = std::ptr::without_provenance_mut(2);
    assert_eq!(esc(&key, idle), Pass);
    assert_eq!(decide(&key, true, false, false, false, idle), Close);
    key.wParam = 9;
    assert_eq!(decide(&key, false, false, false, true, idle), Pass);
    assert_eq!(decide(&key, true, false, false, true, idle), Switch);
    key.hwnd = win;
    assert_eq!(esc(&key, idle), Pass);
    assert_eq!(decide(&key, false, false, false, true, idle), Switch);
}
