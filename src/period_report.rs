//! Overzichten / Totalen per periode: options window and the page "Overzicht totalen per categorie per periode"
//! (category tree with group headers and subtotals, one column per period, Gemiddeld and Totaal),
//! laid out like the original's print preview.

use crate::app::App;
use crate::model::*;
use crate::reports::period_key;
use crate::pdf::{fit, Align, Doc, Op, Page, Paper};
use chrono::Local;
use eframe::egui::{self, Align2, Context};
use std::collections::HashMap;
use std::path::PathBuf;

pub const TITLE: &str = "Overzicht totalen per categorie per periode";
const PERIODS: [&str; 3] = ["Maand", "Kwartaal", "Jaar"];
const DESTS: [&str; 3] = ["Scherm (afdrukvoorbeeld)", "PDF-bestand", "CSV-bestand"];
const PAPERS: [Paper; 2] = [Paper::A4, Paper::A3];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Header,
    Line,
    Total,
    Blank,
    Grand,
}

pub struct Row {
    pub label: String,
    pub indent: usize,
    pub kind: Kind,
    pub values: Vec<f64>,
}

impl Row {
    fn total(&self) -> f64 {
        self.values.iter().sum()
    }
}

pub struct Report {
    pub periods: Vec<String>,
    pub rows: Vec<Row>,
    pub created: String,
    pub lines: bool,
    pub average: bool,
}

#[derive(Clone)]
pub struct Opts {
    pub period: u8,
    pub dest: u8,
    pub landscape: bool,
    pub paper: Paper,
    pub file: String,
    pub lines: bool,
    pub average: bool,
    pub hide_empty: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Opts { period: 0, dest: 0, landscape: true, paper: Paper::A4, file: String::new(), lines: true, average: true, hide_empty: true }
    }
}

#[derive(Default)]
pub struct PeriodDlg {
    /// the screen with the table, the course and the rings
    pub screen: crate::period_screen::PeriodScreen,
    pub ask: bool,
    opts: Opts,
    /// the report and its pages as last laid out (paper, landscape)
    preview: Option<(Report, Doc, (Paper, bool))>,
    zoom: f32,
    pub preview_now: bool,
}

/// Rounds like the original (half way goes up): -56,875 becomes -56,87.
pub fn round_up_half(v: f64) -> f64 {
    ((v * 100.0) + 0.5).floor() / 100.0
}

fn label(k: (i32, u32), p: u8) -> String {
    match p {
        0 => format!("{}-{:02}", k.0, k.1),
        1 => format!("{}-K{}", k.0, k.1),
        _ => k.0.to_string(),
    }
}

/// All periods from the first to the last, also the empty ones in between.
pub fn fill(keys: &[(i32, u32)], p: u8) -> Vec<(i32, u32)> {
    let (Some(&first), Some(&last)) = (keys.first(), keys.last()) else { return Vec::new() };
    let per_year = match p {
        0 => 12,
        1 => 4,
        _ => 0,
    };
    let mut out = Vec::new();
    let mut k = first;
    while k <= last {
        out.push(k);
        k = if per_year == 0 {
            (k.0 + 1, 0)
        } else if k.1 >= per_year {
            (k.0 + 1, 1)
        } else {
            (k.0, k.1 + 1)
        };
    }
    out
}

fn is_zero(v: &[f64]) -> bool {
    v.iter().all(|x| x.abs() < 0.005)
}

fn add(a: &mut [f64], b: &[f64]) {
    for (x, y) in a.iter_mut().zip(b) {
        *x += y;
    }
}

/// One category and everything under it. Returns its total per period.
fn node(admin: &Admin, c: usize, depth: usize, sums: &HashMap<String, Vec<f64>>, n: usize, hide: bool, rows: &mut Vec<Row>) -> Vec<f64> {
    let name = admin.categories[c].name.clone();
    let direct = sums.get(&name.to_lowercase()).cloned().unwrap_or_else(|| vec![0.0; n]);
    let children = admin.children(Some(c));
    if children.is_empty() {
        if !(hide && is_zero(&direct)) {
            rows.push(Row { label: name, indent: depth, kind: Kind::Line, values: direct.clone() });
        }
        return direct;
    }
    let start = rows.len();
    rows.push(Row { label: name.clone(), indent: depth, kind: Kind::Header, values: Vec::new() });
    let mut total = vec![0.0; n];
    let mut parts = 0;
    if !(hide && is_zero(&direct)) {
        rows.push(Row { label: name.clone(), indent: depth + 1, kind: Kind::Line, values: direct.clone() });
        parts += 1;
    }
    add(&mut total, &direct);
    for ch in children {
        let before = rows.len();
        let t = node(admin, ch, depth + 1, sums, n, hide, rows);
        if rows.len() > before {
            parts += 1;
        }
        add(&mut total, &t);
    }
    if hide && rows.len() == start + 1 {
        rows.truncate(start);
        return total;
    }
    // a group with only one part would repeat the same total: the original leaves it out
    // (so a group whose only part is one subcategory gets no total line)
    if parts != 1 {
        rows.push(Row { label: format!("Totaal {name}"), indent: depth, kind: Kind::Total, values: total.clone() });
    }
    total
}

pub fn build(app: &App, o: &Opts) -> Report {
    let posted = app.settings.filter_posted;
    let mut keys: Vec<(i32, u32)> = app.shown.iter().map(|&i| period_key(app.admin.transactions[i].filter_date(posted), o.period)).collect();
    keys.sort();
    keys.dedup();
    let keys = fill(&keys, o.period);
    let n = keys.len();
    let index: HashMap<(i32, u32), usize> = keys.iter().enumerate().map(|(k, x)| (*x, k)).collect();
    let mut sums: HashMap<String, Vec<f64>> = HashMap::new();
    for &i in &app.shown {
        let t = &app.admin.transactions[i];
        let Some(&p) = index.get(&period_key(t.filter_date(posted), o.period)) else { continue };
        let mains: Vec<&Split> = t.main_splits().collect();
        if mains.is_empty() {
            sums.entry(String::new()).or_insert_with(|| vec![0.0; n])[p] += t.amount;
        } else {
            for s in mains {
                sums.entry(s.category.to_lowercase()).or_insert_with(|| vec![0.0; n])[p] += s.amount;
            }
        }
    }
    let mut rows = Vec::new();
    for c in app.admin.children(None) {
        let before = rows.len();
        node(&app.admin, c, 0, &sums, n, o.hide_empty, &mut rows);
        if rows.len() > before {
            rows.push(Row { label: String::new(), indent: 0, kind: Kind::Blank, values: Vec::new() });
        }
    }
    // categories that are not in the tree, and transactions without a category
    let known: std::collections::HashSet<String> = app.admin.categories.iter().map(|c| c.name.to_lowercase()).collect();
    let mut rest: Vec<(&String, &Vec<f64>)> = sums.iter().filter(|(k, _)| !k.is_empty() && !known.contains(*k)).collect();
    rest.sort_by(|a, b| a.0.cmp(b.0));
    let mut extra = false;
    for (k, v) in rest {
        if !(o.hide_empty && is_zero(v)) {
            let name = app.admin.transactions.iter().flat_map(|t| t.splits.iter()).find(|s| s.category.to_lowercase() == *k).map(|s| s.category.clone()).unwrap_or_else(|| k.clone());
            rows.push(Row { label: name, indent: 0, kind: Kind::Line, values: v.clone() });
            extra = true;
        }
    }
    if let Some(v) = sums.get("") {
        if !(o.hide_empty && is_zero(v)) {
            rows.push(Row { label: app.settings.unknown_cat_text.clone(), indent: 0, kind: Kind::Line, values: v.clone() });
            extra = true;
        }
    }
    if extra {
        rows.push(Row { label: String::new(), indent: 0, kind: Kind::Blank, values: Vec::new() });
    }
    let mut grand = vec![0.0; n];
    for v in sums.values() {
        add(&mut grand, v);
    }
    rows.push(Row { label: "Totaal".into(), indent: 0, kind: Kind::Grand, values: grand });
    Report {
        periods: keys.iter().map(|k| label(*k, o.period)).collect(),
        rows,
        created: Local::now().format("%d/%m/%Y %H:%M").to_string(),
        lines: o.lines,
        average: o.average,
    }
}

fn cell(v: f64) -> String {
    if v.abs() < 0.005 {
        String::new()
    } else {
        fmt_amount(v)
    }
}

impl Report {
    /// Value columns of a row: periods, then Gemiddeld (when chosen) and Totaal.
    fn columns(&self, r: &Row) -> Vec<String> {
        if r.values.is_empty() {
            return vec![String::new(); self.periods.len() + if self.average { 2 } else { 1 }];
        }
        let mut out: Vec<String> = r.values.iter().map(|v| cell(*v)).collect();
        let total = r.total();
        if self.average {
            out.push(cell(round_up_half(total / self.periods.len().max(1) as f64)));
        }
        out.push(cell(total));
        out
    }

    fn header(&self) -> Vec<String> {
        let mut h = vec!["Categorie".to_string()];
        h.extend(self.periods.iter().cloned());
        if self.average {
            h.push("Gemiddeld".into());
        }
        h.push("Totaal".into());
        h
    }

    pub fn to_csv(&self) -> String {
        let mut out = String::from("\u{feff}");
        out.push_str(&self.header().join(";"));
        out.push('\n');
        for r in &self.rows {
            if r.kind == Kind::Blank {
                out.push('\n');
                continue;
            }
            let label = format!("{}{}", "  ".repeat(r.indent), r.label);
            let label = if label.contains(';') { format!("\"{label}\"") } else { label };
            out.push_str(&label);
            for c in self.columns(r) {
                out.push(';');
                out.push_str(&c);
            }
            out.push('\n');
        }
        out
    }

    /// The printed pages (A4 or A3, portrait or landscape) used for both the preview and the PDF.
    /// When there are too many periods for one page width, the columns continue on extra pages.
    pub fn layout(&self, paper: Paper, landscape: bool, neg: [u8; 3], pos: [u8; 3]) -> Doc {
        let (mut w, mut h) = paper.size();
        if landscape {
            std::mem::swap(&mut w, &mut h);
        }
        let margin = 30.0;
        let usable = w - 2.0 * margin;
        let header = self.header();
        let ncols = header.len() - 1;
        let (label_w0, val_w0) = (140.0, 50.0);
        let full = label_w0 + val_w0 * ncols as f32;
        let min_scale = 0.8;
        let scale = (usable / full).min(1.25).max(min_scale);
        let (label_w, val_w) = (label_w0 * scale, val_w0 * scale);
        let size = 8.0 * scale;
        let row_h = 12.0 * scale;
        // column groups that fit on one page width
        let per = (((usable - label_w) / val_w).floor() as usize).max(1);
        let groups: Vec<Vec<usize>> = (0..ncols).collect::<Vec<_>>().chunks(per).map(|c| c.to_vec()).collect();
        let black = [0, 0, 0];
        let top = margin + 22.0;
        let bottom = h - margin - 14.0;
        let mut pages: Vec<Page> = Vec::new();
        for group in &groups {
            let table_w = label_w + val_w * group.len() as f32;
            let mut page = Page::default();
            let mut y = 0.0;
            let mut first = true;
            let new_page = |page: &mut Page| -> f32 {
                page.ops.push(Op::Text { x: margin, y: margin + 6.0, size: 10.0, bold: true, color: black, align: Align::Left, text: "BankTrans2".into() });
                page.ops.push(Op::Text { x: w / 2.0, y: margin + 6.0, size: 10.0, bold: false, color: black, align: Align::Center, text: TITLE.into() });
                page.ops.push(Op::Text { x: w - margin, y: margin + 6.0, size: 9.0, bold: false, color: black, align: Align::Right, text: self.created.clone() });
                // column header row
                page.ops.push(Op::Fill { x: margin, y: top, w: table_w, h: row_h, gray: 0.78 });
                let mut x = margin;
                page.ops.push(Op::Text { x: x + 3.0, y: top + row_h / 2.0, size, bold: true, color: black, align: Align::Left, text: header[0].clone() });
                if self.lines {
                    page.ops.push(Op::Frame { x, y: top, w: label_w, h: row_h });
                }
                x += label_w;
                for &c in group {
                    let t = fit(&header[c + 1], size, true, val_w - 4.0);
                    page.ops.push(Op::Text { x: x + val_w - 3.0, y: top + row_h / 2.0, size, bold: true, color: black, align: Align::Right, text: t });
                    if self.lines {
                        page.ops.push(Op::Frame { x, y: top, w: val_w, h: row_h });
                    }
                    x += val_w;
                }
                top + row_h
            };
            for row in &self.rows {
                if first || y + row_h > bottom {
                    if !first {
                        pages.push(std::mem::take(&mut page));
                    }
                    y = new_page(&mut page);
                    first = false;
                    if row.kind == Kind::Blank {
                        continue;
                    }
                }
                if row.kind == Kind::Blank {
                    y += row_h * 0.7;
                    continue;
                }
                let cols = self.columns(row);
                let bold = row.kind == Kind::Grand;
                let indent = row.indent as f32 * 9.0 * scale;
                let label = fit(&row.label, size, bold, label_w - 6.0 - indent);
                page.ops.push(Op::Text { x: margin + 3.0 + indent, y: y + row_h / 2.0, size, bold, color: black, align: Align::Left, text: label });
                if self.lines {
                    page.ops.push(Op::Frame { x: margin, y, w: label_w, h: row_h });
                }
                let mut x = margin + label_w;
                for &c in group {
                    let v = &cols[c];
                    if !v.is_empty() {
                        let color = if v.starts_with('-') { neg } else { pos };
                        page.ops.push(Op::Text { x: x + val_w - 3.0, y: y + row_h / 2.0, size, bold, color, align: Align::Right, text: v.clone() });
                    }
                    if self.lines {
                        page.ops.push(Op::Frame { x, y, w: val_w, h: row_h });
                    }
                    x += val_w;
                }
                y += row_h;
            }
            pages.push(page);
        }
        let n = pages.len();
        for (k, p) in pages.iter_mut().enumerate() {
            p.ops.push(Op::Text { x: w / 2.0, y: h - margin + 6.0, size: 8.0, bold: false, color: black, align: Align::Center, text: format!("Pagina {} van {n}", k + 1) });
        }
        Doc { width: w, height: h, pages }
    }
}

impl PeriodDlg {
    pub fn show(&mut self, app: &mut App, ctx: &Context) {
        if self.screen.show(app, ctx) {
            // Afdrukken on the screen: the print options with the same period
            self.opts.period = self.screen.period;
            self.ask = true;
        }
        if self.preview_now {
            self.preview_now = false;
            let report = build(app, &self.opts);
            let key = (self.opts.paper, self.opts.landscape);
            let doc = report.layout(key.0, key.1, app.settings.color_neg, app.settings.color_pos);
            self.preview = Some((report, doc, key));
        }
        if self.ask {
            self.options(app, ctx);
        }
        if self.preview.is_some() {
            self.preview_window(app, ctx);
        }
    }

    fn options(&mut self, app: &mut App, ctx: &Context) {
        let mut result: Option<bool> = None;
        let o = &mut self.opts;
        egui::Window::new("Overzicht totalen per periode").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            egui::Grid::new("pr_opts").num_columns(2).spacing([20.0, 6.0]).show(ui, |ui| {
                ui.label("Periode");
                egui::ComboBox::from_id_salt("pr_period").width(240.0).selected_text(PERIODS[o.period as usize]).show_ui(ui, |ui| {
                    for (k, n) in PERIODS.iter().enumerate() {
                        ui.selectable_value(&mut o.period, k as u8, *n);
                    }
                });
                ui.end_row();
                ui.label("Bestemming");
                egui::ComboBox::from_id_salt("pr_dest").width(240.0).selected_text(DESTS[o.dest as usize]).show_ui(ui, |ui| {
                    for (k, n) in DESTS.iter().enumerate() {
                        ui.selectable_value(&mut o.dest, k as u8, *n);
                    }
                });
                ui.end_row();
                ui.label("Oriëntatie");
                egui::ComboBox::from_id_salt("pr_orient").width(240.0).selected_text(if o.landscape { "Landschap" } else { "Portret" }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut o.landscape, true, "Landschap");
                    ui.selectable_value(&mut o.landscape, false, "Portret");
                });
                ui.end_row();
                ui.label("Papierformaat");
                egui::ComboBox::from_id_salt("pr_paper").width(240.0).selected_text(o.paper.name()).show_ui(ui, |ui| {
                    for p in PAPERS {
                        ui.selectable_value(&mut o.paper, p, p.name());
                    }
                });
                ui.end_row();
                ui.label("Bestandsnaam");
                ui.horizontal(|ui| {
                    ui.add_enabled(o.dest != 0, egui::TextEdit::singleline(&mut o.file).desired_width(210.0));
                    if ui.add_enabled(o.dest != 0, egui::Button::new("...")).clicked() {
                        let (name, ext) = if o.dest == 1 { ("Totalen per periode.pdf", "pdf") } else { ("Totalen per periode.csv", "csv") };
                        if let Some(p) = rfd::FileDialog::new().add_filter(ext, &[ext]).set_file_name(name).save_file() {
                            o.file = p.to_string_lossy().to_string();
                        }
                    }
                });
                ui.end_row();
                ui.label("Omlijning");
                ui.checkbox(&mut o.lines, "");
                ui.end_row();
                ui.label("Gemiddelde");
                ui.checkbox(&mut o.average, "");
                ui.end_row();
                ui.label("Verberg categorieën zonder bedrag");
                ui.checkbox(&mut o.hide_empty, "");
                ui.end_row();
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    result = Some(true);
                }
                if ui.button("Annuleren").clicked() {
                    result = Some(false);
                }
            });
        });
        match result {
            Some(true) => {
                self.ask = false;
                let report = build(app, &self.opts);
                match self.opts.dest {
                    0 => {
                        let key = (self.opts.paper, self.opts.landscape);
                        let doc = report.layout(key.0, key.1, app.settings.color_neg, app.settings.color_pos);
                        self.preview = Some((report, doc, key));
                    }
                    d => {
                        let ext = if d == 1 { "pdf" } else { "csv" };
                        let mut path = PathBuf::from(self.opts.file.trim());
                        if self.opts.file.trim().is_empty() {
                            match rfd::FileDialog::new().add_filter(ext, &[ext]).set_file_name(format!("Totalen per periode.{ext}")).save_file() {
                                Some(p) => path = p,
                                None => return,
                            }
                        }
                        if path.extension().is_none() {
                            path.set_extension(ext);
                        }
                        write_report(app, &report, &path, d == 1, &self.opts);
                    }
                }
            }
            Some(false) => self.ask = false,
            None => {}
        }
    }


    fn preview_window(&mut self, app: &mut App, ctx: &Context) {
        let mut open = true;
        let mut action: Option<u8> = None;
        if self.zoom <= 0.0 {
            self.zoom = 100.0;
        }
        let screen = ctx.content_rect();
        let size = [(screen.width() - 40.0).min(1200.0), (screen.height() - 60.0).min(900.0)];
        let (paper, landscape) = (&mut self.opts.paper, &mut self.opts.landscape);
        let zoom = &mut self.zoom;
        let (_, doc, _) = self.preview.as_ref().unwrap();
        crate::app::popup(concat!(file!(), line!()), egui::Window::new("Afdrukvoorbeeld").open(&mut open).default_size(size).max_size(size)).show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.button("🖨 Afdrukken...").on_hover_text("Kies een printer en druk af op het gekozen papier").clicked() {
                    action = Some(3);
                }
                if ui.button("Opslaan als PDF...").on_hover_text("Bewaar als PDF en open het bestand; daar kan het afgedrukt worden").clicked() {
                    action = Some(1);
                }
                if ui.button("Opslaan als CSV...").clicked() {
                    action = Some(2);
                }
                if ui.button("Opties...").clicked() {
                    action = Some(0);
                }
                ui.separator();
                ui.label("Papier");
                egui::ComboBox::from_id_salt("pv_paper").width(60.0).selected_text(paper.name()).show_ui(ui, |ui| {
                    for p in PAPERS {
                        ui.selectable_value(paper, p, p.name());
                    }
                });
                egui::ComboBox::from_id_salt("pv_orient").width(100.0).selected_text(if *landscape { "Landschap" } else { "Portret" }).show_ui(ui, |ui| {
                    ui.selectable_value(landscape, true, "Landschap");
                    ui.selectable_value(landscape, false, "Portret");
                });
                ui.separator();
                ui.label("Zoom");
                ui.add(egui::Slider::new(zoom, 40.0..=250.0).suffix(" %").integer());
                ui.separator();
                ui.label(format!("{} pagina('s)", doc.pages.len()));
            });
            ui.separator();
            egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                crate::pdf::preview(ui, doc, *zoom / 100.0 * 96.0 / 72.0);
            });
        });
        let key = (self.opts.paper, self.opts.landscape);
        if let Some((report, doc, k)) = self.preview.as_mut() {
            if *k != key {
                *doc = report.layout(key.0, key.1, app.settings.color_neg, app.settings.color_pos);
                *k = key;
            }
        }
        match action {
            Some(0) => {
                self.ask = true;
                self.preview = None;
            }
            Some(3) => {
                if let Some((_, doc, _)) = self.preview.as_ref() {
                    crate::print::print_or_tell(app, doc, self.opts.paper, self.opts.landscape, TITLE);
                }
            }
            Some(d) => {
                let ext = if d == 1 { "pdf" } else { "csv" };
                if let Some(mut p) = rfd::FileDialog::new().add_filter(ext, &[ext]).set_file_name(format!("Totalen per periode.{ext}")).save_file() {
                    if p.extension().is_none() {
                        p.set_extension(ext);
                    }
                    let (r, _, _) = self.preview.as_ref().unwrap();
                    write_report(app, r, &p, d == 1, &self.opts);
                }
            }
            None => {}
        }
        if !open {
            self.preview = None;
        }
    }
}

fn write_report(app: &mut App, r: &Report, path: &std::path::Path, pdf: bool, o: &Opts) {
    let bytes = if pdf {
        let doc = r.layout(o.paper, o.landscape, app.settings.color_neg, app.settings.color_pos);
        crate::pdf::write(&doc, TITLE)
    } else {
        r.to_csv().into_bytes()
    };
    match std::fs::write(path, bytes) {
        Ok(()) => {
            if pdf {
                crate::app::open_with_system(path);
            } else {
                app.info("Overzicht", format!("Opgeslagen: {}", path.display()));
            }
        }
        Err(e) => app.info("Overzicht", format!("Opslaan mislukt: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rounding_and_periods() {
        assert_eq!(fmt_amount(round_up_half(-455.0 / 8.0)), "-56,87");
        assert_eq!(fmt_amount(round_up_half(-2338.85 / 8.0)), "-292,36");
        assert_eq!(fill(&[(2025, 11), (2026, 2)], 0), vec![(2025, 11), (2025, 12), (2026, 1), (2026, 2)]);
        assert_eq!(fill(&[(2025, 4), (2026, 1)], 1).len(), 2);
        assert_eq!(fill(&[(2024, 0), (2026, 0)], 2).len(), 3);
    }

    /// Writes shots/totalen.pdf (made-up numbers) to look at the page layout.
    #[test]
    fn sample_pdf() {
        let periods: Vec<String> = (1..=12).map(|m| format!("2026-{m:02}")).collect();
        let mut rows = Vec::new();
        for g in 0..9 {
            rows.push(Row { label: format!("Groep {g}"), indent: 0, kind: Kind::Header, values: Vec::new() });
            for c in 0..6 {
                let v: Vec<f64> = (0..12).map(|m| if (m + c) % 3 == 0 { 0.0 } else { -12.5 * (m + c + g) as f64 + if c == 0 { 2500.0 } else { 0.0 } }).collect();
                rows.push(Row { label: format!("Categorie {g}.{c} met een lange naam (é)"), indent: 1, kind: Kind::Line, values: v });
            }
            rows.push(Row { label: format!("Totaal Groep {g}"), indent: 0, kind: Kind::Total, values: vec![-100.0; 12] });
            rows.push(Row { label: String::new(), indent: 0, kind: Kind::Blank, values: Vec::new() });
        }
        rows.push(Row { label: "Totaal".into(), indent: 0, kind: Kind::Grand, values: vec![1234.56; 12] });
        let r = Report { periods, rows, created: "21/12/2026 10:00".into(), lines: true, average: true };
        let doc = r.layout(Paper::A4, true, [200, 0, 0], [0, 0, 200]);
        assert!(doc.pages.len() >= 2);
        let _ = std::fs::create_dir_all("shots");
        std::fs::write("shots/totalen.pdf", crate::pdf::write(&doc, TITLE)).unwrap();
        let a3 = r.layout(Paper::A3, false, [200, 0, 0], [0, 0, 200]);
        assert!(a3.width > 800.0 && a3.height > 1100.0);
    }
}
