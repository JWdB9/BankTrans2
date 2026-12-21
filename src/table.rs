//! The transaction table: header with sorting, resizable and hideable columns, virtual rows.

use crate::app::{rgb, Act, App, CHECK_COLS, COLS, COL_W, RIGHT_COLS};
use crate::model::*;
use eframe::egui::{self, text::LayoutJob, Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, TextFormat, Ui};

const SEL_BG: Color32 = Color32::from_rgb(0, 120, 215);

/// Colours of the table for the light and the dark look.
struct Pal {
    header: Color32,
    hover: Color32,
    text: Color32,
    stripe: Color32,
    grid: Color32,
    boxfill: Color32,
    current: Color32,
}

fn pal(ui: &Ui) -> Pal {
    if ui.visuals().dark_mode {
        Pal {
            header: Color32::from_gray(45),
            hover: Color32::from_rgb(50, 65, 90),
            text: Color32::from_gray(225),
            stripe: Color32::from_gray(34),
            grid: Color32::from_gray(55),
            boxfill: Color32::from_gray(25),
            current: Color32::from_gray(170),
        }
    } else {
        Pal {
            header: Color32::from_rgb(240, 240, 240),
            hover: Color32::from_rgb(229, 243, 255),
            text: Color32::BLACK,
            stripe: Color32::from_rgb(247, 247, 247),
            grid: Color32::from_rgb(225, 225, 225),
            boxfill: Color32::WHITE,
            current: Color32::from_rgb(90, 90, 90),
        }
    }
}

fn text_galley(ui: &Ui, text: &str, font: &FontId, color: Color32, width: f32, italic: bool) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::single_section(text.replace('\n', " "), TextFormat { font_id: font.clone(), color, italics: italic, ..Default::default() });
    job.wrap.max_width = width.max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    ui.painter().layout_job(job)
}

pub fn visible_columns(app: &App) -> Vec<usize> {
    let mut order: Vec<usize> = app.settings.column_order.iter().copied().filter(|c| *c < COLS.len()).collect();
    for c in 0..COLS.len() {
        if !order.contains(&c) {
            order.push(c);
        }
    }
    order.into_iter().filter(|c| !app.settings.hidden_columns.contains(c)).collect()
}

pub fn show(ui: &mut Ui, app: &mut App) {
    if app.settings.column_widths.len() != COLS.len() {
        app.settings.column_widths = COL_W.to_vec();
    }
    let size = app.settings.font_size;
    let row_h = (size + 5.0 + app.settings.row_spacing).round();
    let cols = visible_columns(app);
    let total_w: f32 = cols.iter().map(|&c| app.settings.column_widths[c]).sum();
    let font = FontId::proportional(size);
    ui.spacing_mut().item_spacing.y = 0.0;
    // the width of the table area, for "Alle kolommen tonen"
    let avail = ui.available_width();
    ui.data_mut(|d| d.insert_temp(egui::Id::new("tbl_avail"), avail));
    if !app.shown.is_empty() {
        match ui.data_mut(|d| d.remove_temp::<u8>(egui::Id::new("col_cmd"))) {
            Some(1) => fit_to_window(ui, app),
            Some(2) => {
                for k in visible_columns(app) {
                    app.settings.column_widths[k] = fit_width(ui, app, k);
                }
            }
            _ => {}
        }
    }
    egui::ScrollArea::horizontal().id_salt("tbl_h").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let width = total_w.max(ui.available_width());
        header(ui, app, &cols, row_h + 2.0, &font, width);
        let n = app.shown.len();
        let range_id = egui::Id::new("tbl_visible_range");
        let last: Option<(usize, usize)> = ui.data(|d| d.get_temp(range_id));
        let mut sa = egui::ScrollArea::vertical().id_salt("tbl_v").auto_shrink([false, false]);
        let mut scroll_me: Option<usize> = None;
        if let Some(pos) = app.scroll_to.take() {
            match last {
                Some((a, b)) if pos >= a && pos < b => scroll_me = Some(pos),
                _ => sa = sa.vertical_scroll_offset((pos.saturating_sub(3)) as f32 * row_h),
            }
        }
        sa.show_rows(ui, row_h, n, |ui, range| {
            ui.data_mut(|d| d.insert_temp(range_id, (range.start, range.end)));
            for pos in range {
                row(ui, app, pos, &cols, row_h, &font, width, scroll_me == Some(pos));
            }
        });
    });
}

fn header(ui: &mut Ui, app: &mut App, cols: &[usize], h: f32, font: &FontId, width: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, h), Sense::hover());
    let painter = ui.painter_at(rect);
    let p = pal(ui);
    painter.rect_filled(rect, 0.0, p.header);
    painter.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, p.grid));
    let mut x = rect.left();
    for &c in cols {
        let w = app.settings.column_widths[c];
        let cell = Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(w, h));
        let resp = ui.interact(cell.shrink2(egui::vec2(3.0, 0.0)), egui::Id::new(("hdr", c)), Sense::click());
        if resp.hovered() {
            painter.rect_filled(cell, 0.0, p.hover);
        }
        let mut title = COLS[c].to_string();
        if app.sort_col == c {
            title = format!("{} {}", title, if app.sort_desc { "▼" } else { "▲" });
        }
        let g = text_galley(ui, &title, font, p.text, w - 8.0, false);
        painter.galley(egui::pos2(cell.left() + 4.0, cell.center().y - g.size().y / 2.0), g, p.text);
        painter.line_segment([cell.right_top(), cell.right_bottom()], Stroke::new(1.0, p.grid));
        if resp.clicked() {
            if app.sort_col == c {
                app.sort_desc = !app.sort_desc;
            } else {
                app.sort_col = c;
                app.sort_desc = matches!(c, 0 | 10) && app.settings.sort_desc;
            }
            app.needs_refresh = true;
        }
        resp.context_menu(|ui| header_menu(ui, app, c));
        // resize grip
        let grip = Rect::from_min_max(egui::pos2(cell.right() - 3.0, cell.top()), egui::pos2(cell.right() + 3.0, cell.bottom()));
        let g = ui.interact(grip, egui::Id::new(("hdr_grip", c)), Sense::drag());
        if g.hovered() || g.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if g.dragged() {
            let nw = (app.settings.column_widths[c] + g.drag_delta().x).clamp(20.0, 1200.0);
            app.settings.column_widths[c] = nw;
        }
        x += w;
    }
}

fn header_menu(ui: &mut Ui, app: &mut App, c: usize) {
    ui.label(egui::RichText::new("Kolommen").strong());
    for k in 0..COLS.len() {
        let mut on = !app.settings.hidden_columns.contains(&k);
        if ui.checkbox(&mut on, COLS[k]).changed() {
            if on {
                app.settings.hidden_columns.retain(|x| *x != k);
            } else if visible_columns(app).len() > 1 {
                app.settings.hidden_columns.push(k);
            }
        }
    }
    if ui.button("Alle kolommen tonen").on_hover_text("Alle zichtbare kolommen passend in het venster, zonder horizontaal schuiven").clicked() {
        fit_to_window(ui, app);
        ui.close();
    }
    ui.separator();
    if ui.button("Kolombreedte optimaliseren").on_hover_text("Deze kolom zo breed dat alle inhoud zichtbaar is").clicked() {
        app.settings.column_widths[c] = fit_width(ui, app, c);
        ui.close();
    }
    if ui.button("Alle kolombreedtes optimaliseren").on_hover_text("Alle zichtbare kolommen zo breed dat alle inhoud zichtbaar is").clicked() {
        for k in visible_columns(app) {
            app.settings.column_widths[k] = fit_width(ui, app, k);
        }
        ui.close();
    }
    ui.separator();
    let mut order: Vec<usize> = visible_columns(app);
    let pos = order.iter().position(|&x| x == c);
    if ui.button("Kolom naar links").clicked() {
        if let Some(p) = pos.filter(|p| *p > 0) {
            order.swap(p, p - 1);
            set_order(app, order.clone());
        }
        ui.close();
    }
    if ui.button("Kolom naar rechts").clicked() {
        if let Some(p) = pos.filter(|p| p + 1 < order.len()) {
            order.swap(p, p + 1);
            set_order(app, order);
        }
        ui.close();
    }
    if ui.button("Standaard kolommen").clicked() {
        let d = crate::settings::Settings::default();
        app.settings.column_order = d.column_order;
        app.settings.hidden_columns = d.hidden_columns;
        app.settings.column_widths = COL_W.to_vec();
        ui.close();
    }
}

/// The width that shows the header and the full text of every shown row in column `c`.
fn fit_width(ui: &Ui, app: &App, c: usize) -> f32 {
    let font = FontId::proportional(app.settings.font_size);
    let measure = |s: &str| ui.painter().layout_no_wrap(s.replace('\n', " "), font.clone(), Color32::BLACK).size().x;
    // room for the header text plus a sort arrow
    let mut w = measure(&format!("{} ▼", COLS[c])) + 10.0;
    if CHECK_COLS.contains(&c) {
        return w.clamp(24.0, 1200.0);
    }
    let mut seen = std::collections::HashSet::new();
    for (pos, &i) in app.shown.iter().enumerate() {
        let text = if c == 5 {
            fmt_amount(app.shown_amounts.get(pos).map(|a| a.0).unwrap_or(app.admin.transactions[i].amount))
        } else {
            app.cell(i, c)
        };
        if !text.is_empty() && seen.insert(text.clone()) {
            w = w.max(measure(&text) + 8.0);
        }
    }
    w.clamp(20.0, 1200.0).ceil()
}

/// Resizes the visible columns so together they are exactly as wide as the table area.
/// Starts from the optimal widths. If they fit, the spare room is shared in proportion; if not, narrow
/// columns keep their full width and the widest ones share what is left.
fn fit_to_window(ui: &Ui, app: &mut App) {
    let avail: f32 = ui.data(|d| d.get_temp(egui::Id::new("tbl_avail"))).unwrap_or(1000.0);
    let target = (avail - 16.0).max(100.0); // room for the vertical scroll bar
    let cols = visible_columns(app);
    let opt: Vec<f32> = cols.iter().map(|&c| fit_width(ui, app, c)).collect();
    let fixed = 0.0f32;
    let flex: f32 = opt.iter().sum();
    let room = (target - fixed).max(0.0);
    let mut widths: Vec<f32> = opt.clone();
    let flex_idx: Vec<usize> = (0..cols.len()).collect();
    if flex <= room {
        // everything fits: share the spare room in proportion
        let factor = if flex > 0.0 { room / flex } else { 1.0 };
        for &k in &flex_idx {
            widths[k] = opt[k] * factor;
        }
    } else {
        // too wide: short columns keep their full width, the widest ones share what is left
        let mut order = flex_idx.clone();
        order.sort_by(|a, b| opt[*a].total_cmp(&opt[*b]));
        let mut left = room;
        let mut n = order.len();
        for &k in &order {
            let share = left / n as f32;
            widths[k] = opt[k].min(share).max(24.0);
            left -= widths[k];
            n -= 1;
        }
    }
    for (k, &c) in cols.iter().enumerate() {
        app.settings.column_widths[c] = widths[k].floor();
    }
}

fn set_order(app: &mut App, visible: Vec<usize>) {
    let mut order = visible;
    for c in 0..COLS.len() {
        if !order.contains(&c) {
            order.push(c);
        }
    }
    app.settings.column_order = order;
}

#[allow(clippy::too_many_arguments)]
fn row(ui: &mut Ui, app: &mut App, pos: usize, cols: &[usize], h: f32, font: &FontId, width: f32, scroll_me: bool) {
    let i = app.shown[pos];
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, h), Sense::click_and_drag());
    if scroll_me {
        resp.scroll_to_me(None);
    }
    if !ui.is_rect_visible(rect) {
        return;
    }
    let sel = app.selected.contains(&i);
    let painter = ui.painter_at(rect);
    let p = pal(ui);
    if sel {
        painter.rect_filled(rect, 0.0, SEL_BG);
    } else if pos % 2 == 1 {
        painter.rect_filled(rect, 0.0, p.stripe);
    }
    // the transactions of a clicked outlier: yellow, or a yellow edge when the row is selected
    if app.marked.as_ref().is_some_and(|m| m.ids.contains(&app.admin.transactions[i].id)) {
        let yellow = if ui.visuals().dark_mode { Color32::from_rgb(120, 104, 0) } else { Color32::from_rgb(255, 240, 120) };
        let area = if sel { Rect::from_min_size(rect.min, egui::vec2(6.0, h)) } else { rect };
        painter.rect_filled(area, 0.0, yellow);
    }
    if app.current == Some(i) {
        painter.rect_stroke(rect.shrink(0.5), 0.0, Stroke::new(1.0, p.current), StrokeKind::Inside);
    }
    let (shown_amount, partial) = app.shown_amounts.get(pos).copied().unwrap_or((app.admin.transactions[i].amount, false));
    let neg = app.neg();
    let posc = app.pos();
    let mut x = rect.left();
    for &c in cols {
        let w = app.settings.column_widths[c];
        let cell = Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(w, h));
        if CHECK_COLS.contains(&c) {
            let on = app.check_value(i, c);
            let b = Rect::from_center_size(cell.center(), egui::vec2(11.0, 11.0));
            painter.rect_filled(b, 1.0, p.boxfill);
            painter.rect_stroke(b, 1.0, Stroke::new(1.0, Color32::from_rgb(140, 140, 140)), StrokeKind::Inside);
            if on {
                let s = Stroke::new(1.6, p.text);
                painter.line_segment([b.left_center() + egui::vec2(2.0, 0.0), b.center_bottom() + egui::vec2(0.0, -2.5)], s);
                painter.line_segment([b.center_bottom() + egui::vec2(0.0, -2.5), b.right_top() + egui::vec2(-2.0, 2.5)], s);
            }
        } else {
            let (text, color, italic) = match c {
                5 => {
                    let col = if sel || !app.settings.color_amounts { None } else if shown_amount < -0.0049 { Some(neg) } else { Some(posc) };
                    (fmt_amount(shown_amount), col, partial)
                }
                14 | 15 => {
                    let t = app.cell(i, c);
                    let v = app.balances.get(&app.admin.transactions[i].id).map(|b| if c == 14 { b.0 } else { b.1 }).unwrap_or(0.0);
                    let col = if sel || !app.settings.color_balances { None } else if v < -0.0049 { Some(neg) } else { Some(posc) };
                    (t, col, false)
                }
                _ => (app.cell(i, c), None, false),
            };
            if !text.is_empty() {
                let color = color.unwrap_or(if sel { Color32::WHITE } else { p.text });
                let g = text_galley(ui, &text, font, color, w - 6.0, italic);
                let gy = cell.center().y - g.size().y / 2.0;
                let right = RIGHT_COLS.contains(&c) && !(c == 5 && app.settings.amount_alignment == 1 && shown_amount > 0.0);
                let gx = if right { cell.right() - 3.0 - g.size().x } else { cell.left() + 3.0 };
                painter.with_clip_rect(cell).galley(egui::pos2(gx, gy), g, color);
            }
        }
        painter.line_segment([cell.right_top(), cell.right_bottom()], Stroke::new(1.0, p.grid));
        x += w;
    }
    let _ = Align2::LEFT_CENTER;

    // interaction
    // drag the selected rows (or this row, if it is not selected) onto a category in Elementenbeheer
    if resp.drag_started_by(egui::PointerButton::Primary) {
        if !app.selected.contains(&i) {
            app.selected.clear();
            app.selected.insert(i);
            app.current = Some(i);
            app.anchor = Some(pos);
        }
        resp.dnd_set_drag_payload(crate::app::DragRows(app.selection_sorted()));
    }
    if resp.clicked() || resp.secondary_clicked() {
        let m = ui.input(|inp| inp.modifiers);
        if resp.secondary_clicked() && sel {
            // keep the selection for the context menu
            app.current = Some(i);
        } else if m.command && resp.clicked() {
            if !app.selected.insert(i) {
                app.selected.remove(&i);
            }
            app.current = Some(i);
            app.anchor = Some(pos);
        } else if m.shift && resp.clicked() {
            let a = app.anchor.unwrap_or(pos);
            let (lo, hi) = if a <= pos { (a, pos) } else { (pos, a) };
            app.selected = app.shown[lo..=hi.min(app.shown.len() - 1)].iter().copied().collect();
            app.current = Some(i);
        } else {
            app.selected.clear();
            app.selected.insert(i);
            app.current = Some(i);
            app.anchor = Some(pos);
        }
        if !app.edit.active {
            let t = app.admin.transactions[i].clone();
            app.edit.load(&t, Some(i));
        }
    }
    if resp.double_clicked() {
        match app.settings.double_click {
            0 => {}
            _ => app.pending.push(Act::Edit),
        }
    }
    resp.context_menu(|ui| row_menu(ui, app, i));
}

/// "Zoek ... op internet" for the name of the other party (or the description when there is no name).
pub fn company_item(ui: &mut Ui, app: &mut App, i: usize) {
    let t = &app.admin.transactions[i];
    let raw = if t.ref_name.trim().is_empty() { t.description.clone() } else { t.ref_name.clone() };
    let name = crate::company::clean_name(&raw);
    if name.is_empty() {
        return;
    }
    let short: String = if name.chars().count() > 34 { name.chars().take(33).chain(['…']).collect() } else { name };
    if ui.button(format!("Zoek '{short}' op internet")).on_hover_text("Zoekresultaten over het bedrijf in een klein venster. Alleen de naam en plaats worden verstuurd.").clicked() {
        app.pending.push(Act::Company(i));
        ui.close();
    }
    ui.separator();
}

fn cat_menu(ui: &mut Ui, app: &mut App, parent: Option<usize>) {
    for c in app.admin.children(parent) {
        let name = app.admin.categories[c].name.clone();
        if app.admin.has_children(c) {
            ui.menu_button(name.clone(), |ui| {
                if app.settings.cat_allow_parents && ui.button(format!("{name} (deze)")).clicked() {
                    app.pending.push(Act::AssignCategory(name.clone()));
                    ui.close();
                }
                cat_menu(ui, app, Some(c));
            });
        } else if ui.button(&name).clicked() {
            app.pending.push(Act::AssignCategory(name.clone()));
            ui.close();
        }
    }
}

fn row_menu(ui: &mut Ui, app: &mut App, i: usize) {
    company_item(ui, app, i);
    ui.menu_button("Categorie toekennen", |ui| {
        egui::ScrollArea::vertical().max_height(500.0).show(ui, |ui| cat_menu(ui, app, None));
    });
    if ui.button("Categorie verwijderen").clicked() {
        app.pending.push(Act::CatClearSelected);
        ui.close();
    }
    if ui.button("Automatisch categoriseren").clicked() {
        app.pending.push(Act::CatSelected);
        ui.close();
    }
    if ui.button("Splitsen...").on_hover_text("Het bedrag verdelen over 2, 3, 4, 5 of meer delen, elk met een eigen bedrag en categorie").clicked() {
        app.pending.push(Act::SplitTx(app.admin.transactions[i].id));
        ui.close();
    }
    ui.separator();
    if ui.button("Aanpassen").clicked() {
        app.pending.push(Act::Edit);
        ui.close();
    }
    if ui.button("Kopiëren").clicked() {
        app.pending.push(Act::Copy);
        ui.close();
    }
    if ui.button("Verwijderen").clicked() {
        app.pending.push(Act::Delete);
        ui.close();
    }
    let transfer = app.admin.transactions[i].transfer;
    if ui.button(if transfer { "Geen overboeking" } else { "Markeren als overboeking" }).clicked() {
        for k in app.selection_sorted() {
            app.admin.transactions[k].transfer = !transfer;
        }
        app.changed();
        ui.close();
    }
    ui.separator();
    if ui.button("Bijlage toevoegen...").clicked() {
        app.pending.push(Act::AddAttachment);
        ui.close();
    }
    if !app.admin.transactions[i].attachment.is_empty() && ui.button("Bijlage openen").clicked() {
        app.pending.push(Act::OpenAttachment);
        ui.close();
    }
    ui.separator();
    let refacc = app.admin.transactions[i].ref_account.clone();
    if !refacc.is_empty() && ui.button("Filter op deze tegenrekening").clicked() {
        app.ftext.ref_account = refacc;
        app.apply_filter_text();
        ui.close();
    }
    if let Some(cat) = app.admin.transactions[i].single_category().map(|s| s.to_string()) {
        if ui.button("Filter op deze categorie").clicked() {
            app.filter.category = CatFilter::One(cat);
            app.needs_refresh = true;
            ui.close();
        }
    }
    let desc = app.admin.transactions[i].description.clone();
    if !desc.is_empty() && ui.button("Filter op deze omschrijving").clicked() {
        app.ftext.text = desc;
        app.apply_filter_text();
        ui.close();
    }
}
