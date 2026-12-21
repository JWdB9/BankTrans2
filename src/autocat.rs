//! Bewerken / Categoriseren: criteria per category, test and analysis.

use crate::app::{Act, App};
use crate::matching::{analyse, criteria_match, Analysis};
use crate::model::*;
use eframe::egui::{self, Context, RichText};
use std::collections::HashSet;

const KINDS: [(Analysis, &str); 6] = [
    (Analysis::New, "Krijgt een categorie"),
    (Analysis::Changed, "Krijgt een andere categorie"),
    (Analysis::Same, "Blijft gelijk"),
    (Analysis::Multiple, "Past bij meer dan één categorie"),
    (Analysis::NotFound, "Geen categorie gevonden"),
    (Analysis::Manual, "Handmatig toegekend (blijft staan)"),
];

#[derive(Default)]
pub struct AutocatDlg {
    open: bool,
    sel: Option<usize>,
    analysis: Option<Vec<(Analysis, HashSet<u32>)>>,
    note: String,
}

impl AutocatDlg {
    pub fn open(&mut self, app: &mut App) {
        self.open = true;
        // the category selected in Elementenbeheer, else the first one (in tree order) that has criteria
        let first_with = app.admin.tree_order().into_iter().map(|(c, _)| c).find(|&c| !app.admin.categories[c].criteria.is_empty());
        self.sel = app.cat_selected.or(first_with).or(if app.admin.categories.is_empty() { None } else { Some(0) });
        self.analysis = None;
        self.note.clear();
    }

    pub fn show(&mut self, app: &mut App, ctx: &Context) {
        if !self.open {
            return;
        }
        let mut open = true;
        crate::app::popup(concat!(file!(), line!()), egui::Window::new("Categoriseren").open(&mut open).default_size([880.0, 520.0])).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.checkbox(&mut app.settings.autocat_advanced, "Uitgebreide criteria");
                ui.weak("Een transactie die bij precies één categorie past, krijgt die categorie. Handmatig toegekende categorieën blijven staan.");
            });
            ui.separator();
            let mut line = None;
            let row = ui.horizontal_top(|ui| {
                // category list
                ui.vertical(|ui| {
                    ui.set_width(240.0);
                    egui::ScrollArea::vertical().id_salt("ac_cats").max_height(400.0).show(ui, |ui| {
                        for (c, depth) in app.admin.tree_order() {
                            let cat = &app.admin.categories[c];
                            let text = if cat.criteria.is_empty() { RichText::new(&cat.name) } else { RichText::new(format!("{} ({})", cat.name, cat.criteria.len())).strong() };
                            ui.horizontal(|ui| {
                                ui.add_space(depth as f32 * 14.0);
                                if ui.selectable_label(self.sel == Some(c), text).clicked() {
                                    self.sel = Some(c);
                                }
                            });
                        }
                    });
                });
                line = Some(crate::dialogs::column_gap(ui));
                ui.vertical(|ui| {
                    let Some(c) = self.sel.filter(|&c| c < app.admin.categories.len()) else {
                        ui.weak("Kies een categorie.");
                        return;
                    };
                    ui.label(RichText::new(format!("Criteria voor '{}'", app.admin.categories[c].name)).strong());
                    let adv = app.settings.autocat_advanced;
                    let mut changed = false;
                    let mut action: Option<(usize, u8)> = None;
                    egui::ScrollArea::vertical().id_salt("ac_crit").max_height(300.0).show(ui, |ui| {
                        egui::Grid::new("ac_grid").striped(true).num_columns(if adv { 6 } else { 2 }).show(ui, |ui| {
                            if adv {
                                ui.strong("En/Of");
                                ui.strong("Veld");
                                ui.strong("Voorwaarde");
                            }
                            ui.strong("Zoektekst");
                            if adv {
                                ui.strong("Groep");
                            }
                            ui.label("");
                            ui.end_row();
                            let crit = &mut app.admin.categories[c].criteria;
                            for (k, cr) in crit.iter_mut().enumerate() {
                                if adv {
                                    if k == 0 {
                                        ui.label("");
                                    } else {
                                        egui::ComboBox::from_id_salt(("ac_op", k)).width(50.0).selected_text(if cr.op == Op::En { "En" } else { "Of" }).show_ui(ui, |ui| {
                                            changed |= ui.selectable_value(&mut cr.op, Op::Of, "Of").changed();
                                            changed |= ui.selectable_value(&mut cr.op, Op::En, "En").changed();
                                        });
                                    }
                                    egui::ComboBox::from_id_salt(("ac_field", k)).width(130.0).selected_text(cr.field.label()).show_ui(ui, |ui| {
                                        for f in Field::ALL {
                                            changed |= ui.selectable_value(&mut cr.field, f, f.label()).changed();
                                        }
                                    });
                                    egui::ComboBox::from_id_salt(("ac_cond", k)).width(160.0).selected_text(cr.cond.label()).show_ui(ui, |ui| {
                                        for f in Cond::ALL {
                                            changed |= ui.selectable_value(&mut cr.cond, f, f.label()).changed();
                                        }
                                    });
                                }
                                // wide enough for a full IBAN or a long text; the grid would otherwise shrink it
                                let w = if adv { 240.0 } else { 360.0 };
                                changed |= ui.add(egui::TextEdit::singleline(&mut cr.term).desired_width(w).min_size(egui::vec2(w, 0.0))).changed();
                                if adv {
                                    changed |= ui.add(egui::DragValue::new(&mut cr.group).range(0..=99)).on_hover_text("Regels met hetzelfde groepsnummer (niet 0) worden eerst samen bekeken").changed();
                                }
                                ui.horizontal(|ui| {
                                    if ui.small_button("▲").clicked() {
                                        action = Some((k, 0));
                                    }
                                    if ui.small_button("▼").clicked() {
                                        action = Some((k, 1));
                                    }
                                    if ui.small_button("✕").clicked() {
                                        action = Some((k, 2));
                                    }
                                });
                                ui.end_row();
                            }
                        });
                    });
                    if let Some((k, a)) = action {
                        let crit = &mut app.admin.categories[c].criteria;
                        match a {
                            0 if k > 0 => crit.swap(k, k - 1),
                            1 if k + 1 < crit.len() => crit.swap(k, k + 1),
                            2 => {
                                crit.remove(k);
                            }
                            _ => {}
                        }
                        changed = true;
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Criterium toevoegen").clicked() {
                            app.admin.categories[c].criteria.push(Criterion::default());
                            changed = true;
                        }
                        if ui.button("Test").on_hover_text("Toont de transacties die aan deze criteria voldoen").clicked() {
                            let crit = app.admin.categories[c].criteria.clone();
                            let ids: HashSet<u32> = app.admin.transactions.iter().filter(|t| criteria_match(t, &crit)).map(|t| t.id).collect();
                            self.note = format!("{} transacties voldoen aan de criteria van '{}'.", ids.len(), app.admin.categories[c].name);
                            let mut f = Filter::default();
                            f.only_ids = Some(ids);
                            app.set_filter(f);
                        }
                    });
                    if changed {
                        app.dirty = true;
                        self.analysis = None;
                    }
                });
            });
            crate::dialogs::column_line(ui, line, row.response.rect);
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Analyse").on_hover_text("Laat zien wat automatisch categoriseren zou doen, zonder iets te wijzigen").clicked() {
                    let mut groups: Vec<(Analysis, HashSet<u32>)> = KINDS.iter().map(|(k, _)| (*k, HashSet::new())).collect();
                    for t in &app.admin.transactions {
                        let (a, _) = analyse(&app.admin, t);
                        if let Some(g) = groups.iter_mut().find(|g| g.0 == a) {
                            g.1.insert(t.id);
                        }
                    }
                    self.analysis = Some(groups);
                }
                if ui.button("Leer van eerdere keuzes").on_hover_text("Stelt criteria voor op basis van tegenrekeningen en namen die met de hand steeds dezelfde categorie kregen").clicked() {
                    app.pending.push(Act::LearnHistory);
                }
                if ui.button("Alle transacties categoriseren").clicked() {
                    app.pending.push(Act::CatAll);
                    self.analysis = None;
                }
                if ui.button("Filter wissen").clicked() {
                    app.clear_filter();
                }
            });
            if !self.note.is_empty() {
                ui.label(&self.note);
            }
            if let Some(groups) = &self.analysis {
                egui::Grid::new("ac_an").num_columns(3).show(ui, |ui| {
                    for (k, (_, label)) in KINDS.iter().enumerate() {
                        let ids = &groups[k].1;
                        ui.label(*label);
                        ui.label(ids.len().to_string());
                        if ui.add_enabled(!ids.is_empty(), egui::Button::new("Toon")).clicked() {
                            let mut f = Filter::default();
                            f.only_ids = Some(ids.clone());
                            app.set_filter(f);
                        }
                        ui.end_row();
                    }
                });
            }
        });
        self.open = open;
    }
}
