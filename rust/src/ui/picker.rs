//! Native file pickers and a modal dialog in dialog units (system font, tab order and Esc).
use super::import::{InputModel, Request};
use super::*;
use crate::update::models::Private;
use std::{env, fs, os::windows::ffi::OsStringExt, path::PathBuf};
use windows_sys::Win32::{
    System::Com::*,
    UI::Shell::{Common::COMDLG_FILTERSPEC, *},
};

fn login() -> Option<String> {
    fn clean(s: String) -> Option<String> {
        let t = s.trim();
        (!t.is_empty() && t.len() <= 1024 && !t.contains(char::is_whitespace)).then(|| t.to_owned())
    }
    if let Some(t) = env::var("HF_TOKEN").ok().and_then(clean) {
        return Some(t);
    }
    let path = |k| env::var_os(k).filter(|s| !s.is_empty()).map(PathBuf::from);
    [
        path("HF_TOKEN_PATH"),
        path("HF_HOME").map(|p| p.join("token")),
        path("USERPROFILE").map(|p| p.join(".cache/huggingface/token")),
    ]
    .into_iter()
    .flatten()
    .find_map(|p| {
        if !p.is_file() || p.metadata().ok()?.len() > 4096 {
            return None;
        }
        clean(fs::read_to_string(p).ok()?)
    })
}
// IFileOpenDialog inherits IModalWindow and IFileDialog. Keep unused vtable
// slots pointer-sized on both x64 and ARM64 (windows-sys exposes only CLSIDs).
type Ptr = *mut std::ffi::c_void;
#[repr(C)]
struct DialogTable {
    unknown: [usize; 3],
    show: unsafe extern "system" fn(Ptr, HWND) -> i32,
    filters: unsafe extern "system" fn(Ptr, u32, *const COMDLG_FILTERSPEC) -> i32,
    skip: [usize; 4],
    options: unsafe extern "system" fn(Ptr, u32) -> i32,
    skip2: [usize; 10],
    result: unsafe extern "system" fn(Ptr, *mut Ptr) -> i32,
}
#[repr(C)]
struct ItemTable {
    skip: [usize; 5],
    name: unsafe extern "system" fn(Ptr, i32, *mut *mut u16) -> i32,
}
struct ComObject(Ptr);
impl Drop for ComObject {
    fn drop(&mut self) {
        unsafe {
            let table = *(self.0 as *const *const unsafe extern "system" fn(Ptr) -> u32);
            (*table.add(2))(self.0);
        }
    }
}
fn choose(h: HWND, folder: bool) -> Result<Option<PathBuf>> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    unsafe {
        ensure!(
            CoInitializeEx(null(), COINIT_APARTMENTTHREADED as _) >= 0,
            crate::text::cannot_initialize_file_picker()
        );
        let _apt = Apartment;
        let iid = windows_sys::core::GUID::from_u128(0xd57c7288_d4ad_4768_be02_9d969532d960);
        let mut raw = null_mut();
        ensure!(
            CoCreateInstance(
                &FileOpenDialog,
                null_mut(),
                CLSCTX_INPROC_SERVER,
                &iid,
                &mut raw
            ) >= 0,
            crate::text::cannot_open_file_picker()
        );
        let dlg = ComObject(raw);
        let v = &**(raw as *const *const DialogTable);
        let options = FOS_FORCEFILESYSTEM
            | FOS_NOCHANGEDIR
            | FOS_DONTADDTORECENT
            | FOS_PATHMUSTEXIST
            | if folder {
                FOS_PICKFOLDERS
            } else {
                FOS_FILEMUSTEXIST
            };
        ensure!((v.options)(dlg.0, options) >= 0);
        let label = wide(crate::text::model_zip());
        let pattern = wide("int8.zip;gpu_int8.zip");
        if !folder {
            let filter = COMDLG_FILTERSPEC {
                pszName: label.as_ptr(),
                pszSpec: pattern.as_ptr(),
            };
            ensure!((v.filters)(dlg.0, 1, &filter) >= 0);
        }
        let status = (v.show)(dlg.0, h);
        if status as u32 == 0x800704c7 {
            return Ok(None);
        }
        ensure!(
            status >= 0 && (v.result)(dlg.0, &mut raw) >= 0,
            crate::text::cannot_read_selected_path()
        );
        let item = ComObject(raw);
        let mut name = null_mut();
        ensure!(
            ((**(item.0 as *const *const ItemTable)).name)(item.0, SIGDN_FILESYSPATH, &mut name)
                >= 0
        );
        let mut len = 0;
        while *name.add(len) != 0 {
            len += 1
        }
        let path = std::ffi::OsString::from_wide(std::slice::from_raw_parts(name, len));
        CoTaskMemFree(name.cast());
        Ok(Some(path.into()))
    }
}
#[test]
fn picker_interface_layout() {
    let slot = std::mem::size_of::<Ptr>();
    assert_eq!(std::mem::offset_of!(DialogTable, result), 20 * slot);
    assert_eq!(std::mem::offset_of!(ItemTable, name), 5 * slot);
}
struct Fields {
    values: [String; 4],
    hub: bool,
    logged: bool,
    override_login: bool,
    path: String,
    packs: String,
}
fn required(h: HWND) -> bool {
    unsafe {
        let id = if GetDlgItem(h, 11).is_null() { 10 } else { 11 };
        let mut buf = [0; 129];
        let n = GetDlgItemTextW(h, id, buf.as_mut_ptr(), 129);
        !String::from_utf16_lossy(&buf[..n as usize])
            .trim()
            .is_empty()
    }
}
// Single-line EDIT has no vertical alignment. Surround its natural line height
// with a padded frame painted on the dialog, also visible under WM_PRINT.
fn background(h: HWND, dc: HDC) {
    unsafe {
        let contrast = view::high_contrast();
        let dpi = GetDpiForWindow(h) as i32;
        #[cfg(feature = "measure")]
        let dpi = match GetPropW(h, wide("SoriFixtureDpi").as_ptr()) as i32 {
            0 => dpi,
            n => n,
        };
        let px = |n: i32| (n * dpi + 48) / 96;
        let mut r = RECT::default();
        GetClientRect(h, &mut r);
        let paper = GetSysColorBrush(COLOR_WINDOW);
        let brush = SelectObject(dc, GetStockObject(DC_BRUSH));
        SetDCBrushColor(dc, view::BACK);
        FillRect(
            dc,
            &r,
            if contrast {
                paper
            } else {
                GetStockObject(DC_BRUSH)
            },
        );
        let mut button = RECT::default();
        GetWindowRect(GetDlgItem(h, IDOK), &mut button);
        MapWindowPoints(null_mut(), h, (&mut button as *mut RECT).cast(), 2);
        let pen = SelectObject(dc, GetStockObject(DC_PEN));
        SelectObject(dc, paper);
        let ink = GetSysColor(COLOR_WINDOWTEXT);
        SetDCPenColor(dc, if contrast { ink } else { view::BORDER });
        RoundRect(
            dc,
            px(16),
            px(16),
            r.right - px(16),
            button.top - px(16),
            px(18),
            px(18),
        );
        SetDCPenColor(dc, if contrast { ink } else { 0xb6a99c });
        for id in 10..=13 {
            let edit = GetDlgItem(h, id);
            if edit.is_null() || GetWindowLongW(edit, GWL_STYLE) as u32 & WS_VISIBLE == 0 {
                break;
            }
            GetWindowRect(edit, &mut r);
            MapWindowPoints(null_mut(), h, (&mut r as *mut RECT).cast(), 2);
            InflateRect(&mut r, px(8), px(6));
            RoundRect(dc, r.left, r.top, r.right, r.bottom, px(6), px(6));
        }
        SelectObject(dc, pen);
        SelectObject(dc, brush);
    }
}
fn hub_fields(repo: &str, revision: &str) -> Result<(String, String)> {
    let path = ["https://huggingface.co/", "huggingface.co/"]
        .into_iter()
        .find_map(|prefix| {
            repo.get(..prefix.len())
                .filter(|head| head.eq_ignore_ascii_case(prefix))
                .map(|_| repo[prefix.len()..].trim_end_matches('/'))
        });
    let (repo, rev) = match path {
        Some(path) => match path.split_once("/tree/") {
            Some((repo, rev)) => {
                ensure!(
                    revision.is_empty() || revision == rev,
                    crate::text::match_the_revision_in_the_url()
                );
                (repo, rev)
            }
            None => (path, revision),
        },
        None => (repo, revision),
    };
    let rev = if rev.is_empty() { "main" } else { rev };
    crate::update::models::origin(repo, rev)
        .map_err(|_| anyhow::anyhow!(crate::text::enter_owner_name_or_a_hugging()))?;
    Ok((repo.to_owned(), rev.to_owned()))
}
#[test]
fn hub_address_and_revision() -> Result<()> {
    assert_eq!(
        hub_fields("https://huggingface.co/a/b/", "")?,
        ("a/b".into(), "main".into())
    );
    assert_eq!(
        hub_fields("https://huggingface.co/a/b/tree/v2/", "v2")?,
        ("a/b".into(), "v2".into())
    );
    assert_eq!(hub_fields("a/b", "v2")?.1, "v2");
    assert_eq!(
        hub_fields("https://HuggingFace.co/a/b/tree/v2", "")?.1,
        "v2"
    );
    assert_eq!(hub_fields("huggingface.co/a/b", "")?.0, "a/b");
    for (repo, rev) in [
        ("http://huggingface.co/a/b", ""),
        ("huggingface.co/a/b/tree/v2", "main"),
        ("https://other.invalid/a/b", "main"),
        ("a", "v2"),
        ("a/b", "../secret"),
    ] {
        assert!(hub_fields(repo, rev).is_err());
    }
    Ok(())
}
unsafe extern "system" fn dialog(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    unsafe {
        match msg {
            WM_SHOWWINDOW if w != 0 && !GetWindow(h, GW_OWNER).is_null() => {
                // Restrict activation to this thread and the owned modal window.
                windows_sys::Win32::UI::Input::KeyboardAndMouse::SetActiveWindow(h);
                0
            }
            WM_ERASEBKGND | WM_PRINTCLIENT => {
                background(h, w as _);
                1
            }
            WM_CTLCOLORSTATIC if !view::high_contrast() => {
                let id = GetDlgCtrlID(l as _);
                SetTextColor(
                    w as _,
                    if (20..30).contains(&id) {
                        view::TITLE
                    } else {
                        view::MUTED
                    },
                );
                SetBkColor(w as _, GetSysColor(COLOR_WINDOW));
                GetSysColorBrush(COLOR_WINDOW) as _
            }
            WM_INITDIALOG => {
                SetWindowLongPtrW(h, GWLP_USERDATA, l);
                let f = &*(l as *const Fields);
                for (i, s) in f.values.iter().enumerate() {
                    let id = 10 + i as i32;
                    if !GetDlgItem(h, id).is_null() {
                        SendDlgItemMessageW(h, id, EM_SETLIMITTEXT, [20, 128, 128, 1024][i], 0);
                        SetDlgItemTextW(h, id, wide(s).as_ptr());
                    }
                }
                windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                    GetDlgItem(h, IDOK),
                    required(h) as _,
                );
                // TRUE asks the dialog manager to focus the first tab stop.
                1
            }
            WM_COMMAND if (w >> 16) as u32 == EN_CHANGE && matches!(w as u16, 10 | 11) => {
                windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                    GetDlgItem(h, IDOK),
                    required(h) as _,
                );
                1
            }
            WM_COMMAND if w as u16 == 37 && w >> 16 == 0 => {
                let checked = SendDlgItemMessageW(h, 37, BM_GETCHECK, 0, 0) != 0;
                let edit = GetDlgItem(h, 13);
                ShowWindow(edit, if checked { SW_SHOWNA } else { SW_HIDE });
                ShowWindow(GetDlgItem(h, 33), if checked { SW_HIDE } else { SW_SHOWNA });
                InvalidateRect(h, null(), 1);
                1
            }
            WM_COMMAND if w as u16 == IDOK as u16 => {
                if !required(h) {
                    return 1;
                }
                let f = &mut *(GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Fields);
                f.override_login = f.logged && SendDlgItemMessageW(h, 37, BM_GETCHECK, 0, 0) != 0;
                for (i, s) in f.values.iter_mut().enumerate() {
                    let mut buf = [0; 1025];
                    let n = GetDlgItemTextW(h, 10 + i as i32, buf.as_mut_ptr(), 1025);
                    *s = String::from_utf16_lossy(&buf[..n as usize])
                        .trim()
                        .to_owned();
                }
                if f.hub {
                    let (repo, revision) = match hub_fields(&f.values[1], &f.values[2]) {
                        Ok(pair) => pair,
                        Err(error) => {
                            message_box(
                                h,
                                wide(&error.to_string()).as_ptr(),
                                wide(crate::text::check_repository_and_revision()).as_ptr(),
                                MB_OK | MB_ICONWARNING,
                            );
                            return 1;
                        }
                    };
                    f.values[1] = repo;
                    f.values[2] = revision;
                }
                EndDialog(h, 1);
                1
            }
            WM_CLOSE | WM_COMMAND if msg == WM_CLOSE || w as u16 == IDCANCEL as u16 => {
                EndDialog(h, 0);
                1
            }
            _ => 0,
        }
    }
}
fn template(f: &Fields) -> Vec<u32> {
    layout(f, |_, _| {})
}
fn layout(f: &Fields, mut record: impl FnMut(u16, [u16; 4])) -> Vec<u32> {
    // DLGTEMPLATE followed by DWORD-aligned DLGITEMTEMPLATE records.
    let style = WS_POPUP
        | WS_CAPTION
        | WS_SYSMENU
        | DS_CENTER as u32
        | DS_SETFONT as u32
        | DS_MODALFRAME as u32;
    let y = if f.hub { 140 } else { 98 };
    let mut t = vec![
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        0,
        0,
        0,
        318,
        y + 27,
        0,
        0,
    ];
    t.extend(wide(crate::text::add_a_model()));
    t.push(10);
    t.extend(wide(super::font_face()));
    let mut add =
        |class: u16, id: u16, title: &str, style: u32, x: u16, y: u16, width: u16, height: u16| {
            if t.len() % 2 != 0 {
                t.push(0)
            }
            record(id, [x, y, width, height]);
            t[4] += 1;
            let s = WS_CHILD | if id == 13 && f.logged { 0 } else { WS_VISIBLE } | style;
            t.extend([
                s as u16,
                (s >> 16) as u16,
                0,
                0,
                x,
                y,
                width,
                height,
                id,
                0xffff,
                class,
            ]);
            t.extend(wide(title));
            t.push(0);
        };
    const CENTER: u32 = 0x200;
    const PATH_ELLIPSIS: u32 = 0x8000;
    for (i, label) in [
        crate::text::name(),
        crate::text::repository_owner_name(),
        crate::text::revision_default_main(),
        crate::text::token_private_only(),
    ]
    .iter()
    .enumerate()
    {
        if i > 0 && !f.hub {
            break;
        }
        let top = 18 + i as u16 * 23;
        if i == 3 && f.logged {
            add(
                0x80,
                37,
                crate::text::use_another_token(),
                WS_TABSTOP | BS_AUTOCHECKBOX as u32,
                18,
                top,
                108,
                10,
            );
            add(
                0x82,
                33,
                crate::text::using_your_hugging_face_login_on(),
                CENTER,
                134,
                top,
                168,
                10,
            );
        } else {
            add(0x82, 20 + i as u16, label, CENTER, 18, top, 108, 10);
        }
        // Native password edits reject WM_COPY and WM_CUT.
        add(
            0x81,
            10 + i as u16,
            "",
            WS_TABSTOP | ES_AUTOHSCROLL as u32 | if i == 3 { ES_PASSWORD as u32 } else { 0 },
            134,
            top,
            164,
            10,
        );
    }
    if f.hub {
        add(
            0x82,
            34,
            crate::text::a_blank_name_uses_the_revision(),
            SS_NOPREFIX,
            18,
            106,
            282,
            24,
        );
    } else {
        add(
            0x82,
            24,
            crate::text::selected_path(),
            CENTER,
            18,
            41,
            108,
            10,
        );
        add(
            0x82,
            35,
            &f.path,
            SS_NOPREFIX | PATH_ELLIPSIS | CENTER,
            134,
            41,
            164,
            10,
        );
        add(
            0x82,
            25,
            crate::text::models_found(),
            CENTER,
            18,
            60,
            108,
            10,
        );
        add(0x82, 36, &f.packs, SS_NOPREFIX, 134, 60, 164, 25);
    }
    add(
        0x80,
        1,
        crate::text::add(),
        WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        203,
        y,
        51,
        17,
    );
    add(0x80, 2, crate::text::cancel(), WS_TABSTOP, 258, y, 51, 17);
    t.chunks(2)
        .map(|pair| {
            u32::from(pair[0]) | (u32::from(pair.get(1).copied().unwrap_or_default()) << 16)
        })
        .collect()
}
#[cfg(feature = "measure")]
pub(super) fn verify(out: &Path) -> Result<()> {
    for (name, hub, logged) in [
        ("folder", false, false),
        ("zip", false, false),
        ("hub", true, false),
        ("login", true, true),
    ] {
        let mut fields = Fields {
            values: [
                crate::text::lecture_v().into(),
                "example/lecture".into(),
                "v2".into(),
                String::new(),
            ],
            hub,
            logged,
            override_login: false,
            path: if name == "zip" {
                r"C:\models\lecture\int8.zip"
            } else {
                r"C:\models\lecture\soritype\finetune\work\models\lecture-v2"
            }
            .into(),
            packs: if name == "zip" {
                crate::text::cpu_model_int()
            } else {
                crate::text::cpu_model_int_r_ngpu_model()
            }
            .into(),
        };
        let t = template(&fields);
        unsafe {
            let h = Window(CreateDialogIndirectParamW(
                module(),
                t.as_ptr().cast(),
                null_mut(),
                Some(dialog),
                &mut fields as *mut _ as isize,
            ));
            ensure!(!h.0.is_null() && IsWindowVisible(h.0) == 0);
            let required_id = if hub { 11 } else { 10 };
            let ok = GetDlgItem(h.0, IDOK);
            let mut prev = null_mut();
            for id in [10, 11, 12, 37, 13, IDOK, IDCANCEL] {
                let item = GetDlgItem(h.0, id);
                if item.is_null() || (id == 13 && logged) {
                    continue;
                }
                ensure!(GetNextDlgTabItem(h.0, prev, 0) == item);
                prev = item;
            }
            SetDlgItemTextW(h.0, required_id, wide("  ").as_ptr());
            ensure!(GetWindowLongW(ok, GWL_STYLE) as u32 & WS_DISABLED != 0);
            SetDlgItemTextW(
                h.0,
                required_id,
                wide(&fields.values[(required_id - 10) as usize]).as_ptr(),
            );
            ensure!(GetWindowLongW(ok, GWL_STYLE) as u32 & WS_DISABLED == 0);
            let token = GetDlgItem(h.0, 13);
            ensure!(token.is_null() == !hub);
            if logged {
                ensure!(GetWindowLongW(token, GWL_STYLE) as u32 & WS_VISIBLE == 0);
                SendDlgItemMessageW(h.0, 37, BM_CLICK, 0, 0);
                ensure!(GetWindowLongW(token, GWL_STYLE) as u32 & WS_VISIBLE != 0);
                super::diagnostics::shot(h.0, &out.join("add-override.bmp"))?;
                SendDlgItemMessageW(h.0, 37, BM_CLICK, 0, 0);
            }
            if !token.is_null() {
                ensure!(GetWindowLongW(token, GWL_STYLE) & ES_PASSWORD != 0);
            }
            super::diagnostics::shot(h.0, &out.join(format!("add-{name}.bmp")))?;
            if name == "hub" {
                verify_scales(h.0, &fields, out)?;
            }
        }
    }
    Ok(())
}
// Recompute dialog units with the target font in a hidden dialog. The host
// monitor still supplies the caption and nonclient metrics.
#[cfg(feature = "measure")]
fn verify_scales(h: HWND, fields: &Fields, out: &Path) -> Result<()> {
    let lang = if crate::text::ko() { "ko" } else { "en" };
    let out = if lang == "en" {
        out.parent().unwrap_or(out)
    } else {
        out
    };
    let mut controls = vec![];
    layout(fields, |id, b| controls.push((id, b)));
    unsafe {
        let mut frame = RECT::default();
        let mut client = RECT::default();
        GetWindowRect(h, &mut frame);
        GetClientRect(h, &mut client);
        let original = SendMessageW(h, WM_GETFONT, 0, 0);
        for dpi in [96, 120, 144, 192] {
            let font = Font::new(10, dpi)?;
            let metrics = extent(
                h,
                &font,
                "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz",
                4096,
                false,
            );
            let dx = (metrics.right / 26 + 1) / 2;
            let dy = metrics.bottom;
            let x = |n: i32| (n * dx + 2) / 4;
            let y = |n: i32| (n * dy + 4) / 8;
            ensure!(SetPropW(h, wide("SoriFixtureDpi").as_ptr(), dpi as usize as _) != 0);
            MoveWindow(
                h,
                -16000,
                -16000,
                x(318) + frame.right - frame.left - client.right,
                y(167) + frame.bottom - frame.top - client.bottom,
                0,
            );
            for &(id, b) in &controls {
                let c = GetDlgItem(h, id as _);
                let [left, top, width, height] = b.map(i32::from);
                MoveWindow(c, x(left), y(top), x(width), y(height), 0);
                SendMessageW(c, WM_SETFONT, font.0 as _, 0);
                if (20..=23).contains(&id) {
                    let mut buf = [0; 128];
                    let len = GetWindowTextW(c, buf.as_mut_ptr(), 128);
                    let title = String::from_utf16_lossy(&buf[..len as usize]);
                    let size = extent(c, &font, &title, 4096, false);
                    ensure!(
                        len > 0
                            && size.right <= x(width)
                            && size.bottom <= y(height)
                            && x(left) + x(width) < x(134) - (8 * dpi + 48) / 96,
                        "{title} {dpi}: {} / {}",
                        size.right,
                        x(width)
                    );
                }
            }
            super::diagnostics::shot(h, &out.join(format!("add-{lang}-{dpi}.bmp")))?;
            for &(id, _) in &controls {
                SendDlgItemMessageW(h, id as _, WM_SETFONT, original as _, 0);
            }
            RemovePropW(h, wide("SoriFixtureDpi").as_ptr());
        }
    }
    Ok(())
}
fn form(h: HWND, f: &mut Fields) -> Result<bool> {
    let t = template(f);
    let n = unsafe {
        DialogBoxIndirectParamW(
            module(),
            t.as_ptr().cast(),
            h,
            Some(dialog),
            f as *mut _ as isize,
        )
    };
    ensure!(n >= 0, crate::text::cannot_open_model_dialog());
    Ok(n == 1)
}
pub(super) fn request(h: HWND, id: u16) -> Result<Option<Request>> {
    let hub = id == 126;
    let local = if hub {
        None
    } else {
        let Some(p) = choose(h, id == 124)? else {
            return Ok(None);
        };
        Some(p)
    };
    let token = if hub { login() } else { None };
    let name = local
        .as_ref()
        .and_then(|p| p.file_stem())
        .map(|s| s.to_string_lossy().chars().take(20).collect())
        .unwrap_or_default();
    let mut fields = Fields {
        values: [name, String::new(), String::new(), String::new()],
        hub,
        logged: token.is_some(),
        override_login: false,
        path: local
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        packs: local
            .as_ref()
            .map(|p| {
                let mut names = Vec::new();
                for (device, label) in [
                    (Device::Cpu, crate::text::cpu_model_int()),
                    (Device::Cuda, crate::text::gpu_model_gpu_int()),
                ] {
                    if super::import::candidate(p, device.folder()).is_some() {
                        names.push(label);
                    }
                }
                if names.is_empty() {
                    crate::text::no_int_or_gpu_int_found().into()
                } else {
                    names.join("\r\n")
                }
            })
            .unwrap_or_default(),
    };
    if !form(h, &mut fields)? {
        return Ok(None);
    }
    let [mut name, repo, revision, typed] = fields.values;
    let input = if let Some(p) = local {
        InputModel::Local(p)
    } else {
        if name.is_empty() {
            name = revision.clone()
        }
        InputModel::Hub(Private {
            repo,
            revision,
            token: if fields.override_login || !fields.logged {
                (!typed.is_empty()).then_some(typed)
            } else {
                token
            },
        })
    };
    Ok(Some(Request {
        name,
        input,
        automatic: fields.logged && !fields.override_login,
    }))
}
