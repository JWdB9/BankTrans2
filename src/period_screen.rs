//! Overzichten / Totalen per periode on screen: the category tree with the total, a small chart of the
//! course (Verloop) and one column per month, quarter or year. A cell is green when it is within the
//! budget (Budgetteren) and red when it is not; without a budget it stays plain. A Totaal row at the
//! bottom and the income and expense rings on the right. Afdrukken opens the print options (A4/A3, PDF, CSV).

use crate::app::App;
use crate::model::*;
use crate::reports::period_key;
use eframe::egui::{self, pos2, vec2, Align2, Color32, Context, FontId, Rect, RichText, Sense, Stroke};
use std::collections::{HashMap, HashSet};

const PERIODS: [&str; 3] = ["Maand", "Kwartaal", "Jaar"];
const W_POST: f32 = 240.0;
const W_TOTAL: f32 = 100.0;
const W_COURSE: f32 = 100.0;
const W_CELL: f32 = 92.0;
const ROW_H: f32 = 28.0;

pub struct Grid {
    pub keys: Vec<(i32, u32)>,
    /// amounts per category (lower case; "" = no category) per period
    pub direct: HashMap<String, Vec<f64>>,
    /// budget per category (lower case) per period: Bij plus, Af minus
    pub budget: HashMap<String, Vec<Option<f64>>>,
    pub grand: Vec<f64>,
}

fn label(k: (i32, u32), p: u8) -> String {
    match p {
        0 => format!("{:02}-{}", k.1, k.0),
        1 => format!("K{}-{}", k.1, k.0),
        _ => k.0.to_string(),
    }
}

/// 0 for a main category, 1 for its subcategory, and so on.
pub fn cat_depth(admin: &Admin, c: usize) -> usize {
    let mut d = 0;
    let mut p = admin.categories[c].parent;
    while let Some(x) = p {
        d += 1;
        if d > 50 {
            break;
        }
        p = admin.categories[x].parent;
    }
    d
}

pub fn build(app: &App, p: u8) -> Grid {
    let posted = app.settings.filter_posted;
    let admin = &app.admin;
    let mut keys: Vec<(i32, u32)> = app.shown.iter().map(|&i| period_key(admin.transactions[i].filter_date(posted), p)).collect();
    keys.sort();
    keys.dedup();
    let keys = crate::period_report::fill(&keys, p);
    let n = keys.len();
    let index: HashMap<(i32, u32), usize> = keys.iter().enumerate().map(|(k, x)| (*x, k)).collect();
    let mut direct: HashMap<String, Vec<f64>> = HashMap::new();
    let mut grand = vec![0.0; n];
    for &i in &app.shown {
        let t = &admin.transactions[i];
        let Some(&k) = index.get(&period_key(t.filter_date(posted), p)) else { continue };
        let mains: Vec<&Split> = t.main_splits().collect();
        if mains.is_empty() {
            direct.entry(String::new()).or_insert_with(|| vec![0.0; n])[k] += t.amount;
        } else {
            for s in mains {
                direct.entry(s.category.to_lowercase()).or_insert_with(|| vec![0.0; n])[k] += s.amount;
            }
        }
        grand[k] += t.amount;
    }
    let mut budget: HashMap<String, Vec<Option<f64>>> = HashMap::new();
    for b in &admin.budgets {
        for (name, l) in &b.lines {
            if l.kind == BudgetKind::Unknown {
                continue;
            }
            for (m, v) in l.months.iter().enumerate() {
                if *v == 0.0 {
                    continue;
                }
                let Some(d) = chrono::NaiveDate::from_ymd_opt(b.year, m as u32 + 1, 1) else { continue };
                let Some(&k) = index.get(&period_key(d, p)) else { continue };
                let signed = if l.kind == BudgetKind::Bij { v.abs() } else { -v.abs() };
                let e = &mut budget.entry(name.to_lowercase()).or_insert_with(|| vec![None; n])[k];
                *e = Some(e.unwrap_or(0.0) + signed);
            }
        }
    }
    Grid { keys, direct, budget, grand }
}

impl Grid {
    fn of(&self, name: &str) -> Vec<f64> {
        self.direct.get(&name.to_lowercase()).cloned().unwrap_or_else(|| vec![0.0; self.keys.len()])
    }
    /// The category and everything under it.
    fn subtree(&self, admin: &Admin, c: usize) -> Vec<f64> {
        let mut v = self.of(&admin.categories[c].name);
        for ch in admin.children(Some(c)) {
            for (a, b) in v.iter_mut().zip(self.subtree(admin, ch)) {
                *a += b;
            }
        }
        v
    }
}

/// One line on screen.
struct Line {
    cat: Option<usize>,
    name: String,
    depth: usize,
    group: bool,
    open: bool,
    values: Vec<f64>,
    /// what the budget is compared with: the whole group
    compare: Vec<f64>,
    budget: Vec<Option<f64>>,
    color: [u8; 3],
}

pub struct PeriodScreen {
    pub open: bool,
    pub period: u8,
    find: String,
    closed: HashSet<String>,
    selected: Option<String>,
    to_end: bool,
    hscroll: f32,
    /// was open in the previous frame (on opening the tree goes to the 3rd level)
    was_open: bool,
}

impl Default for PeriodScreen {
    fn default() -> Self {
        PeriodScreen { open: false, period: 0, find: String::new(), closed: HashSet::new(), selected: None, to_end: true, hscroll: 0.0, was_open: false }
    }
}

const PALETTE: [[u8; 3]; 14] = [
    [46, 160, 90],
    [60, 140, 210],
    [240, 150, 40],
    [220, 70, 70],
    [150, 110, 210],
    [40, 170, 170],
    [230, 110, 170],
    [120, 170, 60],
    [200, 120, 60],
    [90, 110, 200],
    [190, 60, 130],
    [110, 110, 110],
    [70, 190, 220],
    [170, 150, 40],
];

impl PeriodScreen {
    fn lines(&self, app: &App, g: &Grid) -> Vec<Line> {
        let admin = &app.admin;
        let find = self.find.trim().to_lowercase();
        let n = g.keys.len();
        let matches = |c: usize| -> bool {
            fn any(admin: &Admin, c: usize, f: &str) -> bool {
                admin.categories[c].name.to_lowercase().contains(f) || admin.children(Some(c)).into_iter().any(|ch| any(admin, ch, f))
            }
            find.is_empty() || any(admin, c, &find)
        };
        fn walk(s: &PeriodScreen, admin: &Admin, g: &Grid, c: usize, depth: usize, top: usize, matches: &dyn Fn(usize) -> bool, searching: bool, out: &mut Vec<Line>) {
            if !matches(c) {
                return;
            }
            let name = admin.categories[c].name.clone();
            let kids = admin.children(Some(c));
            let group = !kids.is_empty();
            let open = group && (searching || !s.closed.contains(&name.to_lowercase()));
            let all = g.subtree(admin, c);
            let values = if open { g.of(&name) } else { all.clone() };
            let budget = g.budget.get(&name.to_lowercase()).cloned().unwrap_or_else(|| vec![None; g.keys.len()]);
            out.push(Line { cat: Some(c), name, depth, group, open, values, compare: all, budget, color: PALETTE[top % PALETTE.len()] });
            if open {
                for ch in kids {
                    walk(s, admin, g, ch, depth + 1, top, matches, searching, out);
                }
            }
        }
        let mut out = Vec::new();
        // "Rekeningen" and "Filters" are folders of the old program's tree, not categories with amounts
        let tops: Vec<usize> = admin.children(None).into_iter().filter(|&c| !matches!(admin.categories[c].name.to_lowercase().as_str(), "rekeningen" | "filters")).collect();
        for (k, c) in tops.into_iter().enumerate() {
            walk(self, admin, g, c, 0, k, &matches, !find.is_empty(), &mut out);
        }
        // amounts without a category, or with a category that is not in the tree
        let known: HashSet<String> = admin.categories.iter().map(|c| c.name.to_lowercase()).collect();
        let mut rest: Vec<(&String, &Vec<f64>)> = g.direct.iter().filter(|(k, _)| !known.contains(*k)).collect();
        rest.sort_by(|a, b| a.0.cmp(b.0));
        for (k, v) in rest {
            let name = if k.is_empty() { app.settings.unknown_cat_text.clone() } else { k.clone() };
            if find.is_empty() || name.to_lowercase().contains(&find) {
                out.push(Line { cat: None, name, depth: 0, group: false, open: false, values: v.clone(), compare: v.clone(), budget: vec![None; n], color: [150, 150, 150] });
            }
        }
        out
    }

    pub fn show(&mut self, app: &mut App, ctx: &Context) -> bool {
        if !self.open {
            self.was_open = false;
            return false;
        }
        if !self.was_open {
            // standard: open up to the 3rd level, deeper groups closed
            self.was_open = true;
            let admin = &app.admin;
            self.closed = (0..admin.categories.len()).filter(|&c| !admin.children(Some(c)).is_empty() && cat_depth(admin, c) >= 2).map(|c| admin.categories[c].name.to_lowercase()).collect();
            self.to_end = true;
        }
        let mut open = true;
        let mut print = false;
        let screen = ctx.content_rect();
        let size = [(screen.width() - 30.0).min(1600.0), (screen.height() - 50.0).min(1000.0)];
        let grid = build(app, self.period);
        let lines = self.lines(app, &grid);
        let dash = crate::dashboard::build(app);
        crate::app::popup(concat!(file!(), line!()), egui::Window::new("Totalen per periode").id(egui::Id::new("period_screen")).open(&mut open).default_size(size).max_size(size)).show(ctx, |ui| {
            // toolbar
            ui.horizontal(|ui| {
                let big = |t: &str| egui::Button::new(RichText::new(t).size(13.0)).min_size(vec2(64.0, 44.0));
                // the same date and account filter as in the main window
                app.compact_filter(ui);
                ui.add_space(14.0);
                for (k, name) in PERIODS.iter().enumerate() {
                    if ui.add(big(&format!("📅\n{name}")).selected(self.period == k as u8)).clicked() && self.period != k as u8 {
                        self.period = k as u8;
                        self.to_end = true;
                    }
                }
                ui.add_space(14.0);
                ui.vertical(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.find).hint_text("🔍 categorie").desired_width(180.0));
                    ui.weak("Snelfilter");
                });
                ui.add_space(14.0);
                if ui.add(big("🖨\nAfdrukken")).on_hover_text("Afdrukken, of opslaan als PDF (A4/A3) of CSV").clicked() {
                    print = true;
                }
            });
            ui.separator();
            egui::Panel::right("ps_side").resizable(true).default_size(300.0).show(ui, |ui| {
                let Some(d) = &dash else { return };
                let rect = ui.available_rect_before_wrap();
                ui.allocate_rect(rect, Sense::hover());
                let th = crate::dashboard::Theme::screen(ui.visuals(), app.settings.color_neg);
                let ops = crate::dashboard::rings(&d.income, &d.expense, rect.width(), rect.height(), th);
                crate::pdf::draw_ops(&ui.painter_at(rect), &ops, rect.min, 1.0);
            });
            egui::CentralPanel::default().show(ui, |ui| {
                self.table(ui, app, &grid, &lines);
            });
        });
        self.open = open;
        print
    }

    fn table(&mut self, ui: &mut egui::Ui, app: &App, g: &Grid, lines: &[Line]) {
        let n = g.keys.len();
        let fixed = W_POST + W_TOTAL + W_COURSE;
        let dark = ui.visuals().dark_mode;
        let text = ui.visuals().text_color();
        let weak = ui.visuals().weak_text_color();
        let neg = Color32::from_rgb(app.settings.color_neg[0], app.settings.color_neg[1], app.settings.color_neg[2]);
        let green_bg = if dark { Color32::from_rgb(40, 80, 58) } else { Color32::from_rgb(214, 240, 222) };
        let red_bg = if dark { Color32::from_rgb(92, 46, 48) } else { Color32::from_rgb(248, 218, 218) };
        let stripe = ui.visuals().faint_bg_color;
        let sel_bg = ui.visuals().selection.bg_fill;
        let font = FontId::proportional(14.0);
        let bold = FontId::proportional(14.5);
        let amount_color = |v: f64| if v < -0.0049 { neg } else if v.abs() < 0.005 { weak } else { text };
        let width = ui.available_width();
        // the period columns scroll sideways; Post, Totaal and Verloop stay in place
        let view = (width - fixed).max(W_CELL);
        let max_scroll = (W_CELL * n as f32 - view).max(0.0);
        if self.to_end {
            self.hscroll = max_scroll;
            self.to_end = false;
        }
        self.hscroll = self.hscroll.clamp(0.0, max_scroll);
        let hs = self.hscroll;
        let cell_x = |left: f32, k: usize| left + fixed + W_CELL * k as f32 - hs;
        let clip_cells = |r: Rect| Rect::from_min_max(pos2(r.left() + fixed, r.top()), r.max);
        let table_rect = ui.available_rect_before_wrap();
        // header
        let (r, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
        let p = ui.painter();
        p.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, weak));
        p.text(pos2(r.left() + 6.0, r.center().y), Align2::LEFT_CENTER, "Post", bold.clone(), text);
        p.text(pos2(r.left() + W_POST + W_TOTAL - 6.0, r.center().y), Align2::RIGHT_CENTER, "Totaal", bold.clone(), text);
        p.text(pos2(r.left() + W_POST + W_TOTAL + W_COURSE / 2.0, r.center().y), Align2::CENTER_CENTER, "Verloop", bold.clone(), text);
        let pc = p.with_clip_rect(clip_cells(r));
        for (k, key) in g.keys.iter().enumerate() {
            pc.text(pos2(cell_x(r.left(), k) + W_CELL - 8.0, r.center().y), Align2::RIGHT_CENTER, label(*key, self.period), bold.clone(), text);
        }
        let body_h = (ui.available_height() - ROW_H - 20.0).max(ROW_H);
        let mut menu_act: Option<u8> = None;
        egui::ScrollArea::vertical().max_height(body_h).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, l) in lines.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::click());
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let p = ui.painter();
                let selected = self.selected.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(&l.name));
                if selected {
                    p.rect_filled(r, 0.0, sel_bg);
                } else if i % 2 == 1 {
                    p.rect_filled(r, 0.0, stripe);
                }
                // Post: open/close arrow, colour mark and name
                let x0 = r.left() + 4.0 + l.depth as f32 * 18.0;
                if l.group {
                    let c = pos2(x0 + 7.0, r.center().y);
                    let pts = if l.open { vec![c + vec2(-5.0, -3.0), c + vec2(5.0, -3.0), c + vec2(0.0, 4.0)] } else { vec![c + vec2(-3.0, -5.0), c + vec2(4.0, 0.0), c + vec2(-3.0, 5.0)] };
                    p.add(egui::Shape::convex_polygon(pts, text, Stroke::NONE));
                    if resp.clicked() && resp.interact_pointer_pos().is_some_and(|q| q.x < c.x + 10.0) {
                        let key = l.name.to_lowercase();
                        if !self.closed.remove(&key) {
                            self.closed.insert(key);
                        }
                    }
                }
                let mark = Rect::from_center_size(pos2(x0 + 24.0, r.center().y), vec2(14.0, 14.0));
                p.rect_filled(mark, 3.0, Color32::from_rgb(l.color[0], l.color[1], l.color[2]));
                let name = crate::pdf::fit(&l.name, 10.5, false, W_POST - (x0 - r.left()) - 40.0);
                p.text(pos2(x0 + 37.0, r.center().y), Align2::LEFT_CENTER, name, font.clone(), text);
                // Totaal
                let total: f64 = l.values.iter().sum();
                p.text(pos2(r.left() + W_POST + W_TOTAL - 6.0, r.center().y), Align2::RIGHT_CENTER, fmt_amount(total), font.clone(), amount_color(total));
                // Verloop: a bar per period, up for income and down for expenses
                let cx = r.left() + W_POST + W_TOTAL + 4.0;
                let cw = W_COURSE - 8.0;
                let max = l.values.iter().fold(0.0f64, |m, v| m.max(v.abs()));
                let mid = r.center().y;
                p.line_segment([pos2(cx, mid), pos2(cx + cw, mid)], Stroke::new(0.6, weak));
                if max > 0.005 {
                    let bw = cw / n.max(1) as f32;
                    for (k, v) in l.values.iter().enumerate() {
                        let h = (v.abs() / max) as f32 * (ROW_H / 2.0 - 3.0);
                        if h < 0.5 {
                            continue;
                        }
                        let bx = cx + k as f32 * bw;
                        let (top, col) = if *v > 0.0 { (mid - h, Color32::from_rgb(46, 160, 90)) } else { (mid, Color32::from_rgb(220, 70, 70)) };
                        p.rect_filled(Rect::from_min_size(pos2(bx + bw * 0.12, top), vec2((bw * 0.76).max(1.0), h)), 0.0, col);
                    }
                }
                // the periods
                let pc = p.with_clip_rect(clip_cells(r));
                for k in 0..n {
                    let cell = Rect::from_min_size(pos2(cell_x(r.left(), k), r.top()), vec2(W_CELL, ROW_H));
                    if cell.right() < r.left() + fixed || cell.left() > r.right() {
                        continue;
                    }
                    if let Some(b) = l.budget.get(k).copied().flatten() {
                        if !selected {
                            let ok = l.compare[k] >= b - 0.005;
                            pc.rect_filled(cell.shrink2(vec2(1.0, 1.0)), 0.0, if ok { green_bg } else { red_bg });
                        }
                    }
                    let v = l.values[k];
                    pc.text(pos2(cell.right() - 8.0, cell.center().y), Align2::RIGHT_CENTER, fmt_amount(v), font.clone(), amount_color(v));
                }
                if resp.clicked() {
                    self.selected = Some(l.name.clone());
                }
                // right click: open or close every group at once
                resp.context_menu(|ui| {
                    if ui.button("Alles uitklappen").clicked() {
                        menu_act = Some(1);
                        ui.close();
                    }
                    if ui.button("Alles inklappen").clicked() {
                        menu_act = Some(0);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Open tot 2e niveau").clicked() {
                        menu_act = Some(2);
                        ui.close();
                    }
                    if ui.button("Open tot 3e niveau").clicked() {
                        menu_act = Some(3);
                        ui.close();
                    }
                });
                if l.budget.iter().any(|b| b.is_some()) {
                    resp.on_hover_text("Groen: binnen het budget. Rood: buiten het budget.");
                }
            }
        });
        match menu_act {
            Some(1) => self.closed.clear(),
            // 0: everything closed; 2 or 3: open up to that level, deeper groups closed
            Some(level) => {
                let admin = &app.admin;
                let keep_open = level.saturating_sub(1) as usize;
                self.closed = (0..admin.categories.len())
                    .filter(|&c| !admin.children(Some(c)).is_empty() && (level == 0 || cat_depth(admin, c) >= keep_open))
                    .map(|c| admin.categories[c].name.to_lowercase())
                    .collect();
            }
            None => {}
        }
        // Totaal row
        let (r, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
        let p = ui.painter();
        p.line_segment([r.left_top(), r.right_top()], Stroke::new(1.0, weak));
        p.text(pos2(r.left() + 6.0, r.center().y), Align2::LEFT_CENTER, "Totaal", bold.clone(), text);
        let total: f64 = g.grand.iter().sum();
        p.text(pos2(r.left() + W_POST + W_TOTAL - 6.0, r.center().y), Align2::RIGHT_CENTER, fmt_amount(total), bold.clone(), amount_color(total));
        let pc = p.with_clip_rect(clip_cells(r));
        for (k, v) in g.grand.iter().enumerate() {
            pc.text(pos2(cell_x(r.left(), k) + W_CELL - 8.0, r.center().y), Align2::RIGHT_CENTER, fmt_amount(*v), bold.clone(), amount_color(*v));
        }
        // the sideways scroll bar under the periods; the mouse wheel with Shift also scrolls sideways
        if max_scroll > 0.0 {
            let (bar, resp) = ui.allocate_exact_size(vec2(width, 12.0), Sense::click_and_drag());
            let track = Rect::from_min_max(pos2(bar.left() + fixed, bar.top() + 3.0), pos2(bar.right(), bar.bottom() - 1.0));
            let total_w = W_CELL * n as f32;
            let thumb_w = (track.width() * view / total_w).max(30.0);
            let thumb_x = track.left() + (track.width() - thumb_w) * (hs / max_scroll);
            let p = ui.painter();
            p.rect_filled(track, 4.0, stripe);
            let hot = resp.hovered() || resp.dragged();
            p.rect_filled(Rect::from_min_size(pos2(thumb_x, track.top()), vec2(thumb_w, track.height())), 4.0, if hot { text.gamma_multiply(0.6) } else { weak.gamma_multiply(0.6) });
            if resp.dragged() {
                self.hscroll += resp.drag_delta().x * total_w / track.width();
            } else if resp.clicked() {
                if let Some(q) = resp.interact_pointer_pos() {
                    self.hscroll = ((q.x - track.left() - thumb_w / 2.0) / (track.width() - thumb_w).max(1.0)) * max_scroll;
                }
            }
            if ui.rect_contains_pointer(table_rect) {
                let d = ui.input(|i| i.smooth_scroll_delta);
                let shift = ui.input(|i| i.modifiers.shift);
                if d.x != 0.0 {
                    self.hscroll -= d.x;
                } else if shift && d.y != 0.0 {
                    self.hscroll -= d.y;
                }
            }
        }
    }
}
