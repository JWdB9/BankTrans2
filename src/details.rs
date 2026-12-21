//! The Details panel: one transaction, its split categories and extra categories.

use crate::app::{rgb, Act, App};
use crate::model::*;
use eframe::egui::{self, RichText, Ui};

fn ro_text(ui: &mut Ui, s: &mut String, enabled: bool, width: f32) -> egui::Response {
    ui.add_enabled(enabled, egui::TextEdit::singleline(s).desired_width(width))
}

fn cat_combo(ui: &mut Ui, app_cats: &[(String, usize)], id: (usize, usize, bool), value: &mut String, width: f32) {
    egui::ComboBox::from_id_salt(("split_cat", id.0, id.1, id.2)).width(width).selected_text(value.clone()).show_ui(ui, |ui| {
        ui.selectable_value(value, String::new(), "");
        for (name, depth) in app_cats {
            ui.selectable_value(value, name.clone(), format!("{}{}", "    ".repeat(*depth), name));
        }
    });
}

pub fn show(ui: &mut Ui, app: &mut App) {
    let editing = app.edit.active;
    let has = app.current.is_some() || editing;
    // action bar
    ui.horizontal(|ui| {
        if ui.add_enabled(!editing && app.current.is_some(), egui::Button::new("Aanpassen").frame(false)).clicked() {
            app.pending.push(Act::Edit);
        }
        if ui.add_enabled(!editing, egui::Button::new("Toevoegen").frame(false)).clicked() {
            app.pending.push(Act::Add);
        }
        if ui.add_enabled(!editing && app.current.is_some(), egui::Button::new("Kopiëren").frame(false)).clicked() {
            app.pending.push(Act::Copy);
        }
        if ui.add_enabled(!editing && app.current.is_some(), egui::Button::new("Verwijderen").frame(false)).clicked() {
            app.pending.push(Act::Delete);
        }
        if ui.add_enabled(editing, egui::Button::new("Opslaan").frame(false)).clicked() {
            if let Err(e) = save_edit(app) {
                app.info("Details", e);
            }
        }
        if ui.add_enabled(editing, egui::Button::new("Annuleren").frame(false)).clicked() {
            app.edit.active = false;
            app.edit.new = false;
            if let Some(c) = app.current {
                let t = app.admin.transactions[c].clone();
                app.edit.load(&t, Some(c));
            } else {
                app.edit = Default::default();
            }
        }
        if ui.add_enabled(!editing, egui::Button::new("Vorige").frame(false)).clicked() {
            app.pending.push(Act::Prev);
        }
        if ui.add_enabled(!editing, egui::Button::new("Volgende").frame(false)).clicked() {
            app.pending.push(Act::Next);
        }
    });
    ui.separator();
    if !has {
        ui.weak("Selecteer een transactie.");
        return;
    }
    // keep the buffer in line with the current row when not editing
    if !editing {
        if let Some(c) = app.current {
            if app.edit.index != Some(c) || app.edit.t.id != app.admin.transactions[c].id {
                let t = app.admin.transactions[c].clone();
                app.edit.load(&t, Some(c));
            }
        }
    }
    let all = editing && (app.edit.new || app.settings.edit_all_fields);
    let some = editing;
    let (bal, total) = app.edit.index.and_then(|i| app.balances.get(&app.admin.transactions[i].id).copied()).unwrap_or((0.0, 0.0));
    let cats: Vec<(String, usize)> = app.admin.tree_order().into_iter().map(|(c, d)| (app.admin.categories[c].name.clone(), d)).collect();
    let neg = app.neg();
    let pos = app.pos();
    let avail = ui.available_width();
    let right_w = (avail * 0.30).max(260.0);
    let mid_w = 230.0;
    let left_w = (avail - right_w - mid_w - 30.0).max(300.0);
    let field_w = left_w - 150.0;

    let mut open_att = false;
    let mut lookup: Option<usize> = None;
    ui.horizontal_top(|ui| {
        // left column
        ui.vertical(|ui| {
            ui.set_width(left_w);
            let e = &mut app.edit;
            egui::Grid::new("det_left").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                ui.label("Rekening");
                ro_text(ui, &mut e.t.account, all, field_w);
                ui.end_row();
                ui.label("Rente-/boekingsdatum");
                ui.horizontal(|ui| {
                    ro_text(ui, &mut e.interest, all, 90.0);
                    ro_text(ui, &mut e.posted, all, 90.0);
                });
                ui.end_row();
                ui.label("Bedrag");
                ui.horizontal(|ui| {
                    let v = parse_amount_nl(&e.amount).unwrap_or(0.0);
                    let col = if v < -0.0049 { neg } else { pos };
                    ui.add_enabled(all, egui::TextEdit::singleline(&mut e.amount).desired_width(90.0).text_color(col).horizontal_align(egui::Align::Max));
                    ro_text(ui, &mut e.t.currency, all, 50.0);
                });
                ui.end_row();
                ui.label("Tegenrekening/BIC");
                ui.horizontal(|ui| {
                    ro_text(ui, &mut e.t.ref_account, all, (field_w - 100.0).max(80.0));
                    ro_text(ui, &mut e.t.ref_bic, all, 90.0);
                });
                ui.end_row();
                let l = ui.add(egui::Label::new("Ten name van").sense(egui::Sense::click()));
                let r = ro_text(ui, &mut e.t.ref_name, all, field_w);
                if let Some(i) = e.index {
                    // right click: details of the company
                    let area = ui.interact(r.rect, ui.id().with("ref_name_menu"), egui::Sense::click());
                    for x in [l, area] {
                        if !editing {
                            x.context_menu(|ui| {
                                if ui.button("Zoek bedrijf op internet").clicked() {
                                    lookup = Some(i);
                                    ui.close();
                                }
                            });
                        }
                    }
                }
                ui.end_row();
                ui.label("Omschrijving");
                ro_text(ui, &mut e.t.description, all, field_w);
                ui.end_row();
                ui.label("Opmerkingen");
                ui.add_enabled(some, egui::TextEdit::multiline(&mut e.t.remarks).desired_width(field_w).desired_rows(3));
                ui.end_row();
                ui.label("Bijlage");
                ui.horizontal(|ui| {
                    ro_text(ui, &mut e.t.attachment, some, (field_w - 60.0).max(80.0));
                    if ui.add_enabled(!e.t.attachment.is_empty(), egui::Button::new("Open")).clicked() {
                        open_att = true;
                    }
                });
                ui.end_row();
            });
        });
        if let Some(i) = lookup {
            app.pending.push(Act::Company(i));
        }
        if open_att {
            app.pending.push(Act::OpenAttachment);
        }
        ui.separator();
        // middle column
        ui.vertical(|ui| {
            ui.set_width(mid_w);
            let e = &mut app.edit;
            egui::Grid::new("det_mid").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                ui.label("Saldo");
                ui.label(RichText::new(fmt_amount(bal)).color(if bal < -0.0049 { neg } else { pos }));
                ui.end_row();
                ui.label("Totaalsaldo");
                ui.label(RichText::new(fmt_amount(total)).color(if total < -0.0049 { neg } else { pos }));
                ui.end_row();
                ui.label("Overboeking");
                ui.add_enabled(some, egui::Checkbox::without_text(&mut e.t.transfer));
                ui.end_row();
                ui.label("Handmatig toegekend");
                ui.add_enabled(some, egui::Checkbox::without_text(&mut e.t.manual));
                ui.end_row();
                ui.label("Bankcode");
                ro_text(ui, &mut e.t.bank_code, all, 100.0);
                ui.end_row();
                ui.label("Banktype");
                ro_text(ui, &mut e.t.bank_type, all, 100.0);
                ui.end_row();
                ui.label("Type");
                let ty = app.admin.type_of(&e.t);
                ui.label(ty);
                ui.end_row();
            });
        });
        ui.separator();
        // right column: split categories and extra categories
        ui.vertical(|ui| {
            ui.set_width(right_w);
            split_table(ui, app, &cats, false, right_w);
            ui.add_space(6.0);
            split_table(ui, app, &cats, true, right_w);
        });
    });
}

fn split_table(ui: &mut Ui, app: &mut App, cats: &[(String, usize)], extra: bool, width: f32) {
    let editing = app.edit.active;
    let mut start_edit = false;
    let mut add = false;
    let mut remove: Option<usize> = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new(if extra { "Extra categorie(ën)" } else { "Categorie(ën)" }).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("−").on_hover_text("Regel verwijderen").clicked() {
                if editing {
                    // remove the last line of this kind
                    remove = app.edit.t.splits.iter().rposition(|s| s.extra == extra);
                } else {
                    start_edit = true;
                }
            }
            if ui.small_button("+").on_hover_text("Regel toevoegen").clicked() {
                add = true;
                if !editing {
                    start_edit = true;
                }
            }
        });
    });
    if start_edit && app.current.is_some() {
        let c = app.current.unwrap();
        let t = app.admin.transactions[c].clone();
        app.edit.load(&t, Some(c));
        app.edit.active = true;
        app.edit.new = false;
    }
    if add && app.edit.active {
        let amount = if extra || app.edit.t.main_splits().next().is_some() { 0.0 } else { parse_amount_nl(&app.edit.amount).unwrap_or(app.edit.t.amount) };
        app.edit.t.splits.push(Split { category: String::new(), remarks: String::new(), amount, extra });
        app.edit.split_amounts.push(fmt_amount(amount));
    }
    if let Some(k) = remove {
        app.edit.t.splits.remove(k);
        if k < app.edit.split_amounts.len() {
            app.edit.split_amounts.remove(k);
        }
    }
    let editing = app.edit.active;
    egui::Frame::new().stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(200, 200, 200))).inner_margin(4.0).show(ui, |ui| {
        ui.set_min_height(if extra { 50.0 } else { 70.0 });
        ui.set_width(width - 10.0);
        let cat_w = if extra { width * 0.45 } else { width * 0.38 };
        egui::Grid::new(("splits", extra)).num_columns(if extra { 2 } else { 3 }).striped(true).spacing([6.0, 2.0]).show(ui, |ui| {
            ui.label(RichText::new(if extra { "Extra categorie(ën)" } else { "Categorie(ën)" }).small());
            if !extra {
                ui.label(RichText::new("(Splits)bedrag").small());
            }
            ui.label(RichText::new("Opmerkingen").small());
            ui.end_row();
            let e = &mut app.edit;
            while e.split_amounts.len() < e.t.splits.len() {
                let k = e.split_amounts.len();
                e.split_amounts.push(fmt_amount(e.t.splits[k].amount));
            }
            for k in 0..e.t.splits.len() {
                if e.t.splits[k].extra != extra {
                    continue;
                }
                if editing {
                    let mut cat = e.t.splits[k].category.clone();
                    cat_combo(ui, cats, (k, 0, extra), &mut cat, cat_w);
                    e.t.splits[k].category = cat;
                    if !extra {
                        ui.add(egui::TextEdit::singleline(&mut e.split_amounts[k]).desired_width(80.0).horizontal_align(egui::Align::Max));
                    }
                    ui.add(egui::TextEdit::singleline(&mut e.t.splits[k].remarks).desired_width(f32::INFINITY));
                } else {
                    let s = &e.t.splits[k];
                    ui.label(&s.category);
                    if !extra {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(fmt_amount(s.amount)));
                    }
                    ui.label(&s.remarks);
                }
                ui.end_row();
            }
        });
    });
}

pub fn save_edit(app: &mut App) -> Result<(), String> {
    let e = &mut app.edit;
    let interest = if e.interest.trim().is_empty() { None } else { Some(parse_date_nl(&e.interest).ok_or("De rentedatum is niet geldig (dd/mm/jjjj).")?) };
    let posted = if e.posted.trim().is_empty() { None } else { Some(parse_date_nl(&e.posted).ok_or("De boekingsdatum is niet geldig (dd/mm/jjjj).")?) };
    let (interest, posted) = match (interest, posted) {
        (Some(a), Some(b)) => (a, b),
        (Some(a), None) => (a, a),
        (None, Some(b)) => (b, b),
        (None, None) => return Err("Er is geen datum ingegeven.".into()),
    };
    let amount = parse_amount_nl(&e.amount).ok_or("Het bedrag is niet geldig.")?;
    let mut t = e.t.clone();
    t.interest_date = interest;
    t.posted_date = posted;
    t.amount = round2(amount);
    t.account = normalize_account(&t.account);
    t.ref_account = normalize_account(&t.ref_account);
    if t.account.is_empty() {
        return Err("Er is geen rekening ingegeven.".into());
    }
    for (k, s) in t.splits.iter_mut().enumerate() {
        if s.extra {
            s.amount = amount;
        } else if let Some(v) = e.split_amounts.get(k).and_then(|x| parse_amount_nl(x)) {
            s.amount = round2(v);
        }
    }
    t.splits.retain(|s| !(s.category.is_empty() && s.remarks.is_empty() && (s.extra || s.amount == 0.0)));
    let before = e.index.map(|i| app.admin.transactions[i].splits.clone());
    t.normalize_splits();
    let mut learn_cat: Option<String> = None;
    if before.as_ref() != Some(&t.splits) && !t.splits.is_empty() {
        t.manual = true;
        learn_cat = t.single_category().map(|c| c.to_string());
    }
    if t.splits.is_empty() {
        t.manual = false;
    }
    // categories typed in that do not exist yet are added at the top level
    for s in &t.splits {
        if !s.category.is_empty() && app.admin.cat_index(&s.category).is_none() {
            let _ = app.admin.add_category(None, &s.category);
        }
    }
    let idx = if app.edit.new || app.edit.index.is_none() {
        t.id = app.admin.alloc_id();
        app.admin.transactions.push(t.clone());
        app.admin.transactions.len() - 1
    } else {
        let i = app.edit.index.unwrap();
        app.admin.transactions[i] = t.clone();
        i
    };
    app.admin.ensure_accounts();
    app.edit.active = false;
    app.edit.new = false;
    app.changed();
    app.refresh();
    app.select_only(idx);
    if let Some(cat) = learn_cat {
        let mut d = std::mem::take(&mut app.dlg);
        d.learn.offer(app, &[idx], &cat);
        app.dlg = d;
    }
    Ok(())
}
