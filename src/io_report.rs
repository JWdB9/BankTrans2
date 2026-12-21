//! Overzichten / Inkomsten/Uitgaven: income, expenses and net per period (day, week, month, quarter
//! or year) for the transactions in the filter, against the budget (Budgetteren), with the realisation
//! as a coloured badge, the cumulative net, a total row and a bar chart with the cumulative line.
//! Transfers between own accounts are left out.

use crate::app::App;
use crate::model::*;
use crate::pdf::{text_width, Align as PAlign, Doc, Op, Page, Paper};
use chrono::{Datelike, Duration, Local, NaiveDate};
use eframe::egui::{self, pos2, vec2, Align2, Color32, Context, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Ui};
use std::collections::{BTreeMap, HashMap};

pub const PERIODS: [&str; 5] = ["Dag", "Week", "Maand", "Kwartaal", "Jaar"];
pub const MONTHS_LONG: [&str; 12] = ["januari", "februari", "maart", "april", "mei", "juni", "juli", "augustus", "september", "oktober", "november", "december"];

pub const GREEN: Color32 = Color32::from_rgb(46, 160, 90);
pub const RED: Color32 = Color32::from_rgb(205, 60, 55);
pub const ORANGE: Color32 = Color32::from_rgb(232, 140, 20);
pub const LINE: Color32 = Color32::from_rgb(250, 175, 20);

/// The first day of the period that holds `d`.
pub fn period_start(d: NaiveDate, p: u8) -> NaiveDate {
    match p {
        0 => d,
        1 => d - Duration::days(d.weekday().num_days_from_monday() as i64),
        2 => NaiveDate::from_ymd_opt(d.year(), d.month(), 1).unwrap(),
        3 => NaiveDate::from_ymd_opt(d.year(), (d.month() - 1) / 3 * 3 + 1, 1).unwrap(),
        _ => NaiveDate::from_ymd_opt(d.year(), 1, 1).unwrap(),
    }
}

/// The first day of the next period.
pub fn next_start(s: NaiveDate, p: u8) -> NaiveDate {
    let add_months = |m: u32| {
        let total = s.year() * 12 + s.month0() as i32 + m as i32;
        NaiveDate::from_ymd_opt(total.div_euclid(12), total.rem_euclid(12) as u32 + 1, 1).unwrap()
    };
    match p {
        0 => s + Duration::days(1),
        1 => s + Duration::days(7),
        2 => add_months(1),
        3 => add_months(3),
        _ => NaiveDate::from_ymd_opt(s.year() + 1, 1, 1).unwrap(),
    }
}

pub fn label(s: NaiveDate, p: u8) -> String {
    match p {
        0 => fmt_date(s),
        1 => format!("week {} {}", s.iso_week().week(), s.iso_week().year()),
        2 => format!("{} {}", MONTHS_LONG[s.month0() as usize], s.year()),
        3 => format!("K{} {}", s.month0() / 3 + 1, s.year()),
        _ => s.year().to_string(),
    }
}

/// Short label under the chart.
pub fn short_label(s: NaiveDate, p: u8) -> String {
    match p {
        0 => format!("{}/{}", s.day(), s.month()),
        1 => format!("wk {}", s.iso_week().week()),
        2 => format!("{} '{:02}", month_name(s.month()), s.year() % 100),
        3 => format!("K{} '{:02}", s.month0() / 3 + 1, s.year() % 100),
        _ => s.year().to_string(),
    }
}

fn days_in_month(y: i32, m: u32) -> u32 {
    let next = if m == 12 { NaiveDate::from_ymd_opt(y + 1, 1, 1) } else { NaiveDate::from_ymd_opt(y, m + 1, 1) };
    (next.unwrap() - NaiveDate::from_ymd_opt(y, m, 1).unwrap()).num_days() as u32
}

/// Budgeted net per (year, month): Bij lines count plus, Af lines minus. A line only counts when
/// no category above it has an amount in that month, so a parent and its children are not counted twice.
pub fn budget_months(admin: &Admin) -> HashMap<(i32, u32), f64> {
    let parent_of: HashMap<String, String> = admin
        .categories
        .iter()
        .filter_map(|c| c.parent.and_then(|p| admin.categories.get(p)).map(|p| (c.name.to_lowercase(), p.name.to_lowercase())))
        .collect();
    let mut out = HashMap::new();
    for b in &admin.budgets {
        let lines: HashMap<String, &BudgetLine> = b.lines.iter().map(|(k, v)| (k.to_lowercase(), v)).collect();
        for m in 0..12 {
            let mut net = 0.0;
            for (name, l) in &lines {
                let v = l.months[m];
                if v == 0.0 || l.kind == BudgetKind::Unknown {
                    continue;
                }
                let mut up = parent_of.get(name);
                let mut covered = false;
                while let Some(p) = up {
                    if lines.get(p).is_some_and(|pl| pl.kind != BudgetKind::Unknown && pl.months[m] != 0.0) {
                        covered = true;
                        break;
                    }
                    up = parent_of.get(p);
                }
                if !covered {
                    net += if l.kind == BudgetKind::Bij { v.abs() } else { -v.abs() };
                }
            }
            *out.entry((b.year, m as u32 + 1)).or_insert(0.0) += net;
        }
    }
    out
}

/// The budget for the days from `s` up to (not including) `e`: a month's budget spread over its days.
fn budget_between(bm: &HashMap<(i32, u32), f64>, s: NaiveDate, e: NaiveDate) -> Option<f64> {
    let mut d = s;
    let mut sum = 0.0;
    let mut any = false;
    while d < e {
        let month_end = next_start(NaiveDate::from_ymd_opt(d.year(), d.month(), 1).unwrap(), 2).min(e);
        if let Some(v) = bm.get(&(d.year(), d.month())) {
            any = true;
            sum += v * (month_end - d).num_days() as f64 / days_in_month(d.year(), d.month()) as f64;
        }
        d = month_end;
    }
    any.then_some(sum)
}

pub struct Line {
    pub start: NaiveDate,
    pub income: f64,
    pub expense: f64,
    pub budget: Option<f64>,
    pub cumulative: f64,
}

impl Line {
    pub fn net(&self) -> f64 {
        self.income + self.expense
    }
    pub fn diff(&self) -> Option<f64> {
        self.budget.map(|b| self.net() - b)
    }
    /// Net as a percentage of the budgeted net; only when both are positive.
    pub fn realisation(&self) -> Option<f64> {
        match self.budget {
            Some(b) if b > 0.005 && self.net() > 0.0 => Some(self.net() / b * 100.0),
            _ => None,
        }
    }
}

pub fn build(app: &App, p: u8) -> Vec<Line> {
    let posted = app.settings.filter_posted;
    // per period the net amount of each category: a refund or money back from savings lowers that
    // category's expenses instead of counting as income. A category that comes out positive is income.
    let mut per_cat: BTreeMap<NaiveDate, HashMap<String, f64>> = BTreeMap::new();
    for &i in &app.shown {
        let t = &app.admin.transactions[i];
        if t.transfer {
            continue;
        }
        let e = per_cat.entry(period_start(t.filter_date(posted), p)).or_default();
        let mains: Vec<&Split> = t.main_splits().collect();
        if mains.is_empty() {
            *e.entry(String::new()).or_insert(0.0) += t.amount;
        } else {
            for s in mains {
                *e.entry(s.category.to_lowercase()).or_insert(0.0) += s.amount;
            }
        }
    }
    let sums: BTreeMap<NaiveDate, (f64, f64)> = per_cat
        .into_iter()
        .map(|(d, cats)| {
            let inc: f64 = cats.values().filter(|v| **v > 0.0).sum();
            let exp: f64 = cats.values().filter(|v| **v < 0.0).sum();
            (d, (inc, exp))
        })
        .collect();
    let (Some(&first), Some(&last)) = (sums.keys().next(), sums.keys().next_back()) else { return Vec::new() };
    let bm = budget_months(&app.admin);
    let mut out = Vec::new();
    let mut cum = 0.0;
    let mut s = first;
    while s <= last {
        let (inc, exp) = sums.get(&s).copied().unwrap_or((0.0, 0.0));
        cum += inc + exp;
        out.push(Line { start: s, income: round2(inc), expense: round2(exp), budget: budget_between(&bm, s, next_start(s, p)).map(round2), cumulative: round2(cum) });
        s = next_start(s, p);
    }
    out
}

pub struct IoDlg {
    pub open: bool,
    /// the print preview is open
    pub preview: bool,
    paper: Paper,
    landscape: bool,
    zoom: f32,
}

impl Default for IoDlg {
    fn default() -> Self {
        IoDlg { open: false, preview: false, paper: Paper::A4, landscape: true, zoom: 100.0 }
    }
}

/// One table column: title, width weight and right alignment.
const HEAD: [(&str, f32); 8] = [("Periode", 1.6), ("Inkomsten", 1.0), ("Uitgaven", 1.0), ("Netto", 1.0), ("Budget netto", 1.0), ("Verschil", 1.0), ("Realisatie", 1.0), ("Cumulatief netto", 1.15)];

fn widths(total: f32) -> Vec<f32> {
    let sum: f32 = HEAD.iter().map(|h| h.1).sum();
    HEAD.iter().map(|h| total * h.1 / sum).collect()
}

impl IoDlg {
    pub fn show(&mut self, app: &mut App, ctx: &Context) {
        if !self.open {
            return;
        }
        let mut open = true;
        let screen = ctx.content_rect();
        let size = [(screen.width() - 40.0).min(1300.0), (screen.height() - 60.0).min(900.0)];
        crate::app::popup(concat!(file!(), line!()), egui::Window::new("Inkomsten/Uitgaven").id(egui::Id::new("io_report")).open(&mut open).default_size(size).max_size(size)).show(ctx, |ui| {
            // period buttons
            ui.horizontal(|ui| {
                // the same date and account filter as in the main window
                app.compact_filter(ui);
                ui.add_space(12.0);
                for (k, name) in PERIODS.iter().enumerate() {
                    let on = app.settings.io_period == k as u8;
                    let text = RichText::new(format!("📅\n{name}")).size(13.0);
                    if ui.add(egui::Button::new(text).selected(on).min_size(vec2(64.0, 44.0))).clicked() {
                        app.settings.io_period = k as u8;
                    }
                }
                ui.add_space(12.0);
                if ui.add(egui::Button::new(RichText::new("🖨\nAfdrukken").size(13.0)).min_size(vec2(72.0, 44.0))).on_hover_text("Afdrukvoorbeeld; opslaan als PDF op A4 of A3").clicked() {
                    self.preview = true;
                }
            });
            ui.weak(format!("{} transacties in het filter. Overboekingen tellen niet mee; per categorie wordt het saldo genomen, dus terugbetalingen verlagen de uitgaven.", app.shown.len()));
            ui.separator();
            let p = app.settings.io_period.min(4);
            let lines = build(app, p);
            if lines.is_empty() {
                ui.weak("Er zijn geen transacties in het filter.");
                return;
            }
            let neg = crate::app::rgb(app.settings.color_neg);
            let avail = ui.available_size();
            let table_h = (avail.y * 0.5).max(160.0);
            table(ui, &lines, p, table_h, neg);
            ui.add_space(6.0);
            chart(ui, &lines, p);
        });
        self.open = open;
        if self.preview {
            self.preview_window(app, ctx);
        }
    }

    fn preview_window(&mut self, app: &mut App, ctx: &Context) {
        let p = app.settings.io_period.min(4);
        let lines = build(app, p);
        let doc = layout(&lines, p, self.paper, self.landscape, app.settings.color_neg, &Local::now().format("%d/%m/%Y %H:%M").to_string());
        let mut open = true;
        let mut save = false;
        let mut print = false;
        let screen = ctx.content_rect();
        let size = [(screen.width() - 40.0).min(1200.0), (screen.height() - 60.0).min(900.0)];
        crate::app::popup(concat!(file!(), line!()), egui::Window::new("Afdrukvoorbeeld - Inkomsten/Uitgaven").id(egui::Id::new("io_preview")).open(&mut open).default_size(size).max_size(size)).show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.button("🖨 Afdrukken...").on_hover_text("Kies een printer en druk af op het gekozen papier").clicked() {
                    print = true;
                }
                if ui.button("Opslaan als PDF...").on_hover_text("Bewaar als PDF en open het bestand; daar kan het afgedrukt worden").clicked() {
                    save = true;
                }
                ui.separator();
                ui.label("Papier");
                egui::ComboBox::from_id_salt("iop_paper").width(60.0).selected_text(self.paper.name()).show_ui(ui, |ui| {
                    for pp in [Paper::A4, Paper::A3] {
                        ui.selectable_value(&mut self.paper, pp, pp.name());
                    }
                });
                egui::ComboBox::from_id_salt("iop_orient").width(100.0).selected_text(if self.landscape { "Landschap" } else { "Portret" }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.landscape, true, "Landschap");
                    ui.selectable_value(&mut self.landscape, false, "Portret");
                });
                ui.separator();
                ui.label("Zoom");
                ui.add(egui::Slider::new(&mut self.zoom, 40.0..=250.0).suffix(" %").integer());
                ui.separator();
                ui.label(format!("{} pagina('s)", doc.pages.len()));
            });
            ui.separator();
            egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                crate::pdf::preview(ui, &doc, self.zoom / 100.0 * 96.0 / 72.0);
            });
        });
        if print {
            crate::print::print_or_tell(app, &doc, self.paper, self.landscape, TITLE);
        }
        if save {
            if let Some(mut path) = rfd::FileDialog::new().add_filter("pdf", &["pdf"]).set_file_name(format!("{TITLE}.pdf")).save_file() {
                if path.extension().is_none() {
                    path.set_extension("pdf");
                }
                match std::fs::write(&path, crate::pdf::write(&doc, TITLE)) {
                    Ok(()) => crate::app::open_with_system(&path),
                    Err(e) => app.info("Inkomsten/Uitgaven", format!("Opslaan mislukt: {e}")),
                }
            }
        }
        if !open {
            self.preview = false;
        }
    }
}

pub const TITLE: &str = "Inkomsten en uitgaven";

fn page_head(page: &mut Page, w: f32, margin: f32, p: u8, created: &str) {
    let black = [0, 0, 0];
    page.ops.push(Op::Text { x: margin, y: margin + 6.0, size: 10.0, bold: true, color: black, align: PAlign::Left, text: "BankTrans2".into() });
    page.ops.push(Op::Text { x: w / 2.0, y: margin + 6.0, size: 10.0, bold: false, color: black, align: PAlign::Center, text: format!("{TITLE} per {}", PERIODS[p as usize].to_lowercase()) });
    page.ops.push(Op::Text { x: w - margin, y: margin + 6.0, size: 9.0, bold: false, color: black, align: PAlign::Right, text: created.to_string() });
}

fn rgb3(c: Color32) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

/// One printed table row; `badge` is the realisation (None: no badge, Some(None): a dash).
fn print_row(page: &mut Page, cw: &[f32], x0: f32, y: f32, row_h: f32, cells: &[Option<(String, [u8; 3])>; 8], badge: Option<Option<f64>>, bold: bool) {
    let size = 8.5;
    let black = [0, 0, 0];
    if bold {
        page.ops.push(Op::Fill { x: x0, y, w: cw.iter().sum(), h: row_h, gray: 0.9 });
    }
    let mut x = x0;
    for (k, c) in cells.iter().enumerate() {
        if let Some((t, col)) = c {
            let (tx, al) = if k == 0 { (x + 3.0, PAlign::Left) } else { (x + cw[k] - 3.0, PAlign::Right) };
            page.ops.push(Op::Text { x: tx, y: y + row_h / 2.0, size, bold, color: *col, align: al, text: t.clone() });
        }
        if k == 6 {
            if let Some(pct) = badge {
                let bw = (cw[k] - 10.0).min(70.0);
                let bx = x + (cw[k] - bw) / 2.0;
                let (by, bh) = (y + 2.5, row_h - 5.0);
                match pct {
                    Some(pc) => {
                        let c = rgb3(if pc >= 100.0 { GREEN } else if pc >= 40.0 { ORANGE } else { RED });
                        page.ops.push(Op::Rgb { x: bx, y: by, w: (bw * (pc as f32 / 100.0)).clamp(bh, bw), h: bh, color: c });
                        for (x1, y1, x2, y2) in [(bx, by, bx + bw, by), (bx, by + bh, bx + bw, by + bh), (bx, by, bx, by + bh), (bx + bw, by, bx + bw, by + bh)] {
                            page.ops.push(Op::Line { x1, y1, x2, y2, width: 0.6, color: c });
                        }
                        let tc = if pc >= 50.0 { [255, 255, 255] } else { black };
                        page.ops.push(Op::Text { x: bx + bw / 2.0, y: y + row_h / 2.0, size: size - 0.5, bold: true, color: tc, align: PAlign::Center, text: format!("{}%", fmt_amount(pc)) });
                    }
                    None => page.ops.push(Op::Text { x: bx + bw / 2.0, y: y + row_h / 2.0, size, bold: false, color: black, align: PAlign::Center, text: "-".into() }),
                }
            }
        }
        page.ops.push(Op::Frame { x, y, w: cw[k], h: row_h });
        x += cw[k];
    }
}

/// The printed pages: the table (header row repeated on each page, total row at the end) and the chart.
pub fn layout(lines: &[Line], p: u8, paper: Paper, landscape: bool, neg: [u8; 3], created: &str) -> Doc {
    let (mut w, mut h) = paper.size();
    if landscape {
        std::mem::swap(&mut w, &mut h);
    }
    let margin = 30.0;
    let usable = w - 2.0 * margin;
    let cw = widths(usable);
    let row_h = 14.0;
    let black = [0, 0, 0];
    let top = margin + 22.0;
    let bottom = h - margin - 14.0;
    let col_for = |v: f64| if v < -0.0049 { neg } else { black };
    let mut pages: Vec<Page> = Vec::new();
    let mut page = Page::default();
    let head = |page: &mut Page| -> f32 {
        page_head(page, w, margin, p, created);
        page.ops.push(Op::Fill { x: margin, y: top, w: usable, h: row_h, gray: 0.8 });
        let mut x = margin;
        for (k, (title, _)) in HEAD.iter().enumerate() {
            let (tx, al) = match k {
                0 => (x + 3.0, PAlign::Left),
                6 => (x + cw[k] / 2.0, PAlign::Center),
                _ => (x + cw[k] - 3.0, PAlign::Right),
            };
            page.ops.push(Op::Text { x: tx, y: top + row_h / 2.0, size: 8.5, bold: true, color: black, align: al, text: title.to_string() });
            page.ops.push(Op::Frame { x, y: top, w: cw[k], h: row_h });
            x += cw[k];
        }
        top + row_h
    };
    let mut y = head(&mut page);
    for l in lines {
        if y + row_h > bottom {
            pages.push(std::mem::take(&mut page));
            y = head(&mut page);
        }
        let cells = [
            Some((label(l.start, p), black)),
            Some((fmt_amount(l.income), black)),
            Some((fmt_amount(l.expense), col_for(l.expense))),
            Some((fmt_amount(l.net()), col_for(l.net()))),
            l.budget.map(|b| (fmt_amount(b), col_for(b))),
            l.diff().map(|d| (fmt_amount(d), col_for(d))),
            None,
            Some((fmt_amount(l.cumulative), col_for(l.cumulative))),
        ];
        print_row(&mut page, &cw, margin, y, row_h, &cells, l.budget.map(|_| l.realisation()), false);
        y += row_h;
    }
    if y + row_h > bottom {
        pages.push(std::mem::take(&mut page));
        y = head(&mut page);
    }
    let inc: f64 = lines.iter().map(|l| l.income).sum();
    let exp: f64 = lines.iter().map(|l| l.expense).sum();
    let bud: Option<f64> = if lines.iter().any(|l| l.budget.is_some()) { Some(lines.iter().filter_map(|l| l.budget).sum()) } else { None };
    let net = inc + exp;
    let cells = [
        Some(("Totaal".to_string(), black)),
        Some((fmt_amount(inc), black)),
        Some((fmt_amount(exp), col_for(exp))),
        Some((fmt_amount(net), col_for(net))),
        bud.map(|b| (fmt_amount(b), col_for(b))),
        bud.map(|b| (fmt_amount(net - b), col_for(net - b))),
        None,
        Some((fmt_amount(lines.last().map(|l| l.cumulative).unwrap_or(0.0)), col_for(net))),
    ];
    print_row(&mut page, &cw, margin, y, row_h, &cells, None, true);
    y += row_h + 20.0;
    // the chart: on this page when it fits, else on a new one
    let chart_h = ((h - 2.0 * margin) * 0.38).max(160.0);
    if !lines.is_empty() {
        if y + chart_h > bottom {
            pages.push(std::mem::take(&mut page));
            page_head(&mut page, w, margin, p, created);
            y = top + 10.0;
        }
        print_chart(&mut page, lines, p, margin, y, usable, chart_h.min(bottom - y));
    }
    pages.push(page);
    let n = pages.len();
    for (k, pg) in pages.iter_mut().enumerate() {
        pg.ops.push(Op::Text { x: w / 2.0, y: h - margin + 6.0, size: 8.0, bold: false, color: black, align: PAlign::Center, text: format!("Pagina {} van {n}", k + 1) });
    }
    Doc { width: w, height: h, pages }
}

fn print_chart(page: &mut Page, lines: &[Line], p: u8, x0: f32, y0: f32, w: f32, h: f32) {
    let black = [0, 0, 0];
    let mut hi = 0.0f64;
    let mut lo = 0.0f64;
    for l in lines {
        hi = hi.max(l.income).max(-l.expense).max(l.net()).max(l.cumulative);
        lo = lo.min(l.net()).min(l.cumulative);
    }
    if hi - lo < 1.0 {
        hi = lo + 1.0;
    }
    let step = nice_step(hi - lo, 6.0);
    let top_v = (hi / step).ceil() * step;
    let bot_v = (lo / step).floor() * step;
    let (pl, pt, pr, pb) = (x0 + 48.0, y0 + 6.0, x0 + w, y0 + h - 18.0);
    let y_of = |v: f64| pb - ((v - bot_v) / (top_v - bot_v)) as f32 * (pb - pt);
    let mut g = bot_v;
    while g <= top_v + step * 0.01 {
        let y = y_of(g);
        let is_zero = g.abs() < step * 0.01;
        page.ops.push(Op::Line { x1: pl, y1: y, x2: pr, y2: y, width: if is_zero { 0.9 } else { 0.3 }, color: if is_zero { [90, 90, 90] } else { [190, 190, 190] } });
        page.ops.push(Op::Text { x: pl - 4.0, y, size: 7.0, bold: false, color: black, align: PAlign::Right, text: axis_text(g) });
        g += step;
    }
    let n = lines.len();
    let gw = (pr - pl) / n as f32;
    let bw = (gw * 0.27).max(0.3);
    let zero = y_of(0.0);
    let every = ((n as f32 * 40.0 / (pr - pl)).ceil() as usize).max(1);
    let mut pts = Vec::new();
    for (k, l) in lines.iter().enumerate() {
        let left = pl + k as f32 * gw + gw * 0.05;
        for (j, (v, c)) in [(l.income, GREEN), (-l.expense, RED), (l.net(), ORANGE)].into_iter().enumerate() {
            let y = y_of(v);
            page.ops.push(Op::Rgb { x: left + j as f32 * bw, y: y.min(zero), w: bw, h: (y - zero).abs(), color: rgb3(c) });
        }
        pts.push((left + bw * 0.5, y_of(l.cumulative)));
        if k % every == 0 {
            page.ops.push(Op::Text { x: left + bw * 1.5, y: pb + 9.0, size: 7.0, bold: false, color: black, align: PAlign::Center, text: short_label(l.start, p) });
        }
    }
    for pair in pts.windows(2) {
        page.ops.push(Op::Line { x1: pair[0].0, y1: pair[0].1, x2: pair[1].0, y2: pair[1].1, width: 1.5, color: rgb3(LINE) });
    }
    for (x, y) in pts {
        page.ops.push(Op::Rgb { x: x - 1.8, y: y - 1.8, w: 3.6, h: 3.6, color: rgb3(LINE) });
    }
    // legend above the chart
    let mut lx = pl;
    for (name, c) in [("Inkomsten", GREEN), ("Uitgaven", RED), ("Netto", ORANGE), ("Cumulatief netto", LINE)] {
        page.ops.push(Op::Rgb { x: lx, y: y0 - 10.0, w: 7.0, h: 7.0, color: rgb3(c) });
        page.ops.push(Op::Text { x: lx + 10.0, y: y0 - 6.5, size: 7.5, bold: false, color: black, align: PAlign::Left, text: name.into() });
        lx += 18.0 + text_width(name, 7.5, false);
    }
}

fn table(ui: &mut Ui, lines: &[Line], p: u8, height: f32, neg: Color32) {
    let width = ui.available_width();
    let w = widths(width - 14.0);
    let row_h = 26.0;
    let font = FontId::proportional(14.0);
    let v = ui.visuals().clone();
    let text = v.text_color();
    let weak = v.weak_text_color();
    let grid = v.widgets.noninteractive.bg_stroke.color;
    let stripe = v.faint_bg_color;
    let link = if v.dark_mode { Color32::from_rgb(140, 170, 220) } else { Color32::from_rgb(30, 80, 160) };
    let amount = |v: f64| if v < -0.0049 { neg } else { text };
    // header
    let (rect, _) = ui.allocate_exact_size(vec2(width, row_h), Sense::hover());
    let painter = ui.painter_at(rect);
    let mut x = rect.left();
    for (k, (title, _)) in HEAD.iter().enumerate() {
        let r = Rect::from_min_size(pos2(x, rect.top()), vec2(w[k], row_h));
        if k == 0 {
            painter.text(r.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, *title, font.clone(), text);
        } else if k == 6 {
            painter.text(r.center(), Align2::CENTER_CENTER, *title, font.clone(), text);
        } else {
            painter.text(r.right_center() - vec2(6.0, 0.0), Align2::RIGHT_CENTER, *title, font.clone(), text);
        }
        painter.line_segment([r.right_top(), r.right_bottom()], Stroke::new(1.0, grid));
        x += w[k];
    }
    painter.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, grid));
    let draw_row = |ui: &mut Ui, pos: usize, cells: [Option<(String, Color32)>; 8], badge: Option<Option<f64>>, bold: bool| {
        let (rect, resp) = ui.allocate_exact_size(vec2(width - 14.0, row_h), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        let painter = ui.painter_at(rect);
        if bold {
            painter.rect_filled(rect, 0.0, v.extreme_bg_color);
        } else if pos % 2 == 1 {
            painter.rect_filled(rect, 0.0, stripe);
        }
        if resp.hovered() && !bold {
            painter.rect_filled(rect, 0.0, v.widgets.hovered.weak_bg_fill.gamma_multiply(0.5));
        }
        let mut x = rect.left();
        for (k, c) in cells.iter().enumerate() {
            let r = Rect::from_min_size(pos2(x, rect.top()), vec2(w[k], row_h));
            if let Some((t, col)) = c {
                let f = if bold { FontId::proportional(14.5) } else { font.clone() };
                if k == 0 {
                    painter.text(r.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, t, f, *col);
                } else {
                    painter.text(r.right_center() - vec2(6.0, 0.0), Align2::RIGHT_CENTER, t, f, *col);
                }
            }
            if k == 6 {
                if let Some(pct) = badge {
                    draw_badge(&painter, r, pct, text);
                }
            }
            x += w[k];
        }
    };
    egui::ScrollArea::vertical().id_salt("io_rows").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (pos, l) in lines.iter().enumerate() {
            let cells = [
                Some((label(l.start, p), link)),
                Some((fmt_amount(l.income), text)),
                Some((fmt_amount(l.expense), amount(l.expense))),
                Some((fmt_amount(l.net()), amount(l.net()))),
                l.budget.map(|b| (fmt_amount(b), amount(b))),
                l.diff().map(|d| (fmt_amount(d), amount(d))),
                None,
                Some((fmt_amount(l.cumulative), amount(l.cumulative))),
            ];
            draw_row(ui, pos, cells, l.budget.map(|_| l.realisation()), false);
        }
    });
    // total row
    let inc: f64 = lines.iter().map(|l| l.income).sum();
    let exp: f64 = lines.iter().map(|l| l.expense).sum();
    let bud: Option<f64> = if lines.iter().any(|l| l.budget.is_some()) { Some(lines.iter().filter_map(|l| l.budget).sum()) } else { None };
    let net = inc + exp;
    let cells = [
        Some(("Totaal".to_string(), text)),
        Some((fmt_amount(inc), text)),
        Some((fmt_amount(exp), amount(exp))),
        Some((fmt_amount(net), amount(net))),
        bud.map(|b| (fmt_amount(b), amount(b))),
        bud.map(|b| (fmt_amount(net - b), amount(net - b))),
        None,
        Some((fmt_amount(lines.last().map(|l| l.cumulative).unwrap_or(0.0)), amount(net))),
    ];
    ui.spacing_mut().item_spacing.y = 0.0;
    draw_row(ui, 0, cells, None, true);
    let _ = weak;
}

/// The realisation badge: a pill filled up to the percentage; green with a point from 100%,
/// orange from 40%, red below; a dash when there is nothing to compare.
fn draw_badge(painter: &egui::Painter, cell: Rect, pct: Option<f64>, text: Color32) {
    let r = Rect::from_center_size(cell.center(), vec2((cell.width() - 16.0).min(110.0), 20.0));
    let round = 10.0;
    let Some(pct) = pct else {
        painter.rect_stroke(r, round, Stroke::new(1.0, text.gamma_multiply(0.6)), StrokeKind::Inside);
        painter.text(r.center(), Align2::CENTER_CENTER, "—", FontId::proportional(13.0), text);
        return;
    };
    let color = if pct >= 100.0 { GREEN } else if pct >= 40.0 { ORANGE } else { RED };
    painter.rect_stroke(r, round, Stroke::new(1.0, color), StrokeKind::Inside);
    if pct >= 100.0 {
        // a full pill with a point on the right
        let body = Rect::from_min_max(r.min, pos2(r.right() - 8.0, r.bottom()));
        painter.rect_filled(body, egui::CornerRadius { nw: 10, sw: 10, ne: 0, se: 0 }, color);
        painter.add(egui::Shape::convex_polygon(vec![body.right_top(), pos2(r.right(), r.center().y), body.right_bottom()], color, Stroke::NONE));
    } else {
        let w = (r.width() * (pct as f32 / 100.0)).max(r.height());
        painter.rect_filled(Rect::from_min_size(r.min, vec2(w, r.height())), round, color);
    }
    painter.text(r.center(), Align2::CENTER_CENTER, format!("{}%", fmt_amount(pct)), FontId::proportional(13.0), Color32::WHITE);
}

/// A round step for the axis: 1, 2 or 5 times a power of ten.
pub fn nice_step(range: f64, parts: f64) -> f64 {
    let raw = (range / parts).max(0.01);
    let pow = 10f64.powf(raw.log10().floor());
    let f = raw / pow;
    pow * if f <= 1.0 { 1.0 } else if f <= 2.0 { 2.0 } else if f <= 5.0 { 5.0 } else { 10.0 }
}

pub fn axis_text(v: f64) -> String {
    let s = fmt_amount(v);
    s.trim_end_matches(",00").to_string()
}

fn chart(ui: &mut Ui, lines: &[Line], p: u8) {
    let size = vec2(ui.available_width(), ui.available_height().max(180.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    let v = ui.visuals();
    let text = v.text_color();
    let grid = v.widgets.noninteractive.bg_stroke.color;
    painter.rect_filled(rect, 4.0, v.extreme_bg_color);
    let mut hi = 0.0f64;
    let mut lo = 0.0f64;
    for l in lines {
        hi = hi.max(l.income).max(-l.expense).max(l.net()).max(l.cumulative);
        lo = lo.min(l.net()).min(l.cumulative);
    }
    if hi - lo < 1.0 {
        hi = lo + 1.0;
    }
    let step = nice_step(hi - lo, 6.0);
    let top_v = (hi / step).ceil() * step;
    let bot_v = (lo / step).floor() * step;
    let font = FontId::proportional(12.0);
    let label_w = 70.0;
    let plot = Rect::from_min_max(pos2(rect.left() + label_w, rect.top() + 12.0), pos2(rect.right() - 12.0, rect.bottom() - 28.0));
    let y_of = |val: f64| plot.bottom() - ((val - bot_v) / (top_v - bot_v)) as f32 * plot.height();
    // grid and axis labels
    let mut g = bot_v;
    while g <= top_v + step * 0.01 {
        let y = y_of(g);
        painter.line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], Stroke::new(if g.abs() < step * 0.01 { 1.2 } else { 0.5 }, grid));
        painter.text(pos2(plot.left() - 8.0, y), Align2::RIGHT_CENTER, axis_text(g), font.clone(), text);
        g += step;
    }
    let n = lines.len();
    let gw = plot.width() / n as f32;
    let bw = (gw * 0.27).max(1.0);
    let zero = y_of(0.0);
    let every = ((n as f32 * 64.0 / plot.width()).ceil() as usize).max(1);
    let bar = |x: f32, val: f64, c: Color32| {
        let y = y_of(val);
        let r = Rect::from_min_max(pos2(x, y.min(zero)), pos2(x + bw, y.max(zero)));
        painter.rect_filled(r, 1.0, c);
    };
    let mut points = Vec::new();
    for (k, l) in lines.iter().enumerate() {
        let left = plot.left() + k as f32 * gw + gw * 0.05;
        bar(left, l.income, GREEN);
        bar(left + bw, -l.expense, RED);
        bar(left + 2.0 * bw, l.net(), ORANGE);
        points.push(pos2(left + bw * 0.5, y_of(l.cumulative)));
        if k % every == 0 {
            painter.text(pos2(left + bw * 1.5, plot.bottom() + 14.0), Align2::CENTER_CENTER, short_label(l.start, p), font.clone(), text);
        }
    }
    if points.len() > 1 {
        painter.add(egui::Shape::line(points.clone(), Stroke::new(2.5, LINE)));
    }
    for pt in &points {
        painter.rect_filled(Rect::from_center_size(*pt, vec2(6.0, 6.0)), 0.0, LINE);
    }
    // values of the period under the mouse
    if let Some(m) = resp.hover_pos().filter(|m| plot.contains(*m)) {
        let k = (((m.x - plot.left()) / gw) as usize).min(n - 1);
        let l = &lines[k];
        let band = Rect::from_min_size(pos2(plot.left() + k as f32 * gw, plot.top()), vec2(gw, plot.height()));
        painter.rect_filled(band, 0.0, text.gamma_multiply(0.06));
        resp.on_hover_ui_at_pointer(|ui| {
            ui.strong(label(l.start, p));
            egui::Grid::new("io_tip").num_columns(2).show(ui, |ui| {
                for (name, val) in [("Inkomsten", Some(l.income)), ("Uitgaven", Some(l.expense)), ("Netto", Some(l.net())), ("Budget netto", l.budget), ("Cumulatief netto", Some(l.cumulative))] {
                    if let Some(val) = val {
                        ui.label(name);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(fmt_amount(val)));
                        ui.end_row();
                    }
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn periods() {
        assert_eq!(period_start(d(2026, 12, 23), 1), d(2026, 12, 21)); // Monday
        assert_eq!(period_start(d(2026, 8, 15), 3), d(2026, 7, 1));
        assert_eq!(next_start(d(2026, 12, 1), 2), d(2027, 1, 1));
        assert_eq!(next_start(d(2026, 10, 1), 3), d(2027, 1, 1));
        assert_eq!(label(d(2026, 3, 1), 2), "maart 2026");
        assert_eq!(label(d(2026, 7, 1), 3), "K3 2026");
    }

    #[test]
    fn budget_spread_and_no_double_count() {
        let mut admin = Admin::default();
        admin.categories.push(Category { name: "Wonen".into(), parent: None, criteria: Vec::new() });
        admin.categories.push(Category { name: "Huur".into(), parent: Some(0), criteria: Vec::new() });
        admin.categories.push(Category { name: "Salaris".into(), parent: None, criteria: Vec::new() });
        let mut lines = HashMap::new();
        let mut l = |kind, v: f64| BudgetLine { kind, months: [v; 12] };
        lines.insert("Wonen".to_string(), l(BudgetKind::Af, 1000.0));
        lines.insert("Huur".to_string(), l(BudgetKind::Af, 900.0)); // under Wonen: not counted again
        lines.insert("Salaris".to_string(), l(BudgetKind::Bij, 3100.0));
        admin.budgets.push(Budget { year: 2026, description: String::new(), warning_pct: 90.0, accounts: Vec::new(), lines });
        let bm = budget_months(&admin);
        assert!((bm[&(2026, 1)] - 2100.0).abs() < 0.001);
        // a week inside January: 7/31 of the month
        let w = budget_between(&bm, d(2026, 1, 5), d(2026, 1, 12)).unwrap();
        assert!((w - 2100.0 * 7.0 / 31.0).abs() < 0.001);
        assert!((budget_between(&bm, d(2026, 1, 1), d(2026, 4, 1)).unwrap() - 6300.0).abs() < 0.001);
        assert!(budget_between(&bm, d(2025, 1, 1), d(2025, 2, 1)).is_none());
        let line = Line { start: d(2026, 1, 1), income: 4005.76, expense: -2936.08, budget: Some(832.64), cumulative: 0.0 };
        assert_eq!(fmt_amount(line.realisation().unwrap()), "128,47");
    }
}
