//! Developer-only. WM_PRINT draws our hidden HWND into a private memory DC.
use super::*;
use std::{fs, thread::sleep, time::Duration};
use windows_sys::Win32::System::Threading::*;

fn handles() -> [u32; 2] {
    unsafe {
        [
            GetGuiResources(GetCurrentProcess(), 0),
            GetGuiResources(GetCurrentProcess(), 1),
        ]
    }
}
pub(super) fn shot(h: HWND, path: &Path) -> Result<()> {
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(h, &mut r);
        r.right -= r.left;
        r.bottom -= r.top;
        let (w, height) = (r.right, r.bottom);
        let src = GetDC(h);
        let dc = CreateCompatibleDC(src);
        ReleaseDC(h, src);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: 40,
                biWidth: w,
                biHeight: height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        ensure!(!bmp.is_null());
        let old = SelectObject(dc, bmp);
        SendMessageW(
            h,
            WM_PRINT,
            dc as _,
            (PRF_NONCLIENT | PRF_CLIENT | PRF_CHILDREN | PRF_ERASEBKGND) as _,
        );
        GdiFlush();
        let n = (w * height * 4) as usize;
        let mut bytes = b"BM".to_vec();
        bytes.extend(((54 + n) as u32).to_le_bytes());
        bytes.extend([0; 4]);
        bytes.extend(54u32.to_le_bytes());
        bytes.extend(std::slice::from_raw_parts(
            (&info.bmiHeader as *const BITMAPINFOHEADER).cast::<u8>(),
            40,
        ));
        bytes.extend(std::slice::from_raw_parts(bits.cast::<u8>(), n));
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        ensure!(bytes[54..].iter().any(|&x| x != 0));
        fs::write(path, bytes)?;
        Ok(())
    }
}
fn windows() -> usize {
    unsafe extern "system" fn count(h: HWND, l: isize) -> i32 {
        unsafe {
            let mut text = [0; 80];
            let n = GetWindowTextW(h, text.as_mut_ptr(), 80);
            if String::from_utf16_lossy(&text[..n as usize]) == crate::text::soritype_settings() {
                *(l as *mut usize) += 1;
            }
            1
        }
    }
    let mut n = 0usize;
    unsafe {
        EnumThreadWindows(GetCurrentThreadId(), Some(count), &mut n as *mut _ as _);
    }
    n
}
// Read the native rectangles, including the collapsed height of each combo.
fn check_page(v: &view::View, i: usize) -> Result<()> {
    unsafe {
        let page = v.pages[i];
        let mut client = RECT::default();
        GetClientRect(page, &mut client);
        let mut long_mic = None;
        let mut seen: Vec<(RECT, String)> = Vec::new();
        let mut child = GetWindow(page, GW_CHILD);
        while !child.is_null() {
            let h = child;
            child = GetWindow(child, GW_HWNDNEXT);
            if GetWindowLongW(h, GWL_STYLE) as u32 & WS_VISIBLE == 0 {
                continue;
            }
            let mut r = RECT::default();
            GetWindowRect(h, &mut r);
            MapWindowPoints(null_mut(), page, (&mut r as *mut RECT).cast(), 2);
            let mut buf = vec![0; GetWindowTextLengthW(h) as usize + 1];
            let n = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as _);
            let name = String::from_utf16_lossy(&buf[..n as usize]);
            ensure!(
                r.bottom <= client.bottom
                    && r.right <= client.right
                    && v.cards(i).iter().any(|c| r.left > c.left
                        && r.top > c.top
                        && r.right < c.right
                        && r.bottom < c.bottom),
                "{} tab {i} outside card {name} {}..{}",
                v.dpi,
                r.top,
                r.bottom
            );
            for (other, text) in &seen {
                ensure!(
                    IntersectRect(&mut RECT::default(), other, &r) == 0,
                    "{} tab {i}: {text} overlaps {name}",
                    v.dpi
                );
            }
            let id = GetDlgCtrlID(h) as u16;
            if (MT_TO..=DEVICE).contains(&id) || id == DICT || id == PASTE {
                ensure!(
                    GetDlgCtrlID(GetWindow(h, GW_HWNDPREV)) == 0,
                    "missing label before {id}"
                );
            }
            let font = std::mem::ManuallyDrop::new(Font(SendMessageW(h, WM_GETFONT, 0, 0) as _));
            let width = r.right - r.left - if id == 0 { 0 } else { 24 * v.dpi / 96 };
            let size = extent(h, &font, &name, width, id == 0);
            if id == MIC && size.right > width {
                long_mic = Some(name.clone());
            }
            ensure!(
                (size.right <= width || id == MIC) && size.bottom <= r.bottom - r.top,
                "{} clipped {name} {}x{} in {width}x{}",
                v.dpi,
                size.right,
                size.bottom,
                r.bottom - r.top
            );
            seen.push((r, name));
        }
        if let Some(name) = long_mic {
            ensure!(
                seen.iter()
                    .filter(|(_, text)| text.replace('\n', " ") == name)
                    .count()
                    == 2,
                "missing full mic label"
            );
        }
    }
    Ok(())
}
fn cycle(dpi: i32, out: Option<&Path>) -> Result<()> {
    let mut m = SettingsModel::default();
    if !crate::text::ko() {
        m.values.language = crate::language::Language::parse("en").unwrap();
    }
    m.show(None);
    let mut v = view::View::create(&m, dpi, true)?;
    let hwnd = v.win.0;
    unsafe {
        ensure!(IsWindowVisible(hwnd) == 0);
        let opened = windows();
        ensure!(opened == 1);
        ensure!(GetClassLongPtrW(hwnd, GCLP_HICON) != 0, "icon");
        let mut bounds = RECT::default();
        GetWindowRect(hwnd, &mut bounds);
        ensure!(
            (bounds.bottom - bounds.top) * 96 <= 560 * dpi
                && (bounds.right - bounds.left) * 96 <= 1000 * dpi
        );
        ensure!(v.clipped.is_empty(), "dpi {dpi} clipped {:?}", v.clipped);
        ensure!(SendMessageW(v.tabs, TCM_GETITEMCOUNT, 0, 0) == 6);
        ensure!(SendMessageW(v.controls[&LANGUAGE], CB_GETCOUNT, 0, 0) == 14);
        ensure!(SendMessageW(v.controls[&MT_TO], CB_GETCOUNT, 0, 0) == 14);
        ensure!(
            SendMessageW(v.controls[&SIZE], CB_GETCOUNT, 0, 0)
                == if crate::text::ko() { 3 } else { 2 }
        );
        for id in (SIZE..=DEVICE).chain([SWITCH, MT]) {
            ensure!(
                SendMessageW(v.controls[&id], CB_GETCURSEL, 0, 0) == 0,
                "combo {id}"
            );
        }
        SetWindowPos(
            hwnd,
            null_mut(),
            -16000,
            -16000,
            0,
            0,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOSIZE | SWP_NOZORDER,
        );
        SendMessageW(hwnd, WM_SYSCOLORCHANGE, 0, 0);
        let dc = GetDC(hwnd);
        let button = SendMessageW(hwnd, WM_CTLCOLORBTN, dc as _, v.controls[&CLOSE] as _);
        let label = GetWindow(v.controls[&HOLD], GW_HWNDPREV);
        let paper = SendMessageW(v.pages[0], WM_CTLCOLORSTATIC, dc as _, label as _);
        ReleaseDC(hwnd, dc);
        ensure!(button != 0 && paper != 0);
        for i in 0..6 {
            v.select(i);
            RedrawWindow(
                hwnd,
                null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW,
            );
            ensure!(SendMessageW(v.tabs, TCM_GETCURSEL, 0, 0) == i as isize);
            check_page(&v, i)?;
            if let Some(out) = out {
                shot(hwnd, &out.join(format!("settings-{dpi}-{i}.bmp")))?;
                if i == 5 && dpi == 96 && crate::text::ko() {
                    m.translation = Translation::Ready;
                    m.translator_place = Some(crate::translate::Place::LowMemory);
                    v.sync(&m, u64::MAX);
                    check_page(&v, i)?;
                    shot(hwnd, &out.join("translation-ready.bmp"))?;
                    m.translation = Translation::Missing;
                    v.sync(&m, u64::MAX);
                }
            }
        }
        let mut key = MSG {
            message: WM_KEYDOWN,
            wParam: 9,
            ..Default::default()
        };
        for target in [v.tabs, hwnd] {
            key.hwnd = target;
            key.wParam = 9;
            m.tab = 0;
            v.select(0);
            for (shift, expected) in [(true, 5), (false, 0), (false, 1)] {
                ensure!(v.shortcut(&mut m, &key, true, shift, Default::default()));
                ensure!(SendMessageW(v.tabs, TCM_GETCURSEL, 0, 0) == expected);
            }
            key.wParam = 27;
            ensure!(v.shortcut(&mut m, &key, false, false, Default::default()));
            ensure!(PeekMessageW(&mut MSG::default(), hwnd, WM_CLOSE, WM_CLOSE, PM_REMOVE) != 0);
        }
        m.capture = Some(true);
        ensure!(!v.shortcut(&mut m, &key, false, false, Default::default()));
        m.capture = None;
        v.select(4);
        m.select_size(ModelSize::Light, "");
        v.sync(&m, 700);
        ensure!(SendMessageW(v.controls[&SIZE], CB_GETCURSEL, 0, 0) == ModelSize::Light as isize);
        ensure!(v.task_matches(&crate::text::apply(crate::text::light())));
        check_page(&v, 4)?;
        if let Some(dir) = out {
            shot(hwnd, &dir.join(format!("task-{dpi}.bmp")))?;
        }
        v.select(2);
        let long = crate::text::conference_room_digital_microphone_array_usb().repeat(4);
        m.mics = vec![(0, long.clone())];
        m.values.mic = Some(long);
        v.sync(&m, 750);
        check_page(&v, 2)?;
        if let Some(dir) = out {
            shot(hwnd, &dir.join(format!("mic-{dpi}.bmp")))?;
        }
        let mut before = RECT::default();
        GetWindowRect(v.tabs, &mut before);
        let mut viewport = RECT::default();
        GetClientRect(hwnd, &mut viewport);
        for tab in [3, 0, 1] {
            v.select(2);
            v.scroll(3);
            ensure!(GetScrollPos(hwnd, SB_VERT) > 0);
            v.select(tab);
            let mut after = RECT::default();
            GetWindowRect(v.tabs, &mut after);
            ensure!(before.left == after.left, "tab moved");
            MapWindowPoints(null_mut(), hwnd, (&mut after as *mut RECT).cast(), 2);
            ensure!(
                after.top >= 0 && GetScrollPos(hwnd, SB_VERT) == 0,
                "tab clipped"
            );
            let mut close = RECT::default();
            GetWindowRect(v.controls[&CLOSE], &mut close);
            MapWindowPoints(null_mut(), hwnd, (&mut close as *mut RECT).cast(), 2);
            let margin = viewport.bottom - close.bottom;
            ensure!((0..=16 * dpi / 96).contains(&margin), "footer gap {margin}");
        }
        v.select(2);
        let mut range = 0;
        let mut min = 0;
        GetScrollRange(hwnd, SB_VERT, &mut min, &mut range);
        ensure!(range > 0 && GetScrollPos(hwnd, SB_VERT) == 0);
        v.follow_focus(v.controls[&CLOSE]);
        ensure!(GetScrollPos(hwnd, SB_VERT) > 0, "focus did not scroll");
        let mut close = RECT::default();
        let mut viewport = RECT::default();
        GetWindowRect(v.controls[&CLOSE], &mut close);
        MapWindowPoints(null_mut(), hwnd, (&mut close as *mut RECT).cast(), 2);
        GetClientRect(hwnd, &mut viewport);
        ensure!(
            close.bottom <= viewport.bottom && close.top >= 0,
            "close unreachable"
        );
        if let Some(dir) = out {
            v.scroll(3);
            shot(hwnd, &dir.join(format!("mic-bottom-{dpi}.bmp")))?;
        }
        v.scroll(2);
        m.mics.clear();
        m.values.mic = None;
        ensure!(m.discard_selection(""));
        m.update = UpdateState::Failed(
            crate::text::check_your_network_connection_and_try()
                .repeat(7)
                .as_str()
                .into(),
        );
        v.sync(&m, 800);
        v.select(3);
        check_page(&v, 3)?;
        if let Some(dir) = out {
            shot(hwnd, &dir.join(format!("error-{dpi}.bmp")))?;
        }
        m.update = UpdateState::Failed("abc0123".repeat(48).as_str().into());
        v.sync(&m, 820);
        check_page(&v, 3)?;
        m.update = UpdateState::Idle(0.);
        v.sync(&m, 850);
        v.force_contrast(true);
        for i in 0..6 {
            v.select(i);
            check_page(&v, i)?;
            if dpi == 96
                && let Some(dir) = out
            {
                shot(hwnd, &dir.join(format!("contrast-{i}.bmp")))?;
            }
        }
        v.force_contrast(false);
        if dpi == 96
            && let Some(dir) = out
        {
            for d in [96, 192, 120] {
                v.rescale(d, bounds)?;
                for i in 0..6 {
                    v.select(i);
                    check_page(&v, i)?;
                }
                shot(hwnd, &dir.join(format!("move-{d}.bmp")))?;
            }
            v.rescale(dpi, bounds)?;
        }
        SetWindowPos(
            hwnd,
            null_mut(),
            -16000,
            -16000,
            0,
            0,
            SWP_NOACTIVATE | SWP_HIDEWINDOW | SWP_NOSIZE | SWP_NOZORDER,
        );
        v.select(0);
        ensure!(
            GetNextDlgTabItem(hwnd, v.tabs, 0) == v.controls[&HOLD],
            "Tab navigation"
        );
        // Direct message to this hidden tab only, never SendInput or SetFocus.
        SendMessageW(v.tabs, WM_KEYDOWN, 0x27, 0);
        ensure!(SendMessageW(v.tabs, TCM_GETCURSEL, 0, 0) == 1, "arrow");
        m.values.clean = false;
        m.values.typing = true;
        m.values.mic = Some(crate::text::offline().into());
        m.capture = Some(true);
        v.sync(&m, 900);
        ensure!(SendMessageW(v.controls[&CLEAN], BM_GETCHECK, 0, 0) == 0);
        ensure!(SendMessageW(v.controls[&TYPE], BM_GETCHECK, 0, 0) == 1);
        ensure!(SendMessageW(v.controls[&MIC], CB_GETCURSEL, 0, 0) == 1);
        for (tab, ids) in [
            vec![
                HOLD, CAP_HOLD, TOGGLE, CAP_TOGGLE, SWITCH, CAP_SWITCH, KEYBOARD, CLOSE,
            ],
            vec![LANGUAGE, CLEAN, SPACE, TYPE, DICT, CLOSE],
            vec![MIC, AUTO, 128, CLOSE],
            vec![UPDATES, 120, CLOSE],
            vec![SIZE, DEVICE, 124, 125, 126, CLOSE],
            vec![DOWNLOAD_MT, TERMS, CLOSE],
        ]
        .iter()
        .enumerate()
        {
            v.select(tab);
            let mut current = v.tabs;
            for id in ids {
                let prev = current;
                current = GetNextDlgTabItem(hwnd, current, 0);
                ensure!(
                    GetNextDlgTabItem(hwnd, current, 1) == prev,
                    "reverse tab {tab} {id}"
                );
                ensure!(
                    current == v.controls[id],
                    "tab {tab} expected {id} got {}",
                    GetDlgCtrlID(current)
                );
            }
        }
        // Arrow/wheel changes only stage the choice until the separate Apply button.
        for size in [
            crate::config::ModelSize::Light,
            crate::config::ModelSize::Tiny,
        ]
        .into_iter()
        .take(if crate::text::ko() { 2 } else { 1 })
        {
            m.select_size(size, "");
            v.sync(&m, 920);
            if size == ModelSize::Tiny {
                v.select(1);
                check_page(&v, 1)?;
                v.force_contrast(true);
                check_page(&v, 1)?;
                if dpi == 96
                    && let Some(dir) = out
                {
                    shot(hwnd, &dir.join("tiny-language-contrast.bmp"))?;
                }
                v.force_contrast(false);
                v.select(4);
            }
            ensure!(
                m.values.model_size == crate::config::ModelSize::Standard && !m.gpu_task.is_empty()
            );
            ensure!(SendMessageW(v.controls[&SIZE], CB_GETCURSEL, 0, 0) == size as isize);
        }
        m.preparing = true;
        v.sync(&m, 930);
        ensure!(
            windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(v.controls[&SIZE])
                == 0
        );
        ensure!(
            SendMessageW(v.controls[&SIZE], CB_GETCURSEL, 0, 0)
                == if crate::text::ko() { 2 } else { 1 }
        );
        ensure!(!m.discard_selection("ready"));
        m.preparing = false;
        m.restarting = Some(false);
        ensure!(!m.discard_selection("ready"));
        m.restarting = None;
        ensure!(m.discard_selection("ready"));
        ensure!(m.selection.is_none() && m.gpu_task == "ready");
        v.sync(&m, 940);
        ensure!(SendMessageW(v.controls[&SIZE], CB_GETCURSEL, 0, 0) == 0);
        for size in [
            crate::config::ModelSize::Light,
            crate::config::ModelSize::Tiny,
        ]
        .into_iter()
        .take(if crate::text::ko() { 2 } else { 1 })
        {
            m.values.model_size = size;
            v.sync(&m, 950);
            if size == ModelSize::Tiny {
                ensure!(
                    windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(
                        v.controls[&LANGUAGE]
                    ) == 0
                );
                ensure!(m.change(LANGUAGE, 1, 951).is_none());
                ensure!(SendMessageW(v.controls[&LANGUAGE], CB_GETCURSEL, 0, 0) == 0);
                v.select(1);
                check_page(&v, 1)?;
                if dpi == 144
                    && let Some(dir) = out
                {
                    shot(hwnd, &dir.join("tiny-language.bmp"))?;
                } else if let Some(dir) = out {
                    shot(hwnd, &dir.join(format!("tiny-language-{dpi}.bmp")))?;
                }
                v.select(4);
            }
            ensure!(SendMessageW(v.controls[&SIZE], CB_GETCURSEL, 0, 0) == size as isize);
            ensure!(SendMessageW(v.controls[&DEVICE], CB_GETCOUNT, 0, 0) == 1);
        }
        m.version = Some("2.0".into());
        m.update = UpdateState::Available(Some(crate::text::retry().into()));
        v.sync(&m, 1000);
        v.rescale(if dpi == 96 { 144 } else { 96 }, bounds)?;
        ensure!(hwnd == v.win.0 && IsWindowVisible(hwnd) == 0 && GetDpiForWindow(hwnd) > 0);
        if dpi == 144
            && let Some(dir) = out
        {
            v.rescale(144, bounds)?;
            SetWindowPos(
                hwnd,
                null_mut(),
                -16000,
                -16000,
                0,
                0,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOSIZE | SWP_NOZORDER,
            );
            v.select(4);
            m.values.model_size = crate::config::ModelSize::Standard;
            m.entries.push(crate::catalog::Entry {
                id: "m1".into(),
                name: crate::text::lecture_v().into(),
                source: "example/lecture @ v2".into(),
                language: Default::default(),
            });
            m.values.custom_model = Some("m1".into());
            m.gpu_task.clear();
            m.gpu = true;
            v.sync(&m, 1200);
            check_page(&v, 4)?;
            ensure!(
                SendMessageW(v.controls[&SIZE], CB_GETCURSEL, 0, 0)
                    == if crate::text::ko() { 3 } else { 2 }
            );
            ensure!(SendMessageW(v.controls[&DEVICE], CB_GETCURSEL, 0, 0) == 1); // running GPU
            shot(hwnd, &dir.join("model-1080p-150.bmp"))?;
            for code in ["vi", "pt"] {
                m.entries[0].language = crate::language::Language::parse(code);
                m.entries[0].source = "example/soritype-personal-voice-long-repository @ abcdef0123456789abcdef0123456789abcdef01".into();
                v.sync(&m, 1200);
                for scale in [96, 120, 144, 192] {
                    v.rescale(scale, bounds)?;
                    check_page(&v, 4)?;
                    shot(hwnd, &dir.join(format!("model-{code}-{scale}.bmp")))?;
                }
            }
            m.entries[0].language = None;
            m.entries[0].source = "example/lecture @ v2".into();
            v.rescale(144, bounds)?;
            m.restarting = Some(true);
            v.sync(&m, 1201);
            ensure!(GetWindowLongW(v.controls[&DEVICE], GWL_STYLE) as u32 & WS_DISABLED != 0);
            m.restarting = None;
            v.sync(&m, 1202);
            let remove = v.controls[&127];
            ensure!(GetWindowLongW(remove, GWL_STYLE) as u32 & WS_DISABLED != 0);
            ensure!(!m.diagnostic_text().contains("lecture"));
            for state in ["folder", "download", "progress", "failed", "selected"] {
                match state {
                    "folder" => m.entries[0].source = "Local model".into(),
                    "download" => {
                        m.selected_id = None;
                        m.select_size(ModelSize::Standard, "");
                        m.offered_gpu = Some(true);
                        m.gpu_task = super::provision::offer_for(
                            crate::runtime::Device::Cuda,
                            ModelSize::Standard,
                            false,
                        );
                    }
                    "progress" => {
                        m.preparing = true;
                        m.gpu_task = crate::text::downloading_gpu_int_cancel().into();
                    }
                    "failed" => {
                        m.preparing = false;
                        m.discard_selection("");
                        m.import_test_failed = true;
                    }
                    _ => {
                        m.import_test_failed = false;
                        m.values.custom_model = None;
                        m.selected_id = Some("m1".into());
                        m.select_size(ModelSize::Standard, "");
                    }
                }
                v.sync(&m, 1300);
                check_page(&v, 4)?;
                ensure!(
                    (GetWindowLongW(remove, GWL_STYLE) as u32 & WS_DISABLED == 0)
                        == (state == "selected")
                );
                shot(hwnd, &dir.join(format!("model-{state}.bmp")))?;
            }
            m.values.custom_model = Some("m1".into());
            m.entries[0].source = "example/lecture @ v2".into();
            m.discard_selection("");
            v.sync(&m, 1400);
            let mut rect = RECT::default();
            GetWindowRect(hwnd, &mut rect);
            SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                rect.right - rect.left,
                708,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE,
            );
            v.resized_fixture();
            v.select(1);
            shot(hwnd, &dir.join("dictation-768p-150.bmp"))?;
            v.scroll(3);
            shot(hwnd, &dir.join("dictation-768p-150-bottom.bmp"))?;
            if crate::text::ko() {
                m.select_size(ModelSize::Tiny, "");
                v.sync(&m, 1500);
                v.scroll(2);
                ensure!(GetScrollPos(hwnd, SB_VERT) == 0);
                check_page(&v, 1)?;
                shot(hwnd, &dir.join("tiny-language-768p.bmp"))?;
                v.scroll(3);
                ensure!(GetScrollPos(hwnd, SB_VERT) > 0);
                shot(hwnd, &dir.join("tiny-language-768p-bottom.bmp"))?;
                m.discard_selection("");
                v.sync(&m, 1600);
                check_page(&v, 1)?;
            }
            v.select(4);
            v.scroll(2);
            shot(hwnd, &dir.join("model-768p-150.bmp"))?;
            v.scroll(3);
            ensure!(GetScrollPos(hwnd, SB_VERT) > 0);
            shot(hwnd, &dir.join("model-768p-150-bottom.bmp"))?;
        }
        let timers = [KillTimer(hwnd, 1), KillTimer(hwnd, 1)];
        ensure!(timers[0] != 0 && timers[1] == 0);
        drop(v);
        let closed = windows();
        ensure!(closed == 0 && IsWindow(hwnd) == 0);
        if out.is_some() {
            println!("dpi={dpi} clip=0 timer={timers:?} windows={opened}/{closed}");
        }
        let mut overlay = overlay::Overlay::new()?;
        let mut d = Display::default();
        d.listen(1., 0.04, Some(crate::text::left_ctrl_win().into()));
        overlay.draw(&d, true)?;
        let steady = handles();
        for i in 0..10 {
            d.listen(
                1. + i as f64 / 10.,
                0.04,
                Some(crate::text::left_ctrl_win().into()),
            );
            overlay.draw(&d, true)?;
        }
        ensure!(handles() == steady);
        ensure!(IsWindowVisible(overlay.win.0) == 0);
        if dpi == 96
            && let Some(dir) = out
        {
            shot(overlay.win.0, &dir.join("overlay.bmp"))?;
        }
        d.status("busy", "", 10);
        overlay.draw(&d, true)?;
        d.status("done", "", 40);
        overlay.draw(&d, true)?;
        let ex = GetWindowLongW(overlay.win.0, GWL_EXSTYLE) as u32;
        ensure!(ex & overlay::STYLE == overlay::STYLE);
    }
    Ok(())
}
pub fn capture_dir() -> std::path::PathBuf {
    std::env::var_os("SORITYPE_CAPTURE_DIR")
        .filter(|v| !v.is_empty())
        .map(Into::into)
        .unwrap_or_else(|| std::env::temp_dir().join("soritype-settings-win32"))
}
fn language_sample(dir: &Path) -> Result<()> {
    let font = Font::new(10, 144)?;
    let win = window("", WS_POPUP, WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, 420, 580)?;
    unsafe {
        for (i, lang) in crate::language::Language::choices(crate::text::ko())
            .into_iter()
            .enumerate()
        {
            let label = CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide(&lang.name(crate::text::ko())).as_ptr(),
                WS_VISIBLE | WS_CHILD | SS_NOPREFIX,
                0,
                i as i32 * 40,
                420,
                40,
                win.0,
                null_mut(),
                module(),
                null(),
            );
            ensure!(!label.is_null());
            SendMessageW(label, WM_SETFONT, font.0 as _, 0);
        }
    }
    shot(win.0, &dir.join("languages.bmp"))
}
pub fn verify() -> Result<()> {
    init()?;
    let out = capture_dir();
    fs::create_dir_all(&out)?;
    super::picker::verify(&out)?;
    let id = std::process::id();
    let name = format!(r"Local\soritype_test_{id}");
    let _one = crate::win::Instance::claim(&name)?.context("first")?;
    ensure!(crate::win::Instance::claim(&name)?.is_none());
    let h = window("", WS_POPUP, WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, 0, 0)?;
    let show = format!("{name}_show");
    let wait = instance::Wait::register(h.0, &show, &format!("{name}_ready"))?;
    ensure!(instance::signal(&show));
    let mut msg = MSG::default();
    let start = Instant::now();
    while unsafe { PeekMessageW(&mut msg, h.0, SHOW, SHOW, PM_REMOVE) } == 0 {
        ensure!(start.elapsed().as_secs() < 3);
        sleep(Duration::from_millis(5));
    }
    wait.mark()?;
    ensure!(unsafe { WaitForSingleObject(wait.ready.0, 0) } == WAIT_OBJECT_0);
    {
        let mut tray = tray::Tray::new(h.0, id)?;
        for i in [0, 1, 2] {
            tray.update(tray::Menu::default(), i, false)?;
        }
        ensure!(tray.registered);
        use windows_sys::Win32::UI::Shell::*;
        let data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as _,
            hWnd: h.0,
            uID: id,
            ..Default::default()
        };
        ensure!(unsafe { Shell_NotifyIconW(NIM_DELETE, &data) } != 0);
        tray.update(tray::Menu::default(), 0, false)?;
        ensure!(!tray.registered);
        tray.update(tray::Menu::default(), 0, true)?;
        ensure!(tray.registered);
    }
    {
        let mut recent = tray::Recent::default();
        for n in [0, 2] {
            for i in 0..n {
                recent.push(format!("{i}: R&D"))
            }
            let labels = recent.labels();
            let menu = tray::Menu::default();
            let m = tray::build(&menu, &recent);
            let at = menu
                .entries()
                .iter()
                .position(|x| x.0 == tray::RECENT_MENU)
                .context("recent")? as i32;
            unsafe {
                let sub = GetSubMenu(m, at);
                ensure!(!sub.is_null() && GetMenuItemCount(sub) == n);
                let state = GetMenuState(m, at as _, MF_BYPOSITION);
                ensure!((state & MF_GRAYED != 0) == (n == 0));
                for (i, (id, label)) in labels.iter().enumerate() {
                    let mut text = [0; 64];
                    let len =
                        GetMenuStringW(sub, i as _, text.as_mut_ptr(), 64, MF_BYPOSITION) as usize;
                    ensure!(GetMenuItemID(sub, i as _) == u32::from(*id));
                    ensure!(String::from_utf16_lossy(&text[..len]) == *label);
                }
                ensure!(GetMenuItemCount(m) as usize == menu.entries().len());
                DestroyMenu(m);
            }
        }
    }
    for code in ["ko", "en"] {
        let mut test = SettingsModel::default();
        let mut switch_view = view::View::create(&test, 144, true)?;
        test.values.language = crate::language::Language::parse(code).unwrap();
        let mut plan = super::provision::Plan::default();
        plan.label = crate::text::gpu_unavailable_retry().into();
        test.gpu_task = plan.label.clone();
        test.update = UpdateState::Failed(crate::update::state::UpdateError::new(
            anyhow::Error::new(crate::text::UpdateDetail::Package("9.0.0".into()))
                .context(crate::text::download_failed()),
            true,
        ));
        if code == "en" {
            test.selection = Some(ModelSize::Tiny);
            test.gpu_task = crate::text::apply("Tiny");
            plan.pending = Some(ModelSize::Tiny);
        }
        plan.switch_language(&mut test);
        ensure!(test.selection.is_none() && plan.pending.is_none());
        test.capture = Some(true);
        let mut display = Display::default();
        for language in [false, true] {
            test.capture_language = language;
            display.language_changed(&test, 0);
            ensure!(display.text == crate::text::press_one_or_two_keys_to());
        }
        test.capture_language = false;
        test.capture = None;
        ensure!(test.update_text().contains(&format!(
            "{}: {}",
            crate::text::download_failed(),
            crate::text::no_update_package_yet_for("9.0.0")
        )));
        test.update = UpdateState::Idle(1700000000.);
        ensure!(
            test.update_text()
                .contains(if code == "ko" { "월 " } else { "/" })
        );
        test.preparing = true;
        ensure!(test.change(LANGUAGE, 1, 0).is_none());
        test.preparing = false;
        test.restarting = Some(false);
        ensure!(test.change(LANGUAGE, 1, 0).is_none());
        ensure!(test.gpu_task == crate::text::gpu_unavailable_retry());
        ensure!(crate::text::ko() == (code == "ko"));
        ensure!(test.diagnostic_text().contains(code));
        test.restarting = None;
        test.tab = 1;
        switch_view = switch_view.rebuild(&test)?;
        ensure!(
            switch_view.dpi == 144
                && unsafe { SendMessageW(switch_view.controls[&LANGUAGE], CB_GETCURSEL, 0, 0) }
                    == 0
        );
        drop(switch_view);
        let out = if code == "ko" {
            out.clone()
        } else {
            out.join("en")
        };
        fs::create_dir_all(&out)?;
        language_sample(&out)?;
        if code == "en" {
            super::picker::verify(&out)?;
        }
        for dpi in [96, 120, 144, 192] {
            cycle(dpi, Some(&out))?;
        }
    }
    crate::text::set(Default::default());
    let before = handles();
    {
        let mut m = SettingsModel::default();
        let mut v = view::View::create(&m, 144, true)?;
        let mut plan = super::provision::Plan::default();
        for i in 0..20 {
            m.values.language =
                crate::language::Language::parse(if i % 2 == 0 { "en" } else { "ko" }).unwrap();
            plan.switch_language(&mut m);
            v = v.rebuild(&m)?;
        }
    }
    println!("20 switches GDI/USER {before:?} -> {:?}", handles());
    ensure!(before == handles());
    for _ in 0..20 {
        cycle(144, None)?;
    }
    let after = handles();
    println!("GDI/USER {before:?} -> {after:?}");
    ensure!(before == after);
    Ok(())
}
