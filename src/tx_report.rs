//! Overzichten / Overzicht transacties: options window like the original (column selection with
//! order, width in mm and wrapping; destination, orientation, grouping per category, split
//! transactions, extra categories, lines) and the printed list of the transactions in the filter.

use crate::app::{App, CHECK_COLS, COLS, RIGHT_COLS};
use crate::model::*;
use crate::pdf::{fit, text_width, Align, Doc, Op, Page, Paper};
use chrono::Local;
use eframe::egui::{self, Align2, Context, RichText};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

pub const TITLE: &str = "Overzicht transacties";
const DESTS: [&str; 3] = ["Scherm (afdrukvoorbeeld)", "Bestand (pdf)", "Bestand (csv)"];
const PAPERS: [Paper; 2] = [Paper::A4, Paper::A3];
/// Columns whose text can be long: these can get a fixed width and wrap over more lines.
pub const TEXT_COLS: [usize; 6] = [2, 4, 8, 9, 17, 21];
/// Amount columns that are coloured.
const AMOUNT_COLS: [usize; 3] = [5, 14, 15];
const MIN_MM: f32 = 10.0;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct TxOpts {
    /// the chosen columns, in print order
    pub order: Vec<usize>,
    /// fixed width in mm per column (only text columns)
    pub width_mm: BTreeMap<usize, f32>,
    /// columns whose text wraps over more lines
    pub wrap: Vec<usize>,
    pub dest: u8,
    pub landscape: bool,
    /// 0 = A4, 1 = A3
    pub paper: u8,
    pub file: String,
    pub group: bool,
    pub split: bool,
    pub extra: bool,
    pub lines: bool,
}

impl Default for TxOpts {
    fn default() -> Self {
        TxOpts {
            order: vec![0, 1, 2, 5, 8],
            width_mm: BTreeMap::new(),
            wrap: vec![2],
            dest: 0,
            landscape: false,
            paper: 0,
            file: String::new(),
            group: false,
            split: false,
            extra: false,
            lines: true,
        }
    }
}

impl TxOpts {
    fn paper(&self) -> Paper {
        if self.paper == 1 {
            Paper::A3
        } else {
            Paper::A4
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// a category heading (grouped)
    Group,
    Line,
    /// "Totaal <categorie>"
    Sub,
    Blank,
    Grand,
}

pub struct Row {
    pub kind: Kind,
    /// for Line: one text per column; for Group/Sub/Grand: the label in [0]
    pub cells: Vec<String>,
    pub amount: f64,
}

pub struct Report {
    pub cols: Vec<usize>,
    pub rows: Vec<Row>,
    pub created: String,
    pub count: usize,
}

/// One printed line: a transaction, or one split part of it.
struct Item {
    i: usize,
    split: Option<Split>,
}

fn item_cell(app: &App, it: &Item, c: usize) -> String {
    let t = &app.admin.transactions[it.i];
    if CHECK_COLS.contains(&c) {
        return if app.check_value(it.i, c) { "Ja".into() } else { String::new() };
    }
    match (&it.split, c) {
        (Some(s), 5) => fmt_amount(s.amount),
        (Some(s), 8) => if s.category.is_empty() { app.settings.unknown_cat_text.clone() } else { s.category.clone() },
        (Some(s), 9) if !s.remarks.is_empty() && s.remarks != SPLIT_REST => s.remarks.clone(),
        (None, 8) => {
            let c = t.category_text();
            if c.is_empty() { app.settings.unknown_cat_text.clone() } else { c }
        }
        _ => app.cell(it.i, c),
    }
}

fn item_amount(app: &App, it: &Item) -> f64 {
    it.split.as_ref().map(|s| s.amount).unwrap_or(app.admin.transactions[it.i].amount)
}

pub fn build(app: &App, o: &TxOpts) -> Report {
    let cols: Vec<usize> = o.order.iter().copied().filter(|c| *c < COLS.len()).collect();
    let line = |it: &Item| Row { kind: Kind::Line, cells: cols.iter().map(|&c| item_cell(app, it, c)).collect(), amount: item_amount(app, it) };
    let mut rows = Vec::new();
    // the main parts of each transaction; a transaction is split into its parts when asked, and always
    // when grouping per category (else its amount would count fully under one category)
    let mut main: Vec<Item> = Vec::new();
    let mut extra: Vec<Item> = Vec::new();
    for &i in &app.shown {
        let t = &app.admin.transactions[i];
        let parts: Vec<&Split> = t.main_splits().collect();
        if (o.split || o.group) && parts.len() > 1 {
            main.extend(parts.into_iter().map(|s| Item { i, split: Some(s.clone()) }));
        } else if o.group && parts.len() == 1 {
            main.push(Item { i, split: Some(parts[0].clone()) });
        } else {
            main.push(Item { i, split: None });
        }
        if o.group && o.extra {
            extra.extend(t.extra_splits().map(|s| Item { i, split: Some(Split { extra: true, ..s.clone() }) }));
        }
    }
    let total: f64 = main.iter().map(|it| item_amount(app, it)).sum();
    if o.group {
        let name = |it: &Item| it.split.as_ref().map(|s| s.category.clone()).unwrap_or_default();
        let mut groups: HashMap<String, Vec<Item>> = HashMap::new();
        for it in main.into_iter().chain(extra) {
            groups.entry(name(&it).to_lowercase()).or_default().push(it);
        }
        // category tree order, then categories not in the tree, then the ones without a category
        let mut keys: Vec<String> = app.admin.tree_order().into_iter().map(|(c, _)| app.admin.categories[c].name.to_lowercase()).filter(|k| groups.contains_key(k)).collect();
        let mut rest: Vec<String> = groups.keys().filter(|k| !k.is_empty() && !keys.contains(k)).cloned().collect();
        rest.sort();
        keys.extend(rest);
        if groups.contains_key("") {
            keys.push(String::new());
        }
        for k in keys {
            let list = &groups[&k];
            let label = if k.is_empty() { app.settings.unknown_cat_text.clone() } else { name(&list[0]) };
            rows.push(Row { kind: Kind::Group, cells: vec![label.clone()], amount: 0.0 });
            let mut sub = 0.0;
            for it in list {
                rows.push(line(it));
                sub += item_amount(app, it);
            }
            rows.push(Row { kind: Kind::Sub, cells: vec![format!("Totaal {label}")], amount: sub });
            rows.push(Row { kind: Kind::Blank, cells: Vec::new(), amount: 0.0 });
        }
    } else {
        for it in &main {
            rows.push(line(it));
        }
    }
    rows.push(Row { kind: Kind::Grand, cells: vec!["Totaal".into()], amount: total });
    Report { cols, rows, created: Local::now().format("%d/%m/%Y %H:%M").to_string(), count: app.shown.len() }
}

/// Breaks a text into lines of at most `max` points; long words are cut.
pub fn wrap_text(text: &str, size: f32, bold: bool, max: f32) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let candidate = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if text_width(&candidate, size, bold) <= max {
            cur = candidate;
            continue;
        }
        if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        // a word wider than the column: cut it
        let mut piece = String::new();
        for ch in word.chars() {
            let next = format!("{piece}{ch}");
            if text_width(&next, size, bold) > max && !piece.is_empty() {
                out.push(std::mem::take(&mut piece));
                piece.push(ch);
            } else {
                piece = next;
            }
        }
        cur = piece;
    }
    if !cur.is_empty() || out.is_empty() {
        out.push(cur);
    }
    out
}

impl Report {
    fn amount_col(&self) -> Option<usize> {
        self.cols.iter().position(|&c| c == 5)
    }

    pub fn to_csv(&self) -> String {
        let q = |s: &str| if s.contains(';') || s.contains('"') || s.contains('\n') { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() };
        let mut out = String::from("\u{feff}");
        out.push_str(&self.cols.iter().map(|&c| q(COLS[c])).collect::<Vec<_>>().join(";"));
        out.push('\n');
        let n = self.cols.len();
        for r in &self.rows {
            let mut cells = vec![String::new(); n.max(1)];
            match r.kind {
                Kind::Line => cells = r.cells.clone(),
                Kind::Blank => {}
                Kind::Group => cells[0] = r.cells[0].clone(),
                Kind::Sub | Kind::Grand => {
                    cells[0] = r.cells[0].clone();
                    match self.amount_col() {
                        Some(a) if a > 0 => cells[a] = fmt_amount(r.amount),
                        _ => cells[0] = format!("{}: {}", r.cells[0], fmt_amount(r.amount)),
                    }
                }
            }
            out.push_str(&cells.iter().map(|s| q(s)).collect::<Vec<_>>().join(";"));
            out.push('\n');
        }
        out
    }

    /// Column widths in points: a fixed width in mm where set, else as wide as the widest text.
    /// Too wide for the page: the narrow columns keep their width and the widest share what is left.
    fn widths(&self, o: &TxOpts, usable: f32, size: f32) -> Vec<f32> {
        let mut natural: Vec<f32> = Vec::new();
        let mut fixed: Vec<bool> = Vec::new();
        for (k, &c) in self.cols.iter().enumerate() {
            if let Some(mm) = o.width_mm.get(&c).filter(|_| TEXT_COLS.contains(&c)) {
                natural.push(mm.max(MIN_MM) * 72.0 / 25.4);
                fixed.push(true);
                continue;
            }
            let mut w = text_width(COLS[c], size, true);
            for r in self.rows.iter().filter(|r| r.kind == Kind::Line) {
                w = w.max(text_width(&r.cells[k], size, false));
            }
            if k == 0 {
                for r in self.rows.iter().filter(|r| r.kind != Kind::Line && !r.cells.is_empty()) {
                    // group labels may run into the next columns; keep the first column readable
                    w = w.max(text_width(&r.cells[0], size, true).min(120.0));
                }
            }
            natural.push(w + 6.0);
            fixed.push(false);
        }
        let fixed_sum: f32 = natural.iter().zip(&fixed).filter(|(_, f)| **f).map(|(w, _)| *w).sum();
        let flex_sum: f32 = natural.iter().zip(&fixed).filter(|(_, f)| !**f).map(|(w, _)| *w).sum();
        if fixed_sum + flex_sum <= usable {
            return natural;
        }
        if fixed_sum >= usable * 0.9 {
            // fixed widths alone are too wide: scale everything down
            let f = usable / (fixed_sum + flex_sum);
            return natural.iter().map(|w| w * f).collect();
        }
        let mut out = natural.clone();
        let mut order: Vec<usize> = (0..natural.len()).filter(|&k| !fixed[k]).collect();
        order.sort_by(|a, b| natural[*a].total_cmp(&natural[*b]));
        let mut left = usable - fixed_sum;
        let mut n = order.len();
        for k in order {
            let share = left / n as f32;
            out[k] = natural[k].min(share).max(18.0);
            left -= out[k];
            n -= 1;
        }
        out
    }

    pub fn layout(&self, o: &TxOpts, neg: [u8; 3], pos: [u8; 3]) -> Doc {
        let (mut w, mut h) = o.paper().size();
        if o.landscape {
            std::mem::swap(&mut w, &mut h);
        }
        let margin = 30.0;
        let usable = w - 2.0 * margin;
        let size = 8.0;
        let line_h = 10.0;
        let pad = 2.0;
        let widths = self.widths(o, usable, size);
        let table_w: f32 = widths.iter().sum();
        let black = [0, 0, 0];
        let top = margin + 22.0;
        let bottom = h - margin - 14.0;
        let amount_col = self.amount_col();
        let mut pages: Vec<Page> = Vec::new();
        let mut page = Page::default();
        let header_h = line_h + 2.0 * pad;
        let new_page = |page: &mut Page| -> f32 {
            page.ops.push(Op::Text { x: margin, y: margin + 6.0, size: 10.0, bold: true, color: black, align: Align::Left, text: "BankTrans2".into() });
            page.ops.push(Op::Text { x: w / 2.0, y: margin + 6.0, size: 10.0, bold: false, color: black, align: Align::Center, text: TITLE.into() });
            page.ops.push(Op::Text { x: w - margin, y: margin + 6.0, size: 9.0, bold: false, color: black, align: Align::Right, text: self.created.clone() });
            page.ops.push(Op::Fill { x: margin, y: top, w: table_w, h: header_h, gray: 0.78 });
            let mut x = margin;
            for (k, &c) in self.cols.iter().enumerate() {
                let cw = widths[k];
                let t = fit(COLS[c], size, true, cw - 4.0);
                if RIGHT_COLS.contains(&c) {
                    page.ops.push(Op::Text { x: x + cw - 3.0, y: top + header_h / 2.0, size, bold: true, color: black, align: Align::Right, text: t });
                } else {
                    page.ops.push(Op::Text { x: x + 3.0, y: top + header_h / 2.0, size, bold: true, color: black, align: Align::Left, text: t });
                }
                if o.lines {
                    page.ops.push(Op::Frame { x, y: top, w: cw, h: header_h });
                }
                x += cw;
            }
            top + header_h
        };
        let mut y = new_page(&mut page);
        let mut on_page = 0;
        for r in &self.rows {
            if r.kind == Kind::Blank {
                if on_page > 0 {
                    y += line_h * 0.6;
                }
                continue;
            }
            // the texts of this row, wrapped where asked
            let cells: Vec<Vec<String>> = if r.kind == Kind::Line {
                self.cols
                    .iter()
                    .enumerate()
                    .map(|(k, &c)| if o.wrap.contains(&c) && TEXT_COLS.contains(&c) { wrap_text(&r.cells[k], size, false, widths[k] - 6.0) } else { vec![fit(&r.cells[k], size, false, widths[k] - 6.0)] })
                    .collect()
            } else {
                Vec::new()
            };
            let n_lines = cells.iter().map(|c| c.len()).max().unwrap_or(1).max(1);
            let row_h = n_lines as f32 * line_h + 2.0 * pad;
            if y + row_h > bottom && on_page > 0 {
                pages.push(std::mem::take(&mut page));
                y = new_page(&mut page);
                on_page = 0;
            }
            on_page += 1;
            let bold = r.kind != Kind::Line;
            match r.kind {
                Kind::Group => {
                    page.ops.push(Op::Fill { x: margin, y, w: table_w, h: row_h, gray: 0.9 });
                    page.ops.push(Op::Text { x: margin + 3.0, y: y + row_h / 2.0, size, bold, color: black, align: Align::Left, text: fit(&r.cells[0], size, true, table_w - 6.0) });
                    if o.lines {
                        page.ops.push(Op::Frame { x: margin, y, w: table_w, h: row_h });
                    }
                }
                Kind::Sub | Kind::Grand => {
                    if r.kind == Kind::Grand {
                        page.ops.push(Op::Fill { x: margin, y, w: table_w, h: row_h, gray: 0.85 });
                    }
                    let color = if r.amount < -0.0049 { neg } else { pos };
                    match amount_col {
                        Some(a) if a > 0 => {
                            let label_w: f32 = widths[..a].iter().sum();
                            page.ops.push(Op::Text { x: margin + 3.0, y: y + row_h / 2.0, size, bold, color: black, align: Align::Left, text: fit(&r.cells[0], size, true, label_w - 6.0) });
                            let ax: f32 = margin + label_w + widths[a];
                            page.ops.push(Op::Text { x: ax - 3.0, y: y + row_h / 2.0, size, bold, color, align: Align::Right, text: fmt_amount(r.amount) });
                        }
                        _ => {
                            page.ops.push(Op::Text { x: margin + 3.0, y: y + row_h / 2.0, size, bold, color: black, align: Align::Left, text: format!("{}: {}", r.cells[0], fmt_amount(r.amount)) });
                        }
                    }
                    if o.lines {
                        page.ops.push(Op::Frame { x: margin, y, w: table_w, h: row_h });
                    }
                }
                Kind::Line => {
                    let mut x = margin;
                    for (k, &c) in self.cols.iter().enumerate() {
                        let cw = widths[k];
                        let color = if AMOUNT_COLS.contains(&c) {
                            match parse_amount_nl(&r.cells[k]) {
                                Some(v) if v < -0.0049 => neg,
                                Some(_) => pos,
                                None => black,
                            }
                        } else {
                            black
                        };
                        for (j, text) in cells[k].iter().enumerate() {
                            let ty = y + pad + line_h * (j as f32 + 0.5);
                            if RIGHT_COLS.contains(&c) {
                                page.ops.push(Op::Text { x: x + cw - 3.0, y: ty, size, bold: false, color, align: Align::Right, text: text.clone() });
                            } else {
                                page.ops.push(Op::Text { x: x + 3.0, y: ty, size, bold: false, color, align: Align::Left, text: text.clone() });
                            }
                        }
                        if o.lines {
                            page.ops.push(Op::Frame { x, y, w: cw, h: row_h });
                        }
                        x += cw;
                    }
                }
                Kind::Blank => {}
            }
            y += row_h;
        }
        pages.push(page);
        let n = pages.len();
        for (k, p) in pages.iter_mut().enumerate() {
            p.ops.push(Op::Text { x: w / 2.0, y: h - margin + 6.0, size: 8.0, bold: false, color: black, align: Align::Center, text: format!("Pagina {} van {n}", k + 1) });
        }
        Doc { width: w, height: h, pages }
    }
}

#[derive(Default)]
pub struct TxDlg {
    pub ask: bool,
    opts: Option<TxOpts>,
    preview: Option<(Report, Doc, (u8, bool))>,
    zoom: f32,
    pub preview_now: bool,
}

impl TxDlg {
    pub fn show(&mut self, app: &mut App, ctx: &Context) {
        if self.opts.is_none() {
            self.opts = Some(app.settings.tx_report.clone());
        }
        if self.preview_now {
            self.preview_now = false;
            self.make_preview(app);
        }
        if self.ask {
            self.options(app, ctx);
        }
        if self.preview.is_some() {
            self.preview_window(app, ctx);
        }
    }

    fn make_preview(&mut self, app: &App) {
        let o = self.opts.clone().unwrap_or_default();
        let report = build(app, &o);
        let doc = report.layout(&o, app.settings.color_neg, app.settings.color_pos);
        self.preview = Some((report, doc, (o.paper, o.landscape)));
    }

    fn options(&mut self, app: &mut App, ctx: &Context) {
        let mut result: Option<bool> = None;
        let o = self.opts.as_mut().unwrap();
        egui::Window::new(TITLE).id(egui::Id::new("tx_report_opts")).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_width(600.0);
            ui.label(RichText::new("Kolomselectie").strong());
            ui.horizontal(|ui| {
                if ui.button("Kolommen van de tabel").on_hover_text("Neem de zichtbare kolommen van de transactietabel over, in dezelfde volgorde").clicked() {
                    o.order = crate::table::visible_columns(app);
                }
                if ui.button("Geen kolommen").clicked() {
                    o.order.clear();
                }
                ui.weak("Aanvinken bepaalt de volgorde.");
            });
            egui::Frame::group(ui.style()).show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("txr_cols").max_height(300.0).show(ui, |ui| {
                    egui::Grid::new("txr_grid").striped(true).num_columns(4).min_col_width(60.0).spacing([16.0, 3.0]).show(ui, |ui| {
                        ui.strong("Kolom");
                        ui.strong("Volgorde");
                        ui.strong(format!("Breedte (in mm, min. {MIN_MM:.0})"));
                        ui.strong("Afbreken");
                        ui.end_row();
                        for c in 0..COLS.len() {
                            ui.label(COLS[c]);
                            let pos = o.order.iter().position(|&x| x == c);
                            let mut on = pos.is_some();
                            ui.horizontal(|ui| {
                                if ui.checkbox(&mut on, "").changed() {
                                    if on {
                                        o.order.push(c);
                                    } else {
                                        o.order.retain(|&x| x != c);
                                    }
                                }
                                if let Some(p) = o.order.iter().position(|&x| x == c) {
                                    ui.label((p + 1).to_string());
                                }
                            });
                            if TEXT_COLS.contains(&c) {
                                ui.add_enabled_ui(on, |ui| {
                                    ui.horizontal(|ui| {
                                        let mut fixed = o.width_mm.contains_key(&c);
                                        if ui.checkbox(&mut fixed, "").changed() {
                                            if fixed {
                                                o.width_mm.insert(c, 50.0);
                                            } else {
                                                o.width_mm.remove(&c);
                                            }
                                        }
                                        if let Some(mm) = o.width_mm.get_mut(&c) {
                                            ui.add(egui::DragValue::new(mm).range(MIN_MM..=250.0).speed(1.0).suffix(" mm"));
                                        }
                                    });
                                });
                                ui.add_enabled_ui(on, |ui| {
                                    let mut wrap = o.wrap.contains(&c);
                                    if ui.checkbox(&mut wrap, "").on_hover_text("Lange tekst over meer regels verdelen in plaats van afkappen").changed() {
                                        if wrap {
                                            o.wrap.push(c);
                                        } else {
                                            o.wrap.retain(|&x| x != c);
                                        }
                                    }
                                });
                            } else {
                                ui.label("");
                                ui.label("");
                            }
                            ui.end_row();
                        }
                    });
                });
            });
            ui.add_space(6.0);
            ui.label(RichText::new("Opties").strong());
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::Grid::new("txr_opts").num_columns(2).spacing([20.0, 5.0]).show(ui, |ui| {
                    ui.label("Bestemming");
                    egui::ComboBox::from_id_salt("txr_dest").width(300.0).selected_text(DESTS[o.dest.min(2) as usize]).show_ui(ui, |ui| {
                        for (k, n) in DESTS.iter().enumerate() {
                            ui.selectable_value(&mut o.dest, k as u8, *n);
                        }
                    });
                    ui.end_row();
                    ui.label("Oriëntatie");
                    egui::ComboBox::from_id_salt("txr_orient").width(300.0).selected_text(if o.landscape { "Landschap" } else { "Portret" }).show_ui(ui, |ui| {
                        ui.selectable_value(&mut o.landscape, false, "Portret");
                        ui.selectable_value(&mut o.landscape, true, "Landschap");
                    });
                    ui.end_row();
                    ui.label("Papierformaat");
                    egui::ComboBox::from_id_salt("txr_paper").width(300.0).selected_text(o.paper().name()).show_ui(ui, |ui| {
                        for (k, p) in PAPERS.iter().enumerate() {
                            ui.selectable_value(&mut o.paper, k as u8, p.name());
                        }
                    });
                    ui.end_row();
                    ui.label("Bestandsnaam");
                    ui.horizontal(|ui| {
                        ui.add_enabled(o.dest != 0, egui::TextEdit::singleline(&mut o.file).desired_width(270.0));
                        if ui.add_enabled(o.dest != 0, egui::Button::new("...")).clicked() {
                            let ext = if o.dest == 2 { "csv" } else { "pdf" };
                            if let Some(p) = rfd::FileDialog::new().add_filter(ext, &[ext]).set_file_name(format!("{TITLE}.{ext}")).save_file() {
                                o.file = p.to_string_lossy().to_string();
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("Groeperen per categorie");
                    ui.checkbox(&mut o.group, "");
                    ui.end_row();
                    ui.label("Splits transacties");
                    ui.add_enabled(!o.group, egui::Checkbox::new(&mut o.split, "")).on_hover_text("Elk deel van een gesplitste transactie op een eigen regel (bij groeperen altijd)");
                    ui.end_row();
                    ui.label("Inclusief extra categorieën");
                    ui.add_enabled(o.group, egui::Checkbox::new(&mut o.extra, "")).on_hover_text("Transacties ook onder hun extra categorieën tonen (tellen niet mee in het totaal)");
                    ui.end_row();
                    ui.label("Omlijning");
                    ui.checkbox(&mut o.lines, "");
                    ui.end_row();
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.weak(format!("{} transacties in het filter.", app.shown.len()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Annuleren").clicked() {
                        result = Some(false);
                    }
                    if ui.add_enabled(!o.order.is_empty(), egui::Button::new("OK")).clicked() {
                        result = Some(true);
                    }
                });
            });
        });
        match result {
            Some(true) => {
                self.ask = false;
                let o = self.opts.clone().unwrap();
                app.settings.tx_report = o.clone();
                match o.dest {
                    0 => self.make_preview(app),
                    d => {
                        let ext = if d == 2 { "csv" } else { "pdf" };
                        let mut path = PathBuf::from(o.file.trim());
                        if o.file.trim().is_empty() {
                            match rfd::FileDialog::new().add_filter(ext, &[ext]).set_file_name(format!("{TITLE}.{ext}")).save_file() {
                                Some(p) => path = p,
                                None => return,
                            }
                        }
                        if path.extension().is_none() {
                            path.set_extension(ext);
                        }
                        let report = build(app, &o);
                        write_report(app, &report, &path, d == 1, &o);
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
        let o = self.opts.as_mut().unwrap();
        let zoom = &mut self.zoom;
        let (report, doc, _) = self.preview.as_ref().unwrap();
        crate::app::popup(concat!(file!(), line!()), egui::Window::new("Afdrukvoorbeeld - Overzicht transacties").id(egui::Id::new("tx_preview")).open(&mut open).default_size(size).max_size(size)).show(ctx, |ui| {
            ui.horizontal(|ui| {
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
                egui::ComboBox::from_id_salt("txp_paper").width(60.0).selected_text(o.paper().name()).show_ui(ui, |ui| {
                    for (k, p) in PAPERS.iter().enumerate() {
                        ui.selectable_value(&mut o.paper, k as u8, p.name());
                    }
                });
                egui::ComboBox::from_id_salt("txp_orient").width(100.0).selected_text(if o.landscape { "Landschap" } else { "Portret" }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut o.landscape, false, "Portret");
                    ui.selectable_value(&mut o.landscape, true, "Landschap");
                });
                ui.separator();
                ui.label("Zoom");
                ui.add(egui::Slider::new(zoom, 40.0..=250.0).suffix(" %").integer());
                ui.separator();
                ui.label(format!("{} transacties, {} pagina('s)", report.count, doc.pages.len()));
            });
            ui.separator();
            egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                crate::pdf::preview(ui, doc, *zoom / 100.0 * 96.0 / 72.0);
            });
        });
        let o = self.opts.clone().unwrap();
        let key = (o.paper, o.landscape);
        if let Some((report, doc, k)) = self.preview.as_mut() {
            if *k != key {
                *doc = report.layout(&o, app.settings.color_neg, app.settings.color_pos);
                *k = key;
                app.settings.tx_report = o.clone();
            }
        }
        match action {
            Some(0) => {
                self.ask = true;
                self.preview = None;
            }
            Some(d) => {
                let ext = if d == 1 { "pdf" } else { "csv" };
                if let Some(mut p) = rfd::FileDialog::new().add_filter(ext, &[ext]).set_file_name(format!("{TITLE}.{ext}")).save_file() {
                    if p.extension().is_none() {
                        p.set_extension(ext);
                    }
                    let (r, _, _) = self.preview.as_ref().unwrap();
                    write_report(app, r, &p, d == 1, &o);
                }
            }
            None => {}
        }
        if !open {
            self.preview = None;
        }
    }
}

fn write_report(app: &mut App, r: &Report, path: &std::path::Path, pdf: bool, o: &TxOpts) {
    let bytes = if pdf {
        let doc = r.layout(o, app.settings.color_neg, app.settings.color_pos);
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
    fn wraps_text() {
        let lines = wrap_text("Betaling aan de supermarkt op de hoek van de straat", 8.0, false, 80.0);
        assert!(lines.len() > 1);
        assert!(lines.iter().all(|l| text_width(l, 8.0, false) <= 80.0));
        assert_eq!(lines.join(" "), "Betaling aan de supermarkt op de hoek van de straat");
        let long = wrap_text("NL00DEMO0000000000000000001", 8.0, false, 40.0);
        assert!(long.len() > 1 && long.iter().all(|l| text_width(l, 8.0, false) <= 40.0));
        assert_eq!(wrap_text("", 8.0, false, 40.0), vec![String::new()]);
    }

    #[test]
    fn layout_and_csv() {
        let cols = vec![0, 2, 5];
        let mut rows = vec![Row { kind: Kind::Group, cells: vec!["Boodschappen".into()], amount: 0.0 }];
        for k in 0..120 {
            rows.push(Row { kind: Kind::Line, cells: vec!["01/02/2026".into(), format!("Supermarkt voorbeeld nummer {k} met een heel lange omschrijving die moet afbreken"), "-12,50".into()], amount: -12.5 });
        }
        rows.push(Row { kind: Kind::Sub, cells: vec!["Totaal Boodschappen".into()], amount: -1500.0 });
        rows.push(Row { kind: Kind::Grand, cells: vec!["Totaal".into()], amount: -1500.0 });
        let r = Report { cols, rows, created: "21/12/2026 10:00".into(), count: 120 };
        let mut o = TxOpts { wrap: vec![2], ..Default::default() };
        o.width_mm.insert(2, 60.0);
        let doc = r.layout(&o, [200, 0, 0], [0, 0, 200]);
        assert!(doc.pages.len() >= 2);
        let w = r.widths(&o, 535.0, 8.0);
        assert!((w[1] - 60.0 * 72.0 / 25.4).abs() < 0.1);
        let csv = r.to_csv();
        assert!(csv.contains("Rentedatum;Omschrijving;Bedrag"));
        assert!(csv.contains("Totaal Boodschappen;;-1.500,00"));
        let _ = std::fs::create_dir_all("shots");
        std::fs::write("shots/transacties.pdf", crate::pdf::write(&doc, TITLE)).unwrap();
    }
}
