//! Overzichten (four reports over the filtered transactions) and Budgetteren.

use crate::app::{rgb, App};
use crate::model::*;
use chrono::{Datelike, NaiveDate};
use eframe::egui::{self, Color32, Context, RichText};
use std::collections::BTreeMap;

pub const REPORTS: [&str; 4] = ["Transacties", "Totalen per periode", "Rekeningsaldo's", "Inkomsten/Uitgaven"];
pub const PERIOD_NAMES: [&str; 3] = ["Maand", "Kwartaal", "Jaar"];

pub fn period_key(d: NaiveDate, p: u8) -> (i32, u32) {
    match p {
        0 => (d.year(), d.month()),
        1 => (d.year(), (d.month() - 1) / 3 + 1),
        _ => (d.year(), 0),
    }
}

pub fn period_label(k: (i32, u32), p: u8) -> String {
    match p {
        0 => format!("{} {}", month_name(k.1), k.0),
        1 => format!("K{} {}", k.1, k.0),
        _ => k.0.to_string(),
    }
}

pub fn period_end(k: (i32, u32), p: u8) -> NaiveDate {
    let (y, m) = match p {
        0 => (k.0, k.1),
        1 => (k.0, k.1 * 3),
        _ => (k.0, 12),
    };
    let next = if m == 12 { NaiveDate::from_ymd_opt(y + 1, 1, 1) } else { NaiveDate::from_ymd_opt(y, m + 1, 1) };
    next.unwrap() - chrono::Duration::days(1)
}

/// A report: header, rows, and which rows are totals.
pub struct Table {
    pub header: Vec<String>,
    pub rows: Vec<(Vec<String>, bool)>,
    /// columns that hold amounts (coloured and right aligned)
    pub amount_from: usize,
}

pub struct ReportDlg {
    open: Option<u8>,
    period: u8,
    level: usize,
    /// "Totalen per periode" has its own options window and page preview.
    pub per_period: crate::period_report::PeriodDlg,
    /// "Transacties" (Overzicht transacties) has its own options window and page preview.
    pub tx: crate::tx_report::TxDlg,
    /// "Inkomsten/Uitgaven" has its own screen with budget, realisation and a chart.
    pub io: crate::io_report::IoDlg,
    /// "Rekeningsaldo's" is a dashboard.
    pub dash: crate::dashboard::DashDlg,
}

impl Default for ReportDlg {
    fn default() -> Self {
        ReportDlg { open: None, period: 0, level: 0, per_period: Default::default(), tx: Default::default(), io: Default::default(), dash: Default::default() }
    }
}

fn cat_at(app: &App, name: &str, level: usize) -> String {
    if name.is_empty() {
        return app.settings.unknown_cat_text.clone();
    }
    app.admin.ancestor_at(name, level).unwrap_or_else(|| name.to_string())
}

/// Main split parts of the shown transactions: (index, category at level, amount).
fn parts(app: &App, level: usize) -> Vec<(usize, String, f64)> {
    let mut out = Vec::new();
    for &i in &app.shown {
        let t = &app.admin.transactions[i];
        let mains: Vec<&Split> = t.main_splits().collect();
        if mains.is_empty() {
            out.push((i, cat_at(app, "", level), t.amount));
        } else {
            for s in mains {
                out.push((i, cat_at(app, &s.category, level), s.amount));
            }
        }
    }
    out
}

pub fn build(app: &App, kind: u8, period: u8, level: usize) -> Table {
    let posted = app.settings.filter_posted;
    match kind {
        0 => {
            let mut groups: BTreeMap<String, Vec<(usize, f64)>> = BTreeMap::new();
            for (i, c, a) in parts(app, level) {
                groups.entry(c).or_default().push((i, a));
            }
            let mut rows = Vec::new();
            let mut total = 0.0;
            for (c, list) in groups {
                rows.push((vec![c.clone(), String::new(), String::new(), String::new()], true));
                let mut sub = 0.0;
                for (i, a) in list {
                    let t = &app.admin.transactions[i];
                    rows.push((vec![String::new(), fmt_date(t.filter_date(posted)), app.spec_text(t), fmt_amount(a)], false));
                    sub += a;
                }
                rows.push((vec![format!("Totaal {c}"), String::new(), String::new(), fmt_amount(sub)], true));
                total += sub;
            }
            rows.push((vec!["Totaal".into(), String::new(), String::new(), fmt_amount(total)], true));
            Table { header: vec!["Categorie".into(), "Datum".into(), "Omschrijving".into(), "Bedrag".into()], rows, amount_from: 3 }
        }
        1 => {
            let mut keys: Vec<(i32, u32)> = Vec::new();
            let mut sums: BTreeMap<String, BTreeMap<(i32, u32), f64>> = BTreeMap::new();
            for (i, c, a) in parts(app, level) {
                let k = period_key(app.admin.transactions[i].filter_date(posted), period);
                if !keys.contains(&k) {
                    keys.push(k);
                }
                *sums.entry(c).or_default().entry(k).or_insert(0.0) += a;
            }
            keys.sort();
            let mut header = vec!["Categorie".to_string()];
            header.extend(keys.iter().map(|k| period_label(*k, period)));
            header.push("Totaal".into());
            let mut rows = Vec::new();
            let mut col_tot = vec![0.0; keys.len()];
            for (c, m) in &sums {
                let mut r = vec![c.clone()];
                let mut tot = 0.0;
                for (j, k) in keys.iter().enumerate() {
                    let v = m.get(k).copied().unwrap_or(0.0);
                    tot += v;
                    col_tot[j] += v;
                    r.push(if v == 0.0 { String::new() } else { fmt_amount(v) });
                }
                r.push(fmt_amount(tot));
                rows.push((r, false));
            }
            let mut r = vec!["Totaal".to_string()];
            r.extend(col_tot.iter().map(|v| fmt_amount(*v)));
            r.push(fmt_amount(col_tot.iter().sum()));
            rows.push((r, true));
            Table { header, rows, amount_from: 1 }
        }
        2 => {
            let mut keys: Vec<(i32, u32)> = app.shown.iter().map(|&i| period_key(app.admin.transactions[i].filter_date(posted), period)).collect();
            keys.sort();
            keys.dedup();
            let mut accounts: Vec<String> = app.shown.iter().map(|&i| app.admin.transactions[i].account.clone()).collect();
            accounts.sort();
            accounts.dedup();
            let mut header = vec!["Rekening".to_string()];
            header.extend(keys.iter().map(|k| period_label(*k, period)));
            let mut rows = Vec::new();
            let mut tot = vec![0.0; keys.len()];
            for a in &accounts {
                let mut r = vec![fmt_account(a, app.settings.account_format)];
                for (j, k) in keys.iter().enumerate() {
                    let v = round2(app.admin.account_balance(a, Some(period_end(*k, period)), posted));
                    tot[j] += v;
                    r.push(fmt_amount(v));
                }
                rows.push((r, false));
            }
            let mut r = vec!["Totaal".to_string()];
            r.extend(tot.iter().map(|v| fmt_amount(*v)));
            rows.push((r, true));
            Table { header, rows, amount_from: 1 }
        }
        _ => {
            let mut m: BTreeMap<(i32, u32), (f64, f64)> = BTreeMap::new();
            for &i in &app.shown {
                let t = &app.admin.transactions[i];
                if t.transfer {
                    continue;
                }
                let e = m.entry(period_key(t.filter_date(posted), period)).or_insert((0.0, 0.0));
                if t.amount >= 0.0 {
                    e.0 += t.amount;
                } else {
                    e.1 += t.amount;
                }
            }
            let mut rows = Vec::new();
            let (mut ti, mut tu) = (0.0, 0.0);
            for (k, (i, u)) in &m {
                ti += i;
                tu += u;
                rows.push((vec![period_label(*k, period), fmt_amount(*i), fmt_amount(*u), fmt_amount(i + u)], false));
            }
            rows.push((vec!["Totaal".into(), fmt_amount(ti), fmt_amount(tu), fmt_amount(ti + tu)], true));
            Table { header: vec!["Periode".into(), "Inkomsten".into(), "Uitgaven".into(), "Saldo".into()], rows, amount_from: 1 }
        }
    }
}

pub fn table_ui(ui: &mut egui::Ui, t: &Table, neg: Color32, pos: Color32, id: &str) {
    egui::ScrollArea::both().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
        egui::Grid::new(id).striped(true).num_columns(t.header.len()).spacing([14.0, 3.0]).show(ui, |ui| {
            for (k, h) in t.header.iter().enumerate() {
                if k >= t.amount_from {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.strong(h));
                } else {
                    ui.strong(h);
                }
            }
            ui.end_row();
            for (r, bold) in &t.rows {
                for (k, v) in r.iter().enumerate() {
                    let mut text = RichText::new(v);
                    if *bold {
                        text = text.strong();
                    }
                    if k >= t.amount_from && !v.is_empty() {
                        let n = parse_amount_nl(v).unwrap_or(0.0);
                        text = text.color(if n < -0.0049 { neg } else { pos });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(text));
                    } else {
                        ui.label(text);
                    }
                }
                ui.end_row();
            }
        });
    });
}

pub fn save_csv(t: &Table, name: &str) -> Option<String> {
    let mut path = rfd::FileDialog::new().add_filter("CSV", &["csv"]).set_file_name(format!("{name}.csv")).save_file()?;
    if path.extension().is_none() {
        path.set_extension("csv");
    }
    let q = |s: &String| if s.contains(';') || s.contains('"') { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.clone() };
    let mut out = String::from("\u{feff}");
    out.push_str(&t.header.iter().map(q).collect::<Vec<_>>().join(";"));
    out.push('\n');
    for (r, _) in &t.rows {
        out.push_str(&r.iter().map(q).collect::<Vec<_>>().join(";"));
        out.push('\n');
    }
    Some(match std::fs::write(&path, out) {
        Ok(()) => format!("Opgeslagen: {}", path.display()),
        Err(e) => format!("Opslaan mislukt: {e}"),
    })
}

impl ReportDlg {
    pub fn open(&mut self, k: u8) {
        if k == 0 {
            self.tx.ask = true;
            return;
        }
        if k == 3 {
            self.io.open = true;
            return;
        }
        if k == 2 {
            self.dash.open = true;
            return;
        }
        if k == 12 {
            // Inkomsten/Uitgaven straight to its print preview (for screenshots)
            self.io.open = true;
            self.io.preview = true;
            return;
        }
        if k == 10 {
            // straight to the print preview of Overzicht transacties with the last options
            self.tx.preview_now = true;
            return;
        }
        if k == 1 {
            self.per_period.screen.open = true;
            return;
        }
        if k == 11 {
            // straight to the print preview with the last options (used by --period-report)
            self.per_period.preview_now = true;
            return;
        }
        self.open = Some(k.min(3));
    }

    pub fn show(&mut self, app: &mut App, ctx: &Context) {
        self.per_period.show(app, ctx);
        self.tx.show(app, ctx);
        self.io.show(app, ctx);
        self.dash.show(app, ctx);
        if self.open == Some(3) {
            self.open = None;
            self.io.open = true;
        }
        if self.open == Some(2) {
            self.open = None;
            self.dash.open = true;
        }
        if self.open == Some(1) {
            self.open = None;
            self.per_period.screen.open = true;
        }
        if self.open == Some(0) {
            self.open = None;
            self.tx.ask = true;
        }
        let Some(kind) = self.open else { return };
        let mut open = true;
        let mut note: Option<String> = None;
        crate::app::popup(concat!(file!(), line!()), egui::Window::new(format!("Overzicht - {}", REPORTS[kind as usize])).id(egui::Id::new("report")).open(&mut open).default_size([760.0, 480.0])).show(ctx, |ui| {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("rep_kind").selected_text(REPORTS[kind as usize]).show_ui(ui, |ui| {
                    for (k, n) in REPORTS.iter().enumerate() {
                        if ui.selectable_label(kind as usize == k, *n).clicked() {
                            self.open = Some(k as u8);
                        }
                    }
                });
                if kind != 0 {
                    ui.label("Periode");
                    egui::ComboBox::from_id_salt("rep_period").selected_text(PERIOD_NAMES[self.period as usize]).show_ui(ui, |ui| {
                        for (k, n) in PERIOD_NAMES.iter().enumerate() {
                            ui.selectable_value(&mut self.period, k as u8, *n);
                        }
                    });
                }
                if kind <= 1 {
                    ui.label("Categorieniveau");
                    ui.add(egui::DragValue::new(&mut self.level).range(0..=5));
                }
            });
            ui.weak(format!("Over de {} transacties in het filter.", app.shown.len()));
            let t = build(app, self.open.unwrap_or(kind), self.period, self.level);
            if ui.button("Opslaan als CSV...").clicked() {
                note = save_csv(&t, REPORTS[kind as usize]);
            }
            ui.separator();
            table_ui(ui, &t, app.neg(), app.pos(), "rep_tbl");
        });
        if let Some(n) = note {
            app.info("Overzicht", n);
        }
        if !open {
            self.open = None;
        }
    }
}

// ------------------------------------------------------------------ budget

#[derive(Default)]
pub struct BudgetDlg {
    open: bool,
    sel: usize,
    view: u8,
    texts: BTreeMap<(String, usize), String>,
    loaded: Option<usize>,
}

impl BudgetDlg {
    pub fn open(&mut self, app: &App) {
        self.open = true;
        self.loaded = None;
        let year = chrono::Local::now().year();
        self.sel = app.admin.budgets.iter().position(|b| b.year == year).unwrap_or(0);
    }

    fn load_texts(&mut self, app: &App) {
        self.texts.clear();
        if let Some(b) = app.admin.budgets.get(self.sel) {
            for (c, l) in &b.lines {
                for (m, v) in l.months.iter().enumerate() {
                    if *v != 0.0 {
                        self.texts.insert((c.clone(), m), fmt_amount(*v));
                    }
                }
            }
        }
        self.loaded = Some(self.sel);
    }

    pub fn show(&mut self, app: &mut App, ctx: &Context) {
        if !self.open {
            return;
        }
        if self.loaded != Some(self.sel) {
            self.load_texts(app);
        }
        let mut open = true;
        crate::app::popup(concat!(file!(), line!()), egui::Window::new("Budgetteren").open(&mut open).default_size([1000.0, 560.0])).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Budget");
                let cur = app.admin.budgets.get(self.sel).map(|b| format!("{} {}", b.year, b.description)).unwrap_or_else(|| "-".into());
                egui::ComboBox::from_id_salt("bud_sel").selected_text(cur).show_ui(ui, |ui| {
                    for (k, b) in app.admin.budgets.iter().enumerate() {
                        ui.selectable_value(&mut self.sel, k, format!("{} {}", b.year, b.description));
                    }
                });
                if ui.button("Nieuw budget").clicked() {
                    let year = app.admin.budgets.iter().map(|b| b.year + 1).max().unwrap_or(chrono::Local::now().year());
                    let lines = app.admin.budgets.get(self.sel).map(|b| b.lines.clone()).unwrap_or_default();
                    app.admin.budgets.push(Budget { year, description: String::new(), warning_pct: 90.0, accounts: Vec::new(), lines });
                    self.sel = app.admin.budgets.len() - 1;
                    self.loaded = None;
                    app.dirty = true;
                }
                if ui.add_enabled(self.sel < app.admin.budgets.len(), egui::Button::new("Verwijderen")).clicked() {
                    app.admin.budgets.remove(self.sel);
                    self.sel = 0;
                    self.loaded = None;
                    app.dirty = true;
                }
            });
            let Some(year) = app.admin.budgets.get(self.sel).map(|b| b.year) else {
                ui.weak("Er is nog geen budget. Kies 'Nieuw budget'.");
                return;
            };
            // actual amounts per category and month (main split parts, without transfers)
            let posted = app.settings.filter_posted;
            let mut actual: BTreeMap<String, [f64; 12]> = BTreeMap::new();
            for t in &app.admin.transactions {
                let d = t.filter_date(posted);
                if t.transfer || d.year() != year {
                    continue;
                }
                let m = d.month0() as usize;
                for s in t.main_splits() {
                    actual.entry(s.category.to_lowercase()).or_insert([0.0; 12])[m] += s.amount;
                }
            }
            let order = app.admin.tree_order();
            let names: Vec<(String, usize)> = order.iter().map(|&(c, d)| (app.admin.categories[c].name.clone(), d)).collect();
            let col_in = crate::app::rgb(app.settings.budget_in);
            let col_warn = crate::app::rgb(app.settings.budget_warning);
            let col_out = crate::app::rgb(app.settings.budget_out);
            let b = &mut app.admin.budgets[self.sel];
            ui.horizontal(|ui| {
                ui.label("Jaar");
                if ui.add(egui::DragValue::new(&mut b.year).range(1900..=2200)).changed() {
                    app.dirty = true;
                }
                ui.label("Omschrijving");
                if ui.text_edit_singleline(&mut b.description).changed() {
                    app.dirty = true;
                }
                ui.label("Waarschuwing bij");
                if ui.add(egui::DragValue::new(&mut b.warning_pct).range(0.0..=100.0).suffix(" %")).changed() {
                    app.dirty = true;
                }
                ui.separator();
                ui.selectable_value(&mut self.view, 0, "Budget");
                ui.selectable_value(&mut self.view, 1, "Werkelijk");
                ui.selectable_value(&mut self.view, 2, "Vergelijking");
            });
            let warning = b.warning_pct;
            let mut dirty = false;
            egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                egui::Grid::new("bud_grid").striped(true).num_columns(15).spacing([6.0, 2.0]).show(ui, |ui| {
                    ui.strong("Categorie");
                    ui.strong("Af/Bij");
                    for m in 1..=12 {
                        ui.strong(month_name(m));
                    }
                    ui.strong("Totaal");
                    ui.end_row();
                    for (name, depth) in &names {
                        ui.label(format!("{}{}", "   ".repeat(*depth), name));
                        let line = b.lines.entry(name.clone()).or_default();
                        let kind_text = match line.kind {
                            BudgetKind::Af => "Af",
                            BudgetKind::Bij => "Bij",
                            BudgetKind::Unknown => "-",
                        };
                        egui::ComboBox::from_id_salt(("bud_kind", name.as_str())).width(44.0).selected_text(kind_text).show_ui(ui, |ui| {
                            dirty |= ui.selectable_value(&mut line.kind, BudgetKind::Unknown, "-").changed();
                            dirty |= ui.selectable_value(&mut line.kind, BudgetKind::Af, "Af").changed();
                            dirty |= ui.selectable_value(&mut line.kind, BudgetKind::Bij, "Bij").changed();
                        });
                        let act = actual.get(&name.to_lowercase()).copied().unwrap_or([0.0; 12]);
                        let sign = if line.kind == BudgetKind::Af { -1.0 } else { 1.0 };
                        let mut total = 0.0;
                        for m in 0..12 {
                            match self.view {
                                0 => {
                                    let txt = self.texts.entry((name.clone(), m)).or_default();
                                    if ui.add(egui::TextEdit::singleline(txt).desired_width(62.0).horizontal_align(egui::Align::Max)).changed() {
                                        line.months[m] = parse_amount_nl(txt).map(|v| v.abs()).unwrap_or(0.0);
                                        dirty = true;
                                    }
                                    total += line.months[m];
                                }
                                1 => {
                                    let v = act[m] * sign;
                                    total += v;
                                    ui.label(if v == 0.0 { String::new() } else { fmt_amount(v) });
                                }
                                _ => {
                                    let budget = line.months[m];
                                    let v = act[m] * sign;
                                    total += v;
                                    if budget == 0.0 && v == 0.0 {
                                        ui.label("");
                                        continue;
                                    }
                                    let fill = if line.kind == BudgetKind::Bij {
                                        if v >= budget { col_in } else { col_out }
                                    } else if v > budget + 0.004 {
                                        col_out
                                    } else if budget > 0.0 && v >= budget * warning / 100.0 {
                                        col_warn
                                    } else {
                                        col_in
                                    };
                                    egui::Frame::new().fill(fill).inner_margin(egui::Margin::symmetric(3, 0)).show(ui, |ui| {
                                        ui.label(RichText::new(fmt_amount(v)).color(Color32::BLACK)).on_hover_text(format!("Budget {}", fmt_amount(budget)));
                                    });
                                }
                            }
                        }
                        ui.label(RichText::new(fmt_amount(total)).strong());
                        ui.end_row();
                    }
                });
            });
            if dirty {
                app.dirty = true;
            }
        });
        self.open = open;
    }
}
