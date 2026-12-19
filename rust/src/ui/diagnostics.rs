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
fn shot(h: HWND, path: &Path) -> Result<()> {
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
            if String::from_utf16_lossy(&text[..n as usize]) == "soritype 설정" {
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
fn cycle(dpi: i32, out: Option<&Path>) -> Result<()> {
    let mut m = SettingsModel::default();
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
        ensure!(SendMessageW(v.tabs, TCM_GETITEMCOUNT, 0, 0) == 4);
        for id in SIZE..=DEVICE {
            ensure!(
                SendMessageW(v.controls[&id], CB_GETCURSEL, 0, 0) == 0,
                "combo {id}"
            );
        }
        if out.is_some() {
            SetWindowPos(
                hwnd,
                null_mut(),
                -16000,
                -16000,
                0,
                0,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOSIZE | SWP_NOZORDER,
            );
        }
        for i in 0..4 {
            v.select(i);
            ensure!(SendMessageW(v.tabs, TCM_GETCURSEL, 0, 0) == i as isize);
            if let Some(out) = out {
                shot(hwnd, &out.join(format!("settings-{dpi}-{i}.bmp")))?
            }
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
        m.values.mic = Some("미연결".into());
        m.capture = Some(true);
        v.sync(&m, 900);
        ensure!(SendMessageW(v.controls[&CLEAN], BM_GETCHECK, 0, 0) == 0);
        ensure!(SendMessageW(v.controls[&TYPE], BM_GETCHECK, 0, 0) == 1);
        ensure!(SendMessageW(v.controls[&MIC], CB_GETCURSEL, 0, 0) == 1);
        for (tab, ids) in [
            vec![HOLD, CAP_HOLD, TOGGLE, CAP_TOGGLE, KEYBOARD, CLOSE],
            vec![CLEAN, SPACE, TYPE, DICT, CLOSE],
            vec![MIC, SIZE, DEVICE, AUTO, CLOSE],
            vec![UPDATES, 120, CLOSE],
        ]
        .iter()
        .enumerate()
        {
            v.select(tab);
            let mut current = v.tabs;
            for id in ids {
                current = GetNextDlgTabItem(hwnd, current, 0);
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
        ] {
            m.select_size(size, "");
            v.sync(&m, 920);
            ensure!(
                m.values.model_size == crate::config::ModelSize::Standard
                    && m.gpu_task.ends_with("적용")
            );
            ensure!(SendMessageW(v.controls[&SIZE], CB_GETCURSEL, 0, 0) == size as isize);
        }
        m.preparing = true;
        v.sync(&m, 930);
        ensure!(
            windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(v.controls[&SIZE])
                == 0
        );
        ensure!(SendMessageW(v.controls[&SIZE], CB_GETCURSEL, 0, 0) == 2);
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
        ] {
            m.values.model_size = size;
            v.sync(&m, 950);
            ensure!(SendMessageW(v.controls[&SIZE], CB_GETCURSEL, 0, 0) == size as isize);
            ensure!(SendMessageW(v.controls[&DEVICE], CB_GETCOUNT, 0, 0) == 1);
        }
        m.version = Some("2.0".into());
        m.update = UpdateState::Available(Some("재시도".into()));
        v.sync(&m, 1000);
        v.rescale(if dpi == 96 { 144 } else { 96 }, bounds)?;
        ensure!(hwnd == v.win.0 && IsWindowVisible(hwnd) == 0 && GetDpiForWindow(hwnd) > 0);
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
        d.listen(1., 0.04, Some("오른쪽 Ctrl + Win".into()));
        overlay.draw(&d, true)?;
        let steady = handles();
        for i in 0..10 {
            d.listen(1. + i as f64 / 10., 0.04, Some("오른쪽 Ctrl + Win".into()));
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
pub fn verify() -> Result<()> {
    init()?;
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.cache/review/rust-ui-r3");
    fs::create_dir_all(&out)?;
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
    for dpi in [96, 120, 144, 192] {
        cycle(dpi, Some(&out))?;
    }
    let before = handles();
    for _ in 0..20 {
        cycle(144, None)?;
    }
    let after = handles();
    println!("GDI/USER {before:?} -> {after:?}");
    ensure!(before == after);
    Ok(())
}
