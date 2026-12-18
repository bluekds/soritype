use super::*;
pub(super) struct Overlay {
    pub win: Window,
    bitmap: HBITMAP,
    dc: HDC,
    size: (i32, i32),
    font: Option<(i32, Font)>,
    shown: Option<(i32, i32, i32, i32, bool)>,
}
pub(super) const STYLE: u32 =
    WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
impl Overlay {
    pub fn new() -> Result<Self> {
        unsafe {
            let h = CreateWindowExW(
                STYLE,
                wide("STATIC").as_ptr(),
                null(),
                WS_POPUP | SS_BITMAP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                module(),
                null(),
            );
            ensure!(!h.is_null());
            let win = Window(h);
            ensure!(SetLayeredWindowAttributes(h, 0, 235, LWA_ALPHA) != 0);
            Ok(Self {
                win,
                bitmap: null_mut(),
                dc: null_mut(),
                size: (0, 0),
                font: None,
                shown: None,
            })
        }
    }
    pub fn draw(&mut self, d: &Display, hidden: bool) -> Result<()> {
        unsafe {
            let h = self.win.0;
            if d.text.is_empty() {
                self.shown = None;
                ShowWindow(h, SW_HIDE);
                return Ok(());
            }
            let (monitor, dpi) = primary()?;
            let screen = monitor.rcMonitor;
            let px = |v| v * dpi / 96;
            if self.font.as_ref().is_none_or(|(n, _)| *n != dpi) {
                self.font = Some((dpi, Font::new(11, dpi)?));
            }
            let font = &self.font.as_ref().unwrap().1;
            let sw = screen.right - screen.left;
            let sh = screen.bottom;
            let text = if d.bar.is_some() {
                format!(
                    "듣는 중  00.0s{}",
                    d.text.split_once("s").map_or("", |x| x.1)
                )
            } else {
                d.text.clone()
            };
            let w = (extent(h, font, &text, sw, false).right
                + px(42 + if d.bar.is_some() { 110 } else { 20 }))
            .clamp(px(300), sw.max(px(300)));
            let height = px(46).max(extent(h, font, "한글", sw, false).bottom + px(22));
            let cy = height / 2;
            let resize = self.size != (w, height);
            if resize {
                let dc = GetDC(h);
                if self.dc.is_null() {
                    self.dc = CreateCompatibleDC(dc);
                }
                let bmp = CreateCompatibleBitmap(dc, w, height);
                ReleaseDC(h, dc);
                if self.dc.is_null() || bmp.is_null() {
                    DeleteObject(bmp);
                    anyhow::bail!("GDI bitmap");
                }
                let previous = SendMessageW(h, STM_SETIMAGE, IMAGE_BITMAP as _, 0) as HBITMAP;
                if previous != self.bitmap {
                    DeleteObject(previous);
                }
                DeleteObject(self.bitmap);
                self.bitmap = bmp;
                self.size = (w, height);
            }
            let mem = self.dc;
            let old = SelectObject(mem, self.bitmap);
            let rect = |left, top, right, bottom| RECT {
                left,
                top,
                right,
                bottom,
            };
            let brush = GetStockObject(DC_BRUSH);
            SetDCBrushColor(mem, 0x1f1f1f);
            FillRect(mem, &rect(0, 0, w, height), brush);
            SetDCBrushColor(mem, d.color);
            SelectObject(mem, brush);
            SelectObject(mem, GetStockObject(NULL_PEN));
            Ellipse(mem, px(16), cy - px(7), px(30), cy + px(7));
            if let Some(v) = d.bar {
                let left = w - px(94);
                let bar = |right| rect(left, cy - px(3), right, cy + px(3));
                SetDCBrushColor(mem, 0x3a3a3a);
                FillRect(mem, &bar(w - px(16)), brush);
                SetDCBrushColor(mem, 0x8ac34c);
                FillRect(mem, &bar(left + (px(78) as f32 * v).round() as i32), brush);
            }
            let old_font = SelectObject(mem, font.0);
            SetBkMode(mem, TRANSPARENT as i32);
            SetTextColor(mem, 0xf2f2f2);
            DrawTextW(
                mem,
                wide(&d.text).as_ptr(),
                -1,
                &mut rect(
                    px(42),
                    0,
                    w - px(if d.bar.is_some() { 96 } else { 10 }),
                    height,
                ),
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
            SelectObject(mem, old_font);
            SelectObject(mem, old);
            if resize {
                SendMessageW(h, STM_SETIMAGE, IMAGE_BITMAP as _, self.bitmap as _);
            } else {
                InvalidateRect(h, null(), 0);
            }
            let pos = (
                screen.left + (sw - w) / 2,
                sh - px(110) - height,
                w,
                height,
                hidden,
            );
            if self.shown == Some(pos) {
                return Ok(());
            }
            self.shown = Some(pos);
            SetWindowPos(
                h,
                HWND_TOPMOST,
                screen.left + (sw - w) / 2,
                sh - px(110) - height,
                w,
                height,
                SWP_NOACTIVATE
                    | if hidden {
                        SWP_HIDEWINDOW
                    } else {
                        SWP_SHOWWINDOW
                    },
            );
            Ok(())
        }
    }
}
impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.dc);
            let old = SendMessageW(self.win.0, STM_SETIMAGE, IMAGE_BITMAP as _, 0) as HBITMAP;
            if old != self.bitmap {
                DeleteObject(old);
            }
            DeleteObject(self.bitmap);
        }
    }
}
