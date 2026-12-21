//! The Grafieken tab: mutations per period, balance over time, and categories (pie).

use crate::app::{rgb, App};
use crate::model::*;
use crate::reports::{period_key, period_label, PERIOD_NAMES};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Shape, Stroke, Ui};
use std::collections::BTreeMap;

pub const GRAPHS: [&str; 3] = ["Mutaties", "Saldo", "Categorieën"];

#[derive(Default)]
pub struct GraphState {}

const PALETTE: [Color32; 12] = [
    Color32::from_rgb(70, 130, 180),
    Color32::from_rgb(230, 126, 34),
    Color32::from_rgb(46, 204, 113),
    Color32::from_rgb(231, 76, 60),
    Color32::from_rgb(155, 89, 182),
    Color32::from_rgb(241, 196, 15),
    Color32::from_rgb(26, 188, 156),
    Color32::from_rgb(52, 73, 94),
    Color32::from_rgb(211, 84, 0),
    Color32::from_rgb(127, 140, 141),
    Color32::from_rgb(192, 57, 43),
    Color32::from_rgb(41, 128, 185),
];

fn dark(p: &egui::Painter) -> bool {
    p.ctx().global_style().visuals.dark_mode
}

fn fg(p: &egui::Painter) -> Color32 {
    p.ctx().global_style().visuals.strong_text_color()
}

pub fn show(ui: &mut Ui, app: &mut App) {
    ui.horizontal(|ui| {
        for (k, n) in GRAPHS.iter().enumerate() {
            ui.selectable_value(&mut app.settings.graph_type, k as u8, *n);
        }
        ui.separator();
        if app.settings.graph_type != 2 {
            ui.label("Periode");
            let p = (app.settings.graph_period as usize).min(2);
            egui::ComboBox::from_id_salt("g_period").selected_text(PERIOD_NAMES[p]).show_ui(ui, |ui| {
                for (k, n) in PERIOD_NAMES.iter().enumerate() {
                    ui.selectable_value(&mut app.settings.graph_period, k as u8, *n);
                }
            });
        } else {
            ui.checkbox(&mut app.settings.graph_percentage, "Percentages");
        }
        ui.checkbox(&mut app.settings.graph_text, "Bedragen tonen");
    });
    let posted = app.settings.filter_posted;
    let period = app.settings.graph_period.min(2);
    let (rect, _) = ui.allocate_exact_size(ui.available_size().max(egui::vec2(200.0, 100.0)), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
    let font = FontId::proportional(11.0);
    let neg = app.neg();
    let pos = app.pos();
    if app.shown.is_empty() {
        painter.text(rect.center(), Align2::CENTER_CENTER, "Geen transacties in het filter", font, Color32::GRAY);
        return;
    }
    match app.settings.graph_type {
        0 => {
            // income and expenses per period, without transfers
            let mut m: BTreeMap<(i32, u32), (f64, f64)> = BTreeMap::new();
            for (k, &i) in app.shown.iter().enumerate() {
                let t = &app.admin.transactions[i];
                if t.transfer {
                    continue;
                }
                let a = app.shown_amounts.get(k).map(|x| x.0).unwrap_or(t.amount);
                let e = m.entry(period_key(t.filter_date(posted), period)).or_insert((0.0, 0.0));
                if a >= 0.0 {
                    e.0 += a;
                } else {
                    e.1 += a;
                }
            }
            let data: Vec<(String, f64, f64)> = m.iter().map(|(k, v)| (period_label(*k, period), v.0, v.1)).collect();
            bars(&painter, rect, &data, pos, neg, app.settings.graph_text, &font);
        }
        1 => {
            // total balance of the shown accounts at the end of each period
            let mut accs: Vec<String> = app.shown.iter().map(|&i| app.admin.transactions[i].account.clone()).collect();
            accs.sort();
            accs.dedup();
            let mut keys: Vec<(i32, u32)> = app.shown.iter().map(|&i| period_key(app.admin.transactions[i].filter_date(posted), period)).collect();
            keys.sort();
            keys.dedup();
            let pts: Vec<(String, f64)> = keys
                .iter()
                .map(|k| {
                    let end = crate::reports::period_end(*k, period);
                    (period_label(*k, period), accs.iter().map(|a| app.admin.account_balance(a, Some(end), posted)).sum::<f64>())
                })
                .collect();
            line(&painter, rect, &pts, pos, neg, app.settings.graph_text, &font);
        }
        _ => {
            // expenses per top level category
            let mut m: BTreeMap<String, f64> = BTreeMap::new();
            for &i in &app.shown {
                let t = &app.admin.transactions[i];
                if t.transfer {
                    continue;
                }
                let mains: Vec<&Split> = t.main_splits().collect();
                if mains.is_empty() {
                    if t.amount < 0.0 {
                        *m.entry(app.settings.unknown_cat_text.clone()).or_insert(0.0) += -t.amount;
                    }
                } else {
                    for s in mains {
                        if s.amount < 0.0 {
                            let c = if s.category.is_empty() { app.settings.unknown_cat_text.clone() } else { app.admin.ancestor_at(&s.category, 0).unwrap_or(s.category.clone()) };
                            *m.entry(c).or_insert(0.0) += -s.amount;
                        }
                    }
                }
            }
            let mut v: Vec<(String, f64)> = m.into_iter().filter(|x| x.1 > 0.0).collect();
            v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            pie(&painter, rect, &v, app.settings.graph_percentage, app.settings.graph_text, &font);
        }
    }
}

fn axis(painter: &egui::Painter, plot: Rect, lo: f64, hi: f64, font: &FontId) -> impl Fn(f64) -> f32 {
    let span = (hi - lo).max(1.0);
    let y = move |v: f64| plot.bottom() - ((v - lo) / span) as f32 * plot.height();
    for k in 0..=4 {
        let v = lo + span * k as f64 / 4.0;
        let yy = y(v);
        painter.line_segment([Pos2::new(plot.left(), yy), Pos2::new(plot.right(), yy)], Stroke::new(1.0, if dark(painter) { Color32::from_gray(60) } else { Color32::from_gray(230) }));
        painter.text(Pos2::new(plot.left() - 4.0, yy), Align2::RIGHT_CENTER, fmt_amount(v), font.clone(), Color32::DARK_GRAY);
    }
    painter.line_segment([Pos2::new(plot.left(), y(0.0_f64.clamp(lo, hi))), Pos2::new(plot.right(), y(0.0_f64.clamp(lo, hi)))], Stroke::new(1.0, Color32::GRAY));
    y
}

fn labels_x(painter: &egui::Painter, plot: Rect, labels: &[String], font: &FontId) {
    let n = labels.len().max(1);
    let step = ((n as f32 * 60.0) / plot.width()).ceil().max(1.0) as usize;
    let w = plot.width() / n as f32;
    for (k, l) in labels.iter().enumerate() {
        if k % step == 0 {
            painter.text(Pos2::new(plot.left() + w * (k as f32 + 0.5), plot.bottom() + 3.0), Align2::CENTER_TOP, l, font.clone(), Color32::DARK_GRAY);
        }
    }
}

fn bars(painter: &egui::Painter, rect: Rect, data: &[(String, f64, f64)], pos: Color32, neg: Color32, text: bool, font: &FontId) {
    let plot = Rect::from_min_max(rect.min + egui::vec2(80.0, 10.0), rect.max - egui::vec2(10.0, 22.0));
    let hi = data.iter().map(|d| d.1).fold(0.0, f64::max);
    let lo = data.iter().map(|d| d.2).fold(0.0, f64::min);
    let y = axis(painter, plot, lo, hi, font);
    let w = plot.width() / data.len().max(1) as f32;
    for (k, (_, i, u)) in data.iter().enumerate() {
        let x0 = plot.left() + w * k as f32 + w * 0.15;
        let x1 = x0 + w * 0.7;
        painter.rect_filled(Rect::from_min_max(Pos2::new(x0, y(*i)), Pos2::new(x1, y(0.0))), 0.0, pos);
        painter.rect_filled(Rect::from_min_max(Pos2::new(x0, y(0.0)), Pos2::new(x1, y(*u))), 0.0, neg);
        if text {
            painter.text(Pos2::new((x0 + x1) / 2.0, y(*i) - 2.0), Align2::CENTER_BOTTOM, fmt_amount(*i), font.clone(), fg(painter));
            painter.text(Pos2::new((x0 + x1) / 2.0, y(*u) + 2.0), Align2::CENTER_TOP, fmt_amount(*u), font.clone(), fg(painter));
        }
    }
    labels_x(painter, plot, &data.iter().map(|d| d.0.clone()).collect::<Vec<_>>(), font);
}

fn line(painter: &egui::Painter, rect: Rect, pts: &[(String, f64)], pos: Color32, neg: Color32, text: bool, font: &FontId) {
    let plot = Rect::from_min_max(rect.min + egui::vec2(80.0, 10.0), rect.max - egui::vec2(10.0, 22.0));
    let hi = pts.iter().map(|d| d.1).fold(0.0, f64::max);
    let lo = pts.iter().map(|d| d.1).fold(0.0, f64::min);
    let y = axis(painter, plot, lo, hi, font);
    let w = plot.width() / pts.len().max(1) as f32;
    let points: Vec<Pos2> = pts.iter().enumerate().map(|(k, p)| Pos2::new(plot.left() + w * (k as f32 + 0.5), y(p.1))).collect();
    painter.add(Shape::line(points.clone(), Stroke::new(2.0, pos)));
    for (k, p) in points.iter().enumerate() {
        let c = if pts[k].1 < 0.0 { neg } else { pos };
        painter.circle_filled(*p, 3.0, c);
        if text {
            painter.text(*p - egui::vec2(0.0, 4.0), Align2::CENTER_BOTTOM, fmt_amount(pts[k].1), font.clone(), fg(painter));
        }
    }
    labels_x(painter, plot, &pts.iter().map(|d| d.0.clone()).collect::<Vec<_>>(), font);
}

fn pie(painter: &egui::Painter, rect: Rect, v: &[(String, f64)], pct: bool, text: bool, font: &FontId) {
    let total: f64 = v.iter().map(|x| x.1).sum();
    if total <= 0.0 {
        painter.text(rect.center(), Align2::CENTER_CENTER, "Geen uitgaven in het filter", font.clone(), Color32::GRAY);
        return;
    }
    let r = (rect.height().min(rect.width() * 0.5) / 2.0 - 12.0).max(20.0);
    let c = Pos2::new(rect.left() + r + 20.0, rect.center().y);
    let mut a0 = -std::f32::consts::FRAC_PI_2;
    for (k, (_, val)) in v.iter().enumerate() {
        let sweep = (*val / total) as f32 * std::f32::consts::TAU;
        let steps = ((sweep / 0.05).ceil() as usize).max(2);
        let mut pts = vec![c];
        for s in 0..=steps {
            let a = a0 + sweep * s as f32 / steps as f32;
            pts.push(c + egui::vec2(a.cos(), a.sin()) * r);
        }
        let col = PALETTE[k % PALETTE.len()];
        // draw as a fan of triangles (convex pieces) so large slices fill correctly
        for s in 1..pts.len() - 1 {
            painter.add(Shape::convex_polygon(vec![c, pts[s], pts[s + 1]], col, Stroke::NONE));
        }
        a0 += sweep;
    }
    // legend
    let mut y = rect.top() + 10.0;
    let x = c.x + r + 30.0;
    for (k, (name, val)) in v.iter().enumerate() {
        if y > rect.bottom() - 12.0 {
            break;
        }
        painter.rect_filled(Rect::from_min_size(Pos2::new(x, y), egui::vec2(10.0, 10.0)), 0.0, PALETTE[k % PALETTE.len()]);
        let mut label = name.clone();
        if pct {
            label.push_str(&format!("  {:.1}%", val / total * 100.0));
        }
        if text {
            label.push_str(&format!("  {}", fmt_amount(*val)));
        }
        painter.text(Pos2::new(x + 16.0, y + 5.0), Align2::LEFT_CENTER, label, font.clone(), fg(painter));
        y += 15.0;
    }
}
