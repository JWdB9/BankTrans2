//! Learning criteria from categories given by hand.
//!
//! 1. After a category is given by hand (dragging onto a category or the details panel), the
//!    program offers to add a criterion for that category (counter-account, name or description).
//! 2. In Bewerken / Categoriseren, "Leer van eerdere keuzes" looks at all transactions that were
//!    categorised by hand and proposes criteria for counter-accounts and names that always got
//!    the same category.
//!
//! Nothing is added without the user's confirmation.

use crate::app::App;
use crate::matching::criteria_match;
use crate::model::*;
use eframe::egui::{self, Context, RichText};
use std::collections::HashMap;

/// One way to recognise a transaction: a label for the user and the criterion it becomes.
#[derive(Clone)]
pub struct Candidate {
    pub label: &'static str,
    pub crit: Criterion,
}

/// The criterion candidates for one transaction, best first.
pub fn candidates(t: &Transaction) -> Vec<Candidate> {
    let mut v = Vec::new();
    let acc = t.ref_account.trim();
    if !acc.is_empty() {
        v.push(Candidate { label: "Tegenrekening is", crit: Criterion { term: acc.to_string(), op: Op::Of, field: Field::RefAccount, cond: Cond::Equal, group: 0 } });
    }
    let name = t.ref_name.trim();
    if !name.is_empty() {
        v.push(Candidate { label: "Ten name van bevat", crit: Criterion { term: name.to_string(), op: Op::Of, field: Field::RefName, cond: Cond::Contains, group: 0 } });
    }
    let desc = t.description.trim();
    if !desc.is_empty() {
        // the first words are usually the shop or company; dates and card numbers come later
        let short: String = desc.split_whitespace().take(3).collect::<Vec<_>>().join(" ");
        v.push(Candidate { label: "Omschrijving bevat", crit: Criterion { term: short, op: Op::Of, field: Field::Description, cond: Cond::Contains, group: 0 } });
    }
    v
}

/// How a new criterion would work out: (transactions it matches, of which with another category now).
fn effect(admin: &Admin, cat: &str, crit: &Criterion) -> (usize, usize) {
    let one = [crit.clone()];
    let mut n = 0;
    let mut other = 0;
    for t in &admin.transactions {
        if criteria_match(t, &one) {
            n += 1;
            if t.single_category().map(|c| !c.eq_ignore_ascii_case(cat)).unwrap_or(!t.splits.is_empty()) {
                other += 1;
            }
        }
    }
    (n, other)
}

fn add_to_admin(admin: &mut Admin, cat: &str, crit: Criterion) -> bool {
    let Some(c) = admin.cat_index(cat) else { return false };
    let list = &mut admin.categories[c].criteria;
    if list.iter().any(|x| x.field == crit.field && x.cond == crit.cond && x.term.eq_ignore_ascii_case(crit.term.trim())) {
        return false;
    }
    list.push(Criterion { term: crit.term.trim().to_string(), op: Op::Of, ..crit });
    true
}

fn add_criterion(app: &mut App, cat: &str, crit: Criterion) -> bool {
    let added = add_to_admin(&mut app.admin, cat, crit);
    if added {
        app.dirty = true;
    }
    added
}

/// Criteria learned from the categories given by hand: counter-accounts and names that got the
/// same category at least 3 times and at least 95% of the time. Most used first.
pub fn proposals(admin: &Admin) -> Vec<Proposal> {
    // key -> (criterion, counts per category)
    let mut groups: HashMap<String, (Criterion, HashMap<String, usize>)> = HashMap::new();
    for t in &admin.transactions {
        if !t.manual || t.transfer {
            continue;
        }
        let Some(cat) = t.single_category() else { continue };
        if cat.is_empty() {
            continue;
        }
        // a very short name ("ING") would match far too much as "bevat"
        let Some(first) = candidates(t).into_iter().find(|o| o.crit.field == Field::RefAccount || (o.crit.field == Field::RefName && o.crit.term.chars().count() >= 4)) else { continue };
        let key = format!("{:?}|{}", first.crit.field, first.crit.term.to_lowercase());
        let e = groups.entry(key).or_insert_with(|| (first.crit.clone(), HashMap::new()));
        *e.1.entry(cat.to_string()).or_default() += 1;
    }
    let mut out = Vec::new();
    for (_, (crit, cats)) in groups {
        let total: usize = cats.values().sum();
        let Some((cat, &n)) = cats.iter().max_by_key(|(_, n)| **n) else { continue };
        if n < 3 || (n as f64) < total as f64 * 0.95 {
            continue;
        }
        let Some(ci) = admin.cat_index(cat) else { continue };
        let cr = &admin.categories[ci].criteria;
        if cr.iter().any(|x| x.field == crit.field && x.term.eq_ignore_ascii_case(&crit.term)) {
            continue;
        }
        let key = format!("{} {}", if crit.field == Field::RefAccount { "Tegenrekening" } else { "Naam" }, crit.term);
        out.push(Proposal { key, crit, category: admin.categories[ci].name.clone(), count: total, on: true });
    }
    out.sort_by(|a, b| b.count.cmp(&a.count).then(a.key.cmp(&b.key)));
    out
}

/// True when no category has any criterion.
pub fn has_no_criteria(admin: &Admin) -> bool {
    admin.categories.iter().all(|c| c.criteria.is_empty())
}

/// Adds all learned criteria to the administration. Returns how many were added.
pub fn auto_learn(admin: &mut Admin) -> usize {
    let list = proposals(admin);
    list.into_iter().filter(|p| add_to_admin(admin, &p.category, p.crit.clone())).count()
}

/// The question shown after a category was given by hand.
pub struct Offer {
    category: String,
    options: Vec<Candidate>,
    choice: usize,
    term: String,
    dont_ask: bool,
}

/// The "Leer van eerdere keuzes" list.
pub struct Proposal {
    key: String,
    crit: Criterion,
    category: String,
    count: usize,
    on: bool,
}

#[derive(Default)]
pub struct LearnDlg {
    offer: Option<Offer>,
    history: Option<Vec<Proposal>>,
}

impl LearnDlg {
    /// Called after the transactions at `rows` got `cat` by hand. Asks only when the category's
    /// criteria do not already recognise the (first) transaction.
    pub fn offer(&mut self, app: &App, rows: &[usize], cat: &str) {
        if !app.settings.learn_offer || cat.is_empty() {
            return;
        }
        let Some(ci) = app.admin.cat_index(cat) else { return };
        let Some(&i) = rows.first() else { return };
        let Some(t) = app.admin.transactions.get(i) else { return };
        if criteria_match(t, &app.admin.categories[ci].criteria) {
            return;
        }
        let options = candidates(t);
        if options.is_empty() {
            return;
        }
        let term = options[0].crit.term.clone();
        self.offer = Some(Offer { category: app.admin.categories[ci].name.clone(), options, choice: 0, term, dont_ask: false });
    }

    /// Looks at all transactions categorised by hand and proposes criteria.
    pub fn learn_history(&mut self, app: &App) {
        self.history = Some(proposals(&app.admin));
    }

    pub fn show(&mut self, app: &mut App, ctx: &Context) {
        self.offer_window(app, ctx);
        self.history_window(app, ctx);
    }

    fn offer_window(&mut self, app: &mut App, ctx: &Context) {
        let Some(o) = &mut self.offer else { return };
        let mut close = false;
        let mut add = false;
        egui::Window::new("Voortaan automatisch?").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.label(format!("Moeten vergelijkbare transacties voortaan automatisch de categorie '{}' krijgen?", o.category));
            ui.add_space(4.0);
            ui.label("Herken ze aan:");
            for k in 0..o.options.len() {
                let label = format!("{} '{}'", o.options[k].label, o.options[k].crit.term);
                if ui.radio(o.choice == k, label).clicked() {
                    o.choice = k;
                    o.term = o.options[k].crit.term.clone();
                }
            }
            ui.horizontal(|ui| {
                ui.label("Zoektekst:");
                ui.add(egui::TextEdit::singleline(&mut o.term).desired_width(300.0));
            });
            let mut crit = o.options[o.choice].crit.clone();
            crit.term = o.term.trim().to_string();
            if !crit.term.is_empty() {
                let (n, other) = effect(&app.admin, &o.category, &crit);
                let text = if other > 0 {
                    format!("Past nu op {n} transacties; {other} daarvan hebben een andere categorie (handmatig toegekende blijven staan).")
                } else {
                    format!("Past nu op {n} transacties.")
                };
                ui.weak(text);
            }
            ui.add_space(4.0);
            ui.checkbox(&mut o.dont_ask, "Dit niet meer vragen (weer aan te zetten bij Instellingen)");
            ui.horizontal(|ui| {
                if ui.add_enabled(!crit.term.is_empty(), egui::Button::new("Criterium toevoegen")).clicked() {
                    add = true;
                    close = true;
                }
                if ui.button("Nee").clicked() {
                    close = true;
                }
            });
        });
        if close {
            let o = self.offer.take().unwrap();
            if add {
                let mut crit = o.options[o.choice].crit.clone();
                crit.term = o.term.trim().to_string();
                if add_criterion(app, &o.category, crit) {
                    app.status = format!("Criterium toegevoegd aan '{}'.", o.category);
                }
            }
            if o.dont_ask {
                app.settings.learn_offer = false;
                crate::settings::save(&app.settings);
            }
        }
    }

    fn history_window(&mut self, app: &mut App, ctx: &Context) {
        let Some(list) = &mut self.history else { return };
        let mut open = true;
        let mut apply = false;
        crate::app::popup(concat!(file!(), line!()), egui::Window::new("Leer van eerdere keuzes").open(&mut open).default_size([640.0, 460.0])).show(ctx, |ui| {
            if list.is_empty() {
                ui.label("Er zijn geen nieuwe criteria gevonden. Een voorstel komt pas als een tegenrekening of naam minstens 3 keer met de hand dezelfde categorie kreeg.");
                return;
            }
            ui.label(format!(
                "{} voorstellen: tegenrekeningen en namen die met de hand (bijna) altijd dezelfde categorie kregen. Vink uit wat u niet wilt.",
                list.len()
            ));
            ui.horizontal(|ui| {
                if ui.small_button("Alles aan").clicked() {
                    list.iter_mut().for_each(|p| p.on = true);
                }
                if ui.small_button("Alles uit").clicked() {
                    list.iter_mut().for_each(|p| p.on = false);
                }
            });
            egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                egui::Grid::new("learn_grid").striped(true).num_columns(4).show(ui, |ui| {
                    ui.strong("");
                    ui.strong("Herkend aan");
                    ui.strong("Categorie");
                    ui.strong("Aantal");
                    ui.end_row();
                    for p in list.iter_mut() {
                        ui.checkbox(&mut p.on, "");
                        ui.label(&p.key);
                        ui.label(&p.category);
                        ui.label(p.count.to_string());
                        ui.end_row();
                    }
                });
            });
            ui.separator();
            let n = list.iter().filter(|p| p.on).count();
            if ui.add_enabled(n > 0, egui::Button::new(RichText::new(format!("{n} criteria toevoegen")).strong())).clicked() {
                apply = true;
            }
            ui.weak("Daarna kunt u met Analyse bekijken wat automatisch categoriseren zou doen.");
        });
        if apply {
            let list = self.history.take().unwrap();
            let mut added = 0;
            for p in list.into_iter().filter(|p| p.on) {
                if add_criterion(app, &p.category, p.crit) {
                    added += 1;
                }
            }
            app.info("Leer van eerdere keuzes", format!("Er zijn {added} criteria toegevoegd."));
        } else if !open {
            self.history = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tx(id: u32, acc: &str, name: &str, cat: &str, manual: bool) -> Transaction {
        let mut t = Transaction { id, ref_account: acc.into(), ref_name: name.into(), amount: -10.0, manual, ..Default::default() };
        t.set_category(cat);
        t
    }

    #[test]
    fn learns_consistent_accounts_only() {
        let mut a = Admin::default();
        for n in ["Eten", "Huur", "Auto"] {
            a.categories.push(Category { name: n.into(), parent: None, criteria: Vec::new() });
        }
        let mut id = 0;
        let mut push = |a: &mut Admin, acc: &str, name: &str, cat: &str, manual: bool| {
            id += 1;
            a.transactions.push(tx(id, acc, name, cat, manual));
        };
        for _ in 0..4 {
            push(&mut a, "NL01BANK0000000001", "Jumbo", "Eten", true);
        }
        for _ in 0..3 {
            push(&mut a, "", "Woonstichting Thuis", "Huur", true);
        }
        // mixed categories: not learned
        push(&mut a, "NL02BANK0000000002", "Garage", "Auto", true);
        push(&mut a, "NL02BANK0000000002", "Garage", "Eten", true);
        push(&mut a, "NL02BANK0000000002", "Garage", "Auto", true);
        // not given by hand: not counted
        for _ in 0..5 {
            push(&mut a, "NL03BANK0000000003", "Shell", "Auto", false);
        }
        assert!(has_no_criteria(&a));
        assert_eq!(auto_learn(&mut a), 2);
        let eten = &a.categories[a.cat_index("Eten").unwrap()].criteria;
        assert_eq!(eten.len(), 1);
        assert_eq!(eten[0].field, Field::RefAccount);
        assert_eq!(eten[0].cond, Cond::Equal);
        let huur = &a.categories[a.cat_index("Huur").unwrap()].criteria;
        assert_eq!(huur[0].field, Field::RefName);
        assert!(a.categories[a.cat_index("Auto").unwrap()].criteria.is_empty());
        // a second run adds nothing
        assert_eq!(auto_learn(&mut a), 0);
    }

    /// Learns from a real old BankTrans file given in BT_BAV and prints only counts (run with --ignored).
    #[test]
    #[ignore]
    fn real_file() {
        let Ok(p) = std::env::var("BT_BAV") else { return };
        let mut l = crate::bav::load(&std::fs::read(p).unwrap()).unwrap();
        let n = auto_learn(&mut l.admin);
        let recognised = l.admin.transactions.iter().filter(|t| !crate::matching::find_categories(&l.admin, t).is_empty()).count();
        let multiple = l.admin.transactions.iter().filter(|t| crate::matching::find_categories(&l.admin, t).len() > 1).count();
        println!("learned {n} criteria; transactions recognised {recognised} of {}, more than one category {multiple}", l.admin.transactions.len());
    }
}
