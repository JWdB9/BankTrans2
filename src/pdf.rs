//! A small page description (text, filled and outlined boxes, in points) that is drawn both as the
//! on-screen print preview and written as a PDF file. No extra libraries: the PDF uses the
//! standard Helvetica fonts, which every PDF viewer has.

use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, Stroke};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Paper {
    #[default]
    A4,
    A3,
}

impl Paper {
    /// Width and height in points (1/72 inch), portrait.
    pub fn size(self) -> (f32, f32) {
        match self {
            Paper::A4 => (595.28, 841.89),
            Paper::A3 => (841.89, 1190.55),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Paper::A4 => "A4",
            Paper::A3 => "A3",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug)]
pub enum Op {
    /// y is the baseline-centre line of the text (top-left origin, y down).
    Text { x: f32, y: f32, size: f32, bold: bool, color: [u8; 3], align: Align, text: String },
    Fill { x: f32, y: f32, w: f32, h: f32, gray: f32 },
    Frame { x: f32, y: f32, w: f32, h: f32 },
    /// a box filled with a colour
    Rgb { x: f32, y: f32, w: f32, h: f32, color: [u8; 3] },
    /// a straight line
    Line { x1: f32, y1: f32, x2: f32, y2: f32, width: f32, color: [u8; 3] },
    /// a filled convex polygon
    Poly { pts: Vec<(f32, f32)>, color: [u8; 3] },
    /// an open line through the points, with flat ends
    Path { pts: Vec<(f32, f32)>, width: f32, color: [u8; 3] },
}

#[derive(Default, Clone)]
pub struct Page {
    pub ops: Vec<Op>,
}

pub struct Doc {
    pub width: f32,
    pub height: f32,
    pub pages: Vec<Page>,
}

/// Helvetica character widths (1/1000 em) for the codes 32..=126.
const HELV: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

pub fn text_width(text: &str, size: f32, bold: bool) -> f32 {
    let units: u32 = text
        .chars()
        .map(|c| {
            let k = c as u32;
            if (32..=126).contains(&k) {
                HELV[(k - 32) as usize] as u32
            } else if c == '…' {
                1000
            } else {
                556
            }
        })
        .sum();
    units as f32 / 1000.0 * size * if bold { 1.06 } else { 1.0 }
}

/// Shorten a text with "…" so it fits in `max` points.
pub fn fit(text: &str, size: f32, bold: bool, max: f32) -> String {
    if text_width(text, size, bold) <= max {
        return text.to_string();
    }
    let mut s: String = text.to_string();
    while !s.is_empty() && text_width(&format!("{s}…"), size, bold) > max {
        s.pop();
    }
    format!("{s}…")
}

// ------------------------------------------------------------------ PDF

fn pdf_string(text: &str) -> String {
    let (bytes, _, _) = encoding_rs::WINDOWS_1252.encode(text);
    let mut out = String::from("(");
    for &b in bytes.iter() {
        match b {
            b'(' | b')' | b'\\' => {
                out.push('\\');
                out.push(b as char);
            }
            32..=126 => out.push(b as char),
            _ => out.push_str(&format!("\\{b:03o}")),
        }
    }
    out.push(')');
    out
}

fn page_stream(p: &Page, h: f32) -> String {
    let mut s = String::new();
    for op in &p.ops {
        match op {
            Op::Fill { x, y, w, h: hh, gray } => {
                s.push_str(&format!("{gray:.3} g {:.2} {:.2} {:.2} {:.2} re f\n", x, h - y - hh, w, hh));
            }
            Op::Frame { x, y, w, h: hh } => {
                s.push_str(&format!("0.5 w 0.35 G {:.2} {:.2} {:.2} {:.2} re S\n", x, h - y - hh, w, hh));
            }
            Op::Rgb { x, y, w, h: hh, color } => {
                let c = color.map(|v| v as f32 / 255.0);
                s.push_str(&format!("{:.3} {:.3} {:.3} rg {:.2} {:.2} {:.2} {:.2} re f\n", c[0], c[1], c[2], x, h - y - hh, w, hh));
            }
            Op::Line { x1, y1, x2, y2, width, color } => {
                let c = color.map(|v| v as f32 / 255.0);
                s.push_str(&format!("{width:.2} w {:.3} {:.3} {:.3} RG {:.2} {:.2} m {:.2} {:.2} l S\n", c[0], c[1], c[2], x1, h - y1, x2, h - y2));
            }
            Op::Poly { pts, color } => {
                if let Some(((x0, y0), rest)) = pts.split_first() {
                    let c = color.map(|v| v as f32 / 255.0);
                    s.push_str(&format!("{:.3} {:.3} {:.3} rg {:.2} {:.2} m", c[0], c[1], c[2], x0, h - y0));
                    for (x, y) in rest {
                        s.push_str(&format!(" {:.2} {:.2} l", x, h - y));
                    }
                    s.push_str(" h f\n");
                }
            }
            Op::Path { pts, width, color } => {
                if let Some(((x0, y0), rest)) = pts.split_first() {
                    let c = color.map(|v| v as f32 / 255.0);
                    s.push_str(&format!("q 0 J 1 j {width:.2} w {:.3} {:.3} {:.3} RG {:.2} {:.2} m", c[0], c[1], c[2], x0, h - y0));
                    for (x, y) in rest {
                        s.push_str(&format!(" {:.2} {:.2} l", x, h - y));
                    }
                    s.push_str(" S Q\n");
                }
            }
            Op::Text { x, y, size, bold, color, align, text } => {
                let w = text_width(text, *size, *bold);
                let tx = match align {
                    Align::Left => *x,
                    Align::Center => x - w / 2.0,
                    Align::Right => x - w,
                };
                // y is the middle of the text; the baseline lies about a third of the size lower
                let ty = h - (y + size * 0.35);
                s.push_str(&format!(
                    "BT /{} {:.2} Tf {:.3} {:.3} {:.3} rg {:.2} {:.2} Td {} Tj ET\n",
                    if *bold { "F2" } else { "F1" },
                    size,
                    color[0] as f32 / 255.0,
                    color[1] as f32 / 255.0,
                    color[2] as f32 / 255.0,
                    tx,
                    ty,
                    pdf_string(text)
                ));
            }
        }
    }
    s
}

/// The whole document as PDF bytes.
pub fn write(doc: &Doc, title: &str) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut offsets: Vec<usize> = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let n = doc.pages.len();
    // objects: 1 catalog, 2 pages, 3 font, 4 bold font, 5 info, then per page: page + content
    let page_id = |k: usize| 6 + k * 2;
    let mut obj = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &[u8]| {
        offsets.push(out.len());
        let id = offsets.len();
        out.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    obj(&mut out, &mut offsets, b"<< /Type /Catalog /Pages 2 0 R >>");
    let kids: Vec<String> = (0..n).map(|k| format!("{} 0 R", page_id(k))).collect();
    obj(&mut out, &mut offsets, format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")).as_bytes());
    obj(&mut out, &mut offsets, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>");
    obj(&mut out, &mut offsets, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>");
    obj(&mut out, &mut offsets, format!("<< /Title {} /Producer (BankTrans2) >>", pdf_string(title)).as_bytes());
    for (k, p) in doc.pages.iter().enumerate() {
        let content = page_stream(p, doc.height);
        obj(
            &mut out,
            &mut offsets,
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>",
                doc.width,
                doc.height,
                page_id(k) + 1
            )
            .as_bytes(),
        );
        let mut body = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
        body.extend_from_slice(content.as_bytes());
        body.extend_from_slice(b"endstream");
        obj(&mut out, &mut offsets, &body);
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
    for o in &offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R /Info 5 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1).as_bytes());
    out
}

// ------------------------------------------------------------------ preview

/// Draw all pages under each other, `zoom` screen pixels per point.
pub fn preview(ui: &mut egui::Ui, doc: &Doc, zoom: f32) {
    let gap = 16.0;
    let pw = doc.width * zoom;
    let ph = doc.height * zoom;
    let total = vec2(pw + 2.0 * gap, (ph + gap) * doc.pages.len() as f32 + gap);
    let (rect, _) = ui.allocate_exact_size(total.max(vec2(ui.available_width(), 0.0)), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Color32::from_gray(110));
    let left = rect.left() + ((rect.width() - pw) / 2.0).max(gap);
    for (k, page) in doc.pages.iter().enumerate() {
        let top = rect.top() + gap + k as f32 * (ph + gap);
        let r = Rect::from_min_size(pos2(left, top), vec2(pw, ph));
        if !ui.is_rect_visible(r) {
            continue;
        }
        painter.rect_filled(r.translate(vec2(3.0, 3.0)), 0.0, Color32::from_gray(70));
        painter.rect_filled(r, 0.0, Color32::WHITE);
        let p = painter.with_clip_rect(r);
        draw_ops(&p, &page.ops, pos2(left, top), zoom);
    }
}

/// Draws page operations (in points) on screen, `zoom` pixels per point, with `origin` as the page's corner.
pub fn draw_ops(p: &egui::Painter, ops: &[Op], origin: egui::Pos2, zoom: f32) {
    let (left, top) = (origin.x, origin.y);
    let at = |x: f32, y: f32| pos2(left + x * zoom, top + y * zoom);
    {
        for op in ops {
            match op {
                Op::Poly { pts, color } => {
                    let pts: Vec<egui::Pos2> = pts.iter().map(|(x, y)| at(*x, *y)).collect();
                    p.add(egui::Shape::convex_polygon(pts, Color32::from_rgb(color[0], color[1], color[2]), Stroke::NONE));
                }
                Op::Path { pts, width, color } => {
                    let pts: Vec<egui::Pos2> = pts.iter().map(|(x, y)| at(*x, *y)).collect();
                    p.add(egui::Shape::line(pts, Stroke::new(width * zoom, Color32::from_rgb(color[0], color[1], color[2]))));
                }
                Op::Fill { x, y, w, h, gray } => {
                    let g = (gray * 255.0) as u8;
                    p.rect_filled(Rect::from_min_size(at(*x, *y), vec2(w * zoom, h * zoom)), 0.0, Color32::from_gray(g));
                }
                Op::Frame { x, y, w, h } => {
                    p.rect_stroke(Rect::from_min_size(at(*x, *y), vec2(w * zoom, h * zoom)), 0.0, Stroke::new((0.5 * zoom).max(0.5), Color32::from_gray(90)), egui::StrokeKind::Inside);
                }
                Op::Rgb { x, y, w, h, color } => {
                    p.rect_filled(Rect::from_min_size(at(*x, *y), vec2(w * zoom, h * zoom)), 0.0, Color32::from_rgb(color[0], color[1], color[2]));
                }
                Op::Line { x1, y1, x2, y2, width, color } => {
                    p.line_segment([at(*x1, *y1), at(*x2, *y2)], Stroke::new((width * zoom).max(0.5), Color32::from_rgb(color[0], color[1], color[2])));
                }
                Op::Text { x, y, size, bold, color, align, text } => {
                    let a = match align {
                        Align::Left => Align2::LEFT_CENTER,
                        Align::Center => Align2::CENTER_CENTER,
                        Align::Right => Align2::RIGHT_CENTER,
                    };
                    let c = Color32::from_rgb(color[0], color[1], color[2]);
                    let font = FontId::proportional((size * zoom * 0.98).max(4.0));
                    p.text(at(*x, *y), a, text, font.clone(), c);
                    if *bold {
                        p.text(at(*x, *y) + vec2(0.45, 0.0), a, text, font, c);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pdf_is_well_formed() {
        let mut p = Page::default();
        p.ops.push(Op::Text { x: 30.0, y: 30.0, size: 10.0, bold: true, color: [0, 0, 0], align: Align::Left, text: "Categorieën (test)".into() });
        p.ops.push(Op::Frame { x: 30.0, y: 40.0, w: 100.0, h: 12.0 });
        let doc = Doc { width: 841.89, height: 595.28, pages: vec![p.clone(), p] };
        let b = write(&doc, "Test");
        let s = String::from_utf8_lossy(&b);
        assert!(s.starts_with("%PDF-1.4"));
        assert!(s.contains("/Count 2"));
        assert!(s.contains("Categorie\\353n \\(test\\)"));
        assert!(s.trim_end().ends_with("%%EOF"));
        // every xref offset points at an object
        let xref_pos: usize = s.split("startxref\n").nth(1).unwrap().lines().next().unwrap().parse().unwrap();
        assert!(b[xref_pos..].starts_with(b"xref"));
        assert!((text_width("Totaal", 10.0, false) - 27.79).abs() < 0.1);
    }
}
