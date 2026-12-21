//! Right-click on a transaction, "Splitsen...": divide its amount over 2 to 10 parts, each with its
//! own amount, category and remark. The last part gets what is left, so the parts always add up to
//! the transaction's amount. The parts are stored as the transaction's category splits (as in
//! Details, Categorie(ën)), so every overview counts each part under its own category, while the
//! bank's transaction itself stays one transaction (a later import still recognises it).

use crate::app::App;
use crate::model::*;
use eframe::egui::{self, Color32, Context, RichText};

#[derive(Default, Clone)]
struct Part {
    amount: String,
    category: String,
    remarks: String,
}

#[derive(Default)]
pub struct SplitDlg {
    /// id of the transaction being split
    id: Option<u32>,
    parts: Vec<Part>,
}

/// Amount as typed; a positive number on an expense counts as part of the expense.
fn signed(text: &str, total: f64) -> Option<f64> {
    let v = parse_amount_nl(text.trim())?;
    Some(round2(if total < 0.0 { -v.abs() } else { v }))
}

/// The amounts of all parts: the typed ones, and the rest for the last part.
fn amounts(parts: &[Part], total: f64) -> Vec<Option<f64>> {
    let n = parts.len();
    let mut out: Vec<Option<f64>> = parts.iter().take(n.saturating_sub(1)).map(|p| signed(&p.amount, total)).collect();
    let used: f64 = out.iter().flatten().sum();
    out.push(Some(round2(total - used)));
    out
}

impl SplitDlg {
    pub fn open(&mut self, app: &App, id: u32) {
        let Some(t) = app.admin.transactions.iter().find(|t| t.id == id) else { return };
        let mains: Vec<&Split> = t.main_splits().collect();
        self.parts = if mains.len() >= 2 {
            mains.iter().map(|s| Part { amount: fmt_amount(s.amount.abs()), category: s.category.clone(), remarks: s.remarks.clone() }).collect()
        } else {
            let cat = mains.first().map(|s| s.category.clone()).unwrap_or_default();
            vec![Part { amount: String::new(), category: cat, remarks: String::new() }, Part::default()]
        };
        self.id = Some(id);
    }

    fn set_count(&mut self, n: usize) {
        self.parts.resize(n, Part::default());
    }

    pub fn show(&mut self, app: &mut App, ctx: &Context) {
        let Some(id) = self.id else { return };
        let Some(i) = app.admin.transactions.iter().position(|t| t.id == id) else {
            self.id = None;
            return;
        };
        let t = app.admin.transactions[i].clone();
        let total = t.amount;
        let neg = app.neg();
        let mut open = true;
        let mut done: Option<bool> = None;
        let cats: Vec<(String, usize)> = app.admin.tree_order().into_iter().map(|(c, d)| (app.admin.categories[c].name.clone(), d)).collect();
        crate::app::popup("split_dlg", egui::Window::new("Transactie splitsen").open(&mut open).collapsible(false).resizable(false).min_width(780.0)).show(ctx, |ui| {
            egui::Grid::new("split_head").num_columns(2).spacing([12.0, 3.0]).show(ui, |ui| {
                ui.label("Datum");
                ui.label(fmt_date(t.posted_date));
                ui.end_row();
                ui.label("Omschrijving");
                ui.label(if t.ref_name.is_empty() { t.description.clone() } else { format!("{} - {}", t.ref_name, t.description) });
                ui.end_row();
                ui.label("Bedrag");
                let r = RichText::new(fmt_amount(total)).strong();
                ui.label(if total < 0.0 { r.color(neg) } else { r });
                ui.end_row();
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Splitsen in");
                for n in 2..=5usize {
                    if ui.selectable_label(self.parts.len() == n, format!(" {n} ")).clicked() {
                        self.set_count(n);
                    }
                }
                let mut n = self.parts.len();
                if ui.add(egui::DragValue::new(&mut n).range(2..=10)).on_hover_text("Meer delen (tot 10)").changed() {
                    self.set_count(n);
                }
                ui.label("delen");
            });
            ui.add_space(4.0);
            let am = amounts(&self.parts, total);
            let last = self.parts.len() - 1;
            egui::Grid::new("split_parts").num_columns(4).striped(true).spacing([10.0, 4.0]).show(ui, |ui| {
                for h in ["Deel", "Bedrag", "Categorie", "Opmerking"] {
                    ui.label(RichText::new(h).strong());
                }
                ui.end_row();
                for (k, p) in self.parts.iter_mut().enumerate() {
                    ui.label(format!("{}", k + 1));
                    if k == last {
                        // the rest, so the parts always add up
                        let v = am[k].unwrap_or(0.0);
                        let r = RichText::new(fmt_amount(v));
                        ui.add_sized([110.0, 20.0], egui::Label::new(if v < 0.0 { r.color(neg) } else { r })).on_hover_text("Het laatste deel krijgt wat over is");
                    } else {
                        let bad = !p.amount.trim().is_empty() && am[k].is_none();
                        let mut te = egui::TextEdit::singleline(&mut p.amount).desired_width(110.0).hint_text("0,00").horizontal_align(egui::Align::Max);
                        if bad {
                            te = te.text_color(Color32::RED);
                        }
                        ui.add(te);
                    }
                    let shown = if p.category.is_empty() { "- Geen categorie -".to_string() } else { p.category.clone() };
                    egui::ComboBox::from_id_salt(("split_cat", k)).width(230.0).selected_text(shown).height(420.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut p.category, String::new(), "- Geen categorie -");
                        for (name, depth) in &cats {
                            ui.selectable_value(&mut p.category, name.clone(), format!("{}{}", "    ".repeat(*depth), name));
                        }
                    });
                    ui.add(egui::TextEdit::singleline(&mut p.remarks).desired_width(200.0));
                    ui.end_row();
                }
            });
            let typed_ok = am.iter().all(|a| a.is_some());
            let rest = am.last().copied().flatten().unwrap_or(0.0);
            let wrong_sign = (total < 0.0 && rest > 0.005) || (total > 0.0 && rest < -0.005);
            ui.add_space(4.0);
            let empty = self.parts.iter().take(last).any(|p| p.amount.trim().is_empty());
            if empty {
                ui.weak("Vul het bedrag van elk deel in (zonder minteken); het laatste deel krijgt wat over is.");
            } else if !typed_ok {
                ui.colored_label(Color32::RED, "Een bedrag is niet goed ingevuld.");
            } else if wrong_sign {
                ui.colored_label(Color32::RED, "De delen zijn samen meer dan het bedrag van de transactie.");
            } else {
                ui.weak("Bedragen zonder minteken; het laatste deel krijgt wat over is.");
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(typed_ok && !wrong_sign, egui::Button::new("Splitsen")).clicked() {
                    done = Some(true);
                }
                if ui.button("Annuleren").clicked() {
                    done = Some(false);
                }
            });
        });
        if done == Some(true) {
            let am = amounts(&self.parts, total);
            let tr = &mut app.admin.transactions[i];
            let extras: Vec<Split> = tr.splits.iter().filter(|s| s.extra).cloned().collect();
            tr.splits = self.parts.iter().zip(am).map(|(p, a)| Split { category: p.category.clone(), remarks: p.remarks.trim().to_string(), amount: a.unwrap_or(0.0), extra: false }).collect();
            tr.splits.extend(extras);
            tr.manual = true;
            app.changed();
        }
        if !open || done.is_some() {
            self.id = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rest_goes_to_last_part() {
        let p = |a: &str| Part { amount: a.into(), ..Default::default() };
        let a = amounts(&[p("30,00"), p("20,50"), p("")], -100.0);
        assert_eq!(a, vec![Some(-30.0), Some(-20.5), Some(-49.5)]);
        let a = amounts(&[p("-10"), p("")], -25.0);
        assert_eq!(a, vec![Some(-10.0), Some(-15.0)]);
        let a = amounts(&[p("x"), p("")], 50.0);
        assert_eq!(a[0], None);
    }
}
