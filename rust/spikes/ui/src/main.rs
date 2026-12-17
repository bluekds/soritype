use std::{
    mem::{size_of, zeroed},
    ptr::null_mut,
    time::Instant,
};
use windows_sys::Win32::{
    Graphics::Gdi::*,
    UI::{Controls::*, HiDpi::*, WindowsAndMessaging::*},
};

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn main() {
    let start = Instant::now();
    // Only print our hidden client area. Never read the desktop.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        InitCommonControls();
        let px = |v: i32| v * 144 / 96;
        let (width, height) = (px(688), px(350));
        let win = CreateWindowExW(
            WS_EX_NOACTIVATE,
            w("STATIC").as_ptr(),
            w("").as_ptr(),
            WS_POPUP,
            0,
            0,
            width,
            height,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
        );
        assert!(!win.is_null());
        let font = CreateFontW(
            -20,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            0,
            0,
            w("Malgun Gothic").as_ptr(),
        );
        assert!(!font.is_null());
        let child = |class: &str, label: &str, style: u32, x, y, a, b| {
            let h = CreateWindowExW(
                0,
                w(class).as_ptr(),
                w(label).as_ptr(),
                WS_VISIBLE | WS_CHILD | style,
                px(x),
                px(y),
                px(a),
                px(b),
                win,
                null_mut(),
                null_mut(),
                null_mut(),
            );
            assert!(!h.is_null());
            SendMessageW(h, WM_SETFONT, font as usize, 0);
            h
        };
        let tabs = child("SysTabControl32", "", 0, 14, 12, 660, 282);
        SendMessageW(
            tabs,
            TCM_SETPADDING,
            0,
            px(14) as isize + ((px(6) as isize) << 16),
        );
        for (i, title) in ["단축키", "받아쓴 글", "마이크·시작", "업데이트"]
            .iter()
            .enumerate()
        {
            let mut name = w(title);
            let mut item: TCITEMW = zeroed();
            item.mask = TCIF_TEXT;
            item.pszText = name.as_mut_ptr();
            assert_eq!(
                SendMessageW(tabs, TCM_INSERTITEMW, i, &item as *const _ as isize),
                i as isize
            );
        }
        SendMessageW(tabs, TCM_SETCURSEL, 1, 0);
        assert_eq!(SendMessageW(tabs, TCM_GETCURSEL, 0, 0), 1);
        for (y, title, note) in [
            (
                62,
                "군말·반복 지우기",
                "“어어”, “음음” 같은 군말과 “그 그”처럼 더듬은 말을 지웁니다.",
            ),
            (
                128,
                "끝에 띄어쓰기 붙이기",
                "이어 받아쓴 글과 붙지 않도록 문장 끝에 빈칸을 하나 넣습니다.",
            ),
        ] {
            let h = child("BUTTON", title, BS_AUTOCHECKBOX as _, 36, y, 360, 24);
            SendMessageW(h, BM_SETCHECK, 1, 0);
            child("STATIC", note, 0, 56, y + 28, 590, 24);
        }
        child("STATIC", "넣는 방식", 0, 36, 202, 108, 24);
        let h = child(
            "BUTTON",
            "붙여넣기 (빠름)",
            BS_AUTORADIOBUTTON as _,
            162,
            200,
            162,
            24,
        );
        SendMessageW(h, BM_SETCHECK, 1, 0);
        child(
            "BUTTON",
            "글자 입력 (클립보드 안 씀)",
            BS_AUTORADIOBUTTON as _,
            344,
            200,
            280,
            24,
        );
        child("STATIC", "바꾸기 사전", 0, 36, 250, 108, 24);
        child("BUTTON", "열기", 0, 162, 244, 94, 30);
        child(
            "STATIC",
            "바꾼 설정은 바로 적용되고 저장됩니다.",
            0,
            18,
            312,
            448,
            24,
        );
        child("BUTTON", "닫기", 0, 578, 306, 96, 32);
        let dc = CreateCompatibleDC(null_mut());
        let mut bi: BITMAPINFO = zeroed();
        bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
        bi.bmiHeader.biWidth = width;
        bi.bmiHeader.biHeight = -height;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut ptr = null_mut();
        let bm = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
        assert!(!bm.is_null());
        let old = SelectObject(dc, bm);
        SendMessageW(
            win,
            WM_PRINT,
            dc as usize,
            (PRF_CLIENT | PRF_CHILDREN | PRF_ERASEBKGND) as _,
        );
        GdiFlush();
        let bytes = std::slice::from_raw_parts(ptr.cast::<u8>(), (width * height * 4) as usize);
        let rgb: Vec<_> = bytes
            .chunks_exact(4)
            .flat_map(|p| [p[2], p[1], p[0]])
            .collect();
        let file = std::fs::File::create(concat!(env!("CARGO_MANIFEST_DIR"), "/settings-150.png"))
            .unwrap();
        let mut enc = png::Encoder::new(file, width as _, height as _);
        enc.set_color(png::ColorType::Rgb);
        enc.write_header().unwrap().write_image_data(&rgb).unwrap();
        println!(
            "monitor {} layout 144 dpi {width}x{height} {:?}",
            GetDpiForWindow(win),
            start.elapsed()
        );
        SelectObject(dc, old);
        DeleteObject(bm);
        DeleteDC(dc);
        DestroyWindow(win);
        DeleteObject(font);
    }
}
