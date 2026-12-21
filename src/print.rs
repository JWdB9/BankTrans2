//! Printing: the Windows print dialog (choose a printer, copies), then every page of a `pdf::Doc`
//! drawn on the printer with GDI. Paper size (A4/A3) and orientation are set from the report's choice.

use crate::pdf::{Doc, Paper};

#[cfg(windows)]
pub fn print(doc: &Doc, paper: Paper, landscape: bool, title: &str) -> Result<bool, String> {
    use crate::pdf::{Align, Op};
    use windows_sys::Win32::Foundation::{GlobalFree, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::Storage::Xps::{EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    use windows_sys::Win32::UI::Controls::Dialogs::{PrintDlgW, PD_NOPAGENUMS, PD_NOSELECTION, PD_RETURNDC, PD_USEDEVMODECOPIESANDCOLLATE, PRINTDLGW};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
    fn rgb(c: [u8; 3]) -> u32 {
        c[0] as u32 | (c[1] as u32) << 8 | (c[2] as u32) << 16
    }

    unsafe {
        let mut pd: PRINTDLGW = std::mem::zeroed();
        pd.lStructSize = std::mem::size_of::<PRINTDLGW>() as u32;
        pd.Flags = PD_RETURNDC | PD_NOSELECTION | PD_NOPAGENUMS | PD_USEDEVMODECOPIESANDCOLLATE;
        pd.nCopies = 1;
        if PrintDlgW(&mut pd) == 0 {
            // cancelled (or no printer)
            if !pd.hDevMode.is_null() {
                GlobalFree(pd.hDevMode);
            }
            if !pd.hDevNames.is_null() {
                GlobalFree(pd.hDevNames);
            }
            return Ok(false);
        }
        let mut hdc = pd.hDC;
        // paper size and orientation of this report
        if !pd.hDevMode.is_null() {
            let dm = GlobalLock(pd.hDevMode) as *mut DEVMODEW;
            if !dm.is_null() {
                (*dm).Anonymous1.Anonymous1.dmOrientation = if landscape { 2 } else { 1 };
                (*dm).Anonymous1.Anonymous1.dmPaperSize = if paper == Paper::A3 { 8 } else { 9 };
                (*dm).dmFields |= 0x1 | 0x2; // DM_ORIENTATION | DM_PAPERSIZE
                let r = ResetDCW(hdc, dm);
                if !r.is_null() {
                    hdc = r;
                }
                GlobalUnlock(pd.hDevMode);
            }
        }
        let horz = GetDeviceCaps(hdc, 8 /* HORZRES */) as f32;
        let vert = GetDeviceCaps(hdc, 10 /* VERTRES */) as f32;
        let dpi = GetDeviceCaps(hdc, 88 /* LOGPIXELSX */) as f32;
        // points to printer pixels; shrink a little when the printable area is smaller than the page
        let s = (dpi / 72.0).min(horz / doc.width).min(vert / doc.height);
        let ox = (horz - doc.width * s) / 2.0;
        let oy = (vert - doc.height * s) / 2.0;
        let px = |x: f32| (ox + x * s).round() as i32;
        let py = |y: f32| (oy + y * s).round() as i32;

        let name = wide(title);
        let di = DOCINFOW { cbSize: std::mem::size_of::<DOCINFOW>() as i32, lpszDocName: name.as_ptr(), lpszOutput: std::ptr::null(), lpszDatatype: std::ptr::null(), fwType: 0 };
        let result = (|| {
            if StartDocW(hdc, &di) <= 0 {
                return Err("Het afdrukken kon niet worden gestart.".to_string());
            }
            SetBkMode(hdc, 1 /* TRANSPARENT */ as _);
            let face = wide("Arial");
            for page in &doc.pages {
                if StartPage(hdc) <= 0 {
                    EndDoc(hdc);
                    return Err("Het afdrukken van een pagina is mislukt.".to_string());
                }
                for op in &page.ops {
                    match op {
                        Op::Fill { x, y, w, h, gray } => {
                            let g = (gray * 255.0) as u8;
                            let b = CreateSolidBrush(rgb([g, g, g]));
                            let r = RECT { left: px(*x), top: py(*y), right: px(x + w), bottom: py(y + h) };
                            FillRect(hdc, &r, b);
                            DeleteObject(b as _);
                        }
                        Op::Rgb { x, y, w, h, color } => {
                            let b = CreateSolidBrush(rgb(*color));
                            let r = RECT { left: px(*x), top: py(*y), right: px(x + w).max(px(*x) + 1), bottom: py(y + h).max(py(*y) + 1) };
                            FillRect(hdc, &r, b);
                            DeleteObject(b as _);
                        }
                        Op::Frame { x, y, w, h } => {
                            let pen = CreatePen(0 as _, ((0.5 * s).round() as i32).max(1), rgb([90, 90, 90]));
                            let old = SelectObject(hdc, pen as _);
                            let (l, t, r, b) = (px(*x), py(*y), px(x + w), py(y + h));
                            MoveToEx(hdc, l, t, std::ptr::null_mut());
                            LineTo(hdc, r, t);
                            LineTo(hdc, r, b);
                            LineTo(hdc, l, b);
                            LineTo(hdc, l, t);
                            SelectObject(hdc, old);
                            DeleteObject(pen as _);
                        }
                        Op::Line { x1, y1, x2, y2, width, color } => {
                            let pen = CreatePen(0 as _, ((width * s).round() as i32).max(1), rgb(*color));
                            let old = SelectObject(hdc, pen as _);
                            MoveToEx(hdc, px(*x1), py(*y1), std::ptr::null_mut());
                            LineTo(hdc, px(*x2), py(*y2));
                            SelectObject(hdc, old);
                            DeleteObject(pen as _);
                        }
                        Op::Poly { pts, color } => {
                            let p: Vec<POINT> = pts.iter().map(|(x, y)| POINT { x: px(*x), y: py(*y) }).collect();
                            let b = CreateSolidBrush(rgb(*color));
                            let old_b = SelectObject(hdc, b as _);
                            let old_p = SelectObject(hdc, GetStockObject(8 /* NULL_PEN */ as _));
                            Polygon(hdc, p.as_ptr(), p.len() as i32);
                            SelectObject(hdc, old_p);
                            SelectObject(hdc, old_b);
                            DeleteObject(b as _);
                        }
                        Op::Path { pts, width, color } => {
                            let p: Vec<POINT> = pts.iter().map(|(x, y)| POINT { x: px(*x), y: py(*y) }).collect();
                            let brush = LOGBRUSH { lbStyle: 0 /* BS_SOLID */, lbColor: rgb(*color), lbHatch: 0 };
                            // geometric pen with flat ends and round joins
                            let pen = ExtCreatePen((0x00010000 | 0x00000200 | 0x00000000) as _, ((width * s).round() as u32).max(1), &brush, 0, std::ptr::null());
                            let old = SelectObject(hdc, pen as _);
                            Polyline(hdc, p.as_ptr(), p.len() as i32);
                            SelectObject(hdc, old);
                            DeleteObject(pen as _);
                        }
                        Op::Text { x, y, size, bold, color, align, text } => {
                            let font = CreateFontW(-((size * s).round() as i32), 0, 0, 0, if *bold { 700 } else { 400 }, 0, 0, 0, 1 as _, 0 as _, 0 as _, 5 as _, 0 as _, face.as_ptr());
                            let old = SelectObject(hdc, font as _);
                            SetTextColor(hdc, rgb(*color));
                            let a: u32 = match align {
                                Align::Left => 0,
                                Align::Center => 6,
                                Align::Right => 2,
                            } | 24; // TA_BASELINE
                            SetTextAlign(hdc, a as _);
                            let t: Vec<u16> = text.encode_utf16().collect();
                            TextOutW(hdc, px(*x), py(y + size * 0.35), t.as_ptr(), t.len() as i32);
                            SelectObject(hdc, old);
                            DeleteObject(font as _);
                        }
                    }
                }
                EndPage(hdc);
            }
            EndDoc(hdc);
            Ok(true)
        })();
        DeleteDC(hdc);
        if !pd.hDevMode.is_null() {
            GlobalFree(pd.hDevMode);
        }
        if !pd.hDevNames.is_null() {
            GlobalFree(pd.hDevNames);
        }
        result
    }
}

#[cfg(not(windows))]
pub fn print(_doc: &Doc, _paper: Paper, _landscape: bool, _title: &str) -> Result<bool, String> {
    Err("Afdrukken kan alleen onder Windows; sla het overzicht op als PDF en druk dat af.".into())
}

/// Prints and reports a problem in a message window.
pub fn print_or_tell(app: &mut crate::app::App, doc: &Doc, paper: Paper, landscape: bool, title: &str) {
    if let Err(e) = print(doc, paper, landscape, title) {
        app.info("Afdrukken", e);
    }
}
