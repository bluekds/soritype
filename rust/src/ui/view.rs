use super::*;
use std::collections::BTreeMap;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
pub(super) const TABS: [&str; 4] = ["단축키", "받아쓴 글", "마이크·시작", "업데이트"];
const STYLE: u32 = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
pub(super) struct View {
    pub win: Window,
    pub tabs: HWND,
    pub pages: Vec<HWND>,
    font: Font,
    note: Font,
    pub controls: BTreeMap<u16, HWND>,
    items: BTreeMap<u16, Vec<String>>,
    pub dpi: i32,
    pub clipped: Vec<String>,
    scroll: i32,
    limit: i32,
    layout: Vec<(HWND, [i32; 4], bool)>,
    footer: HWND,
    last_footer: String,
    status: HWND,
    hint: HWND,
    last: String,
    hidden: bool,
}
impl View {
    pub fn create(m: &SettingsModel, dpi: i32, hidden: bool) -> Result<Self> {
        unsafe {
            let px = |v: i32| v * dpi / 96;
            let mut r = RECT {
                left: 0,
                top: 0,
                right: px(740),
                bottom: px(458),
            };
            AdjustWindowRectExForDpi(&mut r, STYLE, 0, 0, dpi as _);
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let area = primary()?.0.rcWork;
            let (aw, ah) = (area.right - area.left, area.bottom - area.top);
            let limit = if hidden { 0 } else { (h - ah).max(0) };
            let win = window(
                "soritype 설정",
                STYLE | if limit > 0 { WS_VSCROLL } else { 0 },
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
                if hidden {
                    -16000
                } else {
                    area.left + ((aw - w) / 2).max(0)
                },
                if hidden {
                    -16000
                } else {
                    area.top + ((ah - h) / 3).max(0)
                },
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            if limit > 0 {
                SetScrollRange(hwnd, SB_VERT, 0, limit, 1);
            }
            let mut v = Self {
                win,
                tabs: null_mut(),
                pages: vec![],
                font: Font::new(10, dpi)?,
                note: Font::new(9, dpi)?,
                controls: BTreeMap::new(),
                items: BTreeMap::new(),
                dpi,
                clipped: vec![],
                scroll: 0,
                limit,
                layout: vec![],
                footer: null_mut(),
                last_footer: m.footer(),
                status: null_mut(),
                hint: null_mut(),
                last: String::new(),
                hidden,
            };
            v.tabs = v.child(
                hwnd,
                "SysTabControl32",
                "",
                WS_TABSTOP | WS_GROUP | TCS_FIXEDWIDTH,
                99,
                [14, 14, 712, 42],
            )?;
            SendMessageW(v.tabs, TCM_SETPADDING, 0, (px(14) | (px(7) << 16)) as _);
            SendMessageW(v.tabs, TCM_SETITEMSIZE, 0, (px(150) | (px(34) << 16)) as _);
            for (i, title) in TABS.iter().enumerate() {
                let label = extent(v.tabs, &v.font, title, px(150), false);
                if label.right > px(142) || label.bottom > px(31) {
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
                    WS_CHILD | WS_GROUP,
                    px(17),
                    px(56),
                    px(706),
                    px(334),
                    hwnd,
                    null_mut(),
                    module(),
                    null(),
                );
                ensure!(!page.is_null());
                EnableThemeDialogTexture(page, ETDT_ENABLETAB);
                v.pages.push(page);
                v.layout.push((page, [17, 56, 706, 334], false));
            }
            let mut tabrect = RECT::default();
            SendMessageW(v.tabs, TCM_GETITEMRECT, 0, &mut tabrect as *mut _ as _);
            ensure!(tabrect.bottom <= px(42), "tab too tall");
            let p = v.pages[0];
            for (id, y, label, note) in [
                (
                    HOLD,
                    12,
                    "길게 누르고 말하기",
                    "이 키를 누르고 있는 동안 듣고, 떼면 받아 적어 커서 자리에 넣습니다. 짧게 누르거나 다른 키와 함께 누르면 원래 키로 동작합니다.",
                ),
                (
                    TOGGLE,
                    118,
                    "한 번 눌러 켜고 끄기",
                    "한 번 누르면 듣기 시작하고, 다시 누르면 받아 적습니다. 길게 말할 때 편합니다. Esc를 누르면 취소합니다. 어느 방식이든 한 번에 2분까지 듣습니다.",
                ),
                (
                    KEYBOARD,
                    224,
                    "키보드 종류",
                    "한/영·한자 키를 단축키로 쓸 때만 상관있습니다. 한/영·한자 키를 뗄 때 신호가 오는지 자동으로 알아냅니다. 키를 떼도 받아쓰기가 끝나지 않거나 한/영 전환이 잘 안 되면 직접 고르세요.",
                ),
            ] {
                v.label(p, label, [17, y + 5, 153, 25])?;
                v.combo(p, id, [172, y, if id == KEYBOARD { 505 } else { 330 }, 290])?;
                if id != KEYBOARD {
                    v.button(
                        p,
                        "누르는 키로 지정…",
                        if id == HOLD { CAP_HOLD } else { CAP_TOGGLE },
                        0,
                        [511, y - 1, 175, 32],
                    )?;
                }
                v.label(p, note, [17, y + 39, 663, 58])?;
            }
            let p = v.pages[1];
            v.button(
                p,
                "군말·반복 지우기",
                CLEAN,
                BS_AUTOCHECKBOX,
                [17, 5, 360, 26],
            )?;
            v.label(
                p,
                "‘어어’, ‘음음’ 같은 군말과 ‘그 그’처럼 더듬은 말을 지웁니다.",
                [17, 34, 664, 28],
            )?;
            v.button(
                p,
                "끝에 띄어쓰기 붙이기",
                SPACE,
                BS_AUTOCHECKBOX,
                [17, 69, 360, 26],
            )?;
            v.label(
                p,
                "이어서 받아쓴 글과 붙지 않게 끝에 빈칸을 하나 넣습니다.",
                [17, 99, 664, 28],
            )?;
            v.label(p, "넣는 방식", [17, 143, 140, 27])?;
            v.button(
                p,
                "붙여넣기 (빠름)",
                PASTE,
                BS_AUTORADIOBUTTON,
                [170, 137, 160, 30],
            )?;
            v.button(
                p,
                "글자 입력 (클립보드 안 씀)",
                TYPE,
                BS_AUTORADIOBUTTON,
                [340, 137, 330, 30],
            )?;
            v.label(p,"붙여넣기는 클립보드를 잠깐 빌려 쓰고 원래 내용을 되돌려 놓습니다. 붙여넣기가 잘 안 되는 프로그램에서는 글자 입력을 고르세요. 긴 글은 조금 느립니다.",[17,173,664,50])?;
            v.label(p, "바꾸기 사전", [17, 240, 140, 27])?;
            v.button(p, "열기", DICT, 0, [170, 234, 116, 32])?;
            v.label(p,"자주 틀리는 말을 원하는 말로 고칩니다. 한 줄에 ‘틀린 말 => 바꿀 말’로 적고 저장하면 바로 적용됩니다. 오른쪽을 비우면 그 말을 지웁니다.",[17,275,664,50])?;
            let p = v.pages[2];
            v.label(p, "사용할 마이크", [17, 18, 145, 28])?;
            v.combo(p, MIC, [172, 12, 510, 300])?;
            v.label(p, "모델 크기", [17, 61, 145, 28])?;
            v.combo(p, SIZE, [172, 55, 510, 150])?;
            v.label(
                p,
                "경량과 초경량은 CPU 전용입니다. 초경량 · Powered by Moonshine AI",
                [17, 93, 664, 28],
            )?;
            v.label(p, "음성 인식 장치", [17, 131, 145, 28])?;
            v.combo(p, DEVICE, [172, 125, 310, 120])?;
            v.label(
                p,
                "모델이나 장치를 바꾸면 진행 중인 녹음과 글 입력이 끝난 뒤 다시 시작합니다.",
                [17, 162, 664, 30],
            )?;
            let task = v.button(p, "", 123, 0, [17, 194, 655, 30])?;
            ShowWindow(task, SW_HIDE);
            v.button(
                p,
                "Windows를 켜면 soritype도 함께 켜기",
                AUTO,
                BS_AUTOCHECKBOX,
                [17, 232, 550, 32],
            )?;
            v.label(
                p,
                "마이크는 다음 받아쓰기부터 적용됩니다. 새 마이크는 앱을 다시 켜면 표시됩니다.
설정은 자동 저장됩니다. 모델 크기는 적용 버튼으로 확정하세요.",
                [17, 266, 664, 44],
            )?;
            let p = v.pages[3];
            v.button(
                p,
                "새 버전이 나오면 알려 주기",
                UPDATES,
                BS_AUTOCHECKBOX,
                [17, 9, 550, 32],
            )?;
            v.label(
                p,
                "하루 한 번 GitHub 에 최신 버전 번호만 물어봅니다. 음성이나 받아쓴 글은 보내지 않습니다.",
                [17, 49, 664, 50],
            )?;
            v.label(
                p,
                &format!("지금 버전                    {VERSION}"),
                [17, 104, 664, 28],
            )?;
            v.label(p, "새 버전", [17, 147, 145, 28])?;
            v.last = m.update_text();
            let height = v.label(p, &v.last.clone(), [172, 147, 500, 67])?;
            v.status = v.layout.last().unwrap().0;
            let y = 147 + height + 12;
            for (i, text) in ["지금 확인", "업데이트", "바뀐 점 보기"].iter().enumerate()
            {
                let b = v.button(
                    p,
                    text,
                    120 + i as u16,
                    0,
                    [172 + 146 * i as i32, y, 133, 32],
                )?;
                EnableWindow(b, m.update_buttons(true)[i] as _);
            }
            v.label(p, &m.update_hint(), [17, y + 45, 664, 55])?;
            v.hint = v.layout.last().unwrap().0;
            v.label(hwnd, &m.footer(), [16, 416, 593, 32])?;
            v.footer = v.layout.last().unwrap().0;
            v.button(hwnd, "닫기", CLOSE, 0, [613, 408, 113, 34])?;
            v.select(m.tab);
            v.sync(m, u64::MAX);
            if hidden {
                for id in SIZE..=DEVICE {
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
                let caption = "지금 키를 누르세요…";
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
            ensure!(!c.is_null(), "컨트롤 생성 오류 {class}");
            self.layout.push((c, b, id == 0));
            let font = if id == 0 { &self.note } else { &self.font };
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
    fn label(&mut self, p: HWND, s: &str, b: [i32; 4]) -> Result<i32> {
        let c = self.child(p, "STATIC", s, SS_NOPREFIX, 0, b)?;
        Ok(
            (extent(c, &self.note, s, b[2] * self.dpi / 96, true).bottom * 96 + self.dpi - 1)
                / self.dpi,
        )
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
    pub fn select(&self, i: usize) {
        unsafe {
            SendMessageW(self.tabs, TCM_SETCURSEL, i, 0);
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
    fn reflow(&mut self) {
        unsafe {
            let dpi = self.dpi;
            let px = |n: i32| n * dpi / 96;
            let height = ((extent(self.status, &self.note, &self.last, px(500), true).bottom * 96
                + dpi
                - 1)
                / dpi)
                .min(67);
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            for &(h, b, note) in &self.layout {
                let [x, mut y, w, height_px] = b.map(px);
                let id = GetDlgCtrlID(h);
                if (120..=122).contains(&id) || h == self.hint {
                    y = px(147 + height + if h == self.hint { 57 } else { 12 });
                }
                if GetParent(h) == self.win.0 {
                    y -= self.scroll;
                }
                SendMessageW(
                    h,
                    WM_SETFONT,
                    if note { self.note.0 } else { self.font.0 } as usize,
                    1,
                );
                SetWindowPos(h, null_mut(), x, y, w, height_px, flags);
                if (SIZE..=DEVICE).contains(&(id as u16)) {
                    SendMessageW(h, CB_SETDROPPEDWIDTH, px(620) as _, 0);
                }
            }
            SendMessageW(self.tabs, TCM_SETPADDING, 0, (px(14) | (px(7) << 16)) as _);
            SendMessageW(
                self.tabs,
                TCM_SETITEMSIZE,
                0,
                (px(150) | (px(34) << 16)) as _,
            );
            InvalidateRect(self.win.0, null(), 1);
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
                right: 740 * dpi / 96,
                bottom: 458 * dpi / 96,
                ..Default::default()
            };
            AdjustWindowRectExForDpi(&mut bounds, STYLE, 0, 0, dpi as _);
            let height = bounds.bottom - bounds.top;
            let area = info.rcWork;
            self.limit = (height - (area.bottom - area.top)).max(0);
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
            let fonts = (Font::new(10, dpi)?, Font::new(9, dpi)?);
            let old = (
                std::mem::replace(&mut self.font, fonts.0),
                std::mem::replace(&mut self.note, fonts.1),
            );
            self.dpi = dpi;
            self.reflow();
            drop(old);
            Ok(())
        }
    }
    pub fn follow_focus(&mut self) {
        if self.limit == 0 {
            return;
        }
        unsafe {
            let f = windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus();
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
    pub fn task_matches(&self, label: &str) -> bool {
        let mut text = [0; 96];
        let n = unsafe { GetWindowTextW(self.controls[&123], text.as_mut_ptr(), 96) };
        String::from_utf16_lossy(&text[..n as usize]) == label
    }
    pub fn sync(&mut self, m: &SettingsModel, now: u64) {
        unsafe {
            for id in SIZE..=DEVICE {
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
                let enabled = (!m.loading
                    || id == CLOSE
                    || (m.recovering && matches!(id, SIZE | DEVICE | 123)))
                    && (id != DEVICE || m.values.model_size == crate::config::ModelSize::Standard)
                    && (id != SIZE
                        || (!m.explicit_model && !m.preparing && m.restarting.is_none()))
                    && (id != DEVICE || (m.selection.is_none() && !m.preparing));
                if focus == h && (!enabled || (id == 123 && m.gpu_task.is_empty())) {
                    SetFocus(self.tabs);
                }
                EnableWindow(h, enabled as _);
            }
            let task = self.controls[&123];
            if !self.task_matches(&m.gpu_task) {
                SetWindowTextW(task, wide(&m.gpu_task).as_ptr());
                ShowWindow(
                    task,
                    if m.gpu_task.is_empty() {
                        SW_HIDE
                    } else {
                        SW_SHOWNOACTIVATE
                    },
                );
            }
            for (i, on) in m.update_buttons(true).into_iter().enumerate() {
                let h = self.controls[&(120 + i as u16)];
                if focus == h && (!on || m.loading) {
                    SetFocus(self.tabs);
                }
                EnableWindow(h, (on && !m.loading) as _);
            }
            let footer = m.footer();
            if footer != self.last_footer {
                SetWindowTextW(self.footer, wide(&footer).as_ptr());
                self.last_footer = footer;
            }
            let status = m.update_text();
            if status != self.last {
                SetWindowTextW(self.status, wide(&status).as_ptr());
                self.last = status;
                SetWindowTextW(self.hint, wide(&m.update_hint()).as_ptr());
                self.reflow();
            }
            for id in [CAP_HOLD, CAP_TOGGLE] {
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
