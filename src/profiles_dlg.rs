//! Bewerken / Importformaten: all formats in one table (as in the original), the columns of the chosen
//! format below it, add / delete, reset to the shipped originals, and backup / restore of all formats.
//! Changes are made on a copy; OK writes them to the Profiles folder, Annuleren throws them away.

use crate::app::{open_with_system, App};
use crate::profiles::{self, Column, Kind, Profile, Target};
use chrono::Local;
use eframe::egui::{self, Context, RichText};
use std::path::PathBuf;

#[derive(Default)]
pub struct ProfilesDlg {
    pub is_open: bool,
    work: Vec<Profile>,
    deleted: Vec<PathBuf>,
    sel: Option<usize>,
    sel_col: Option<usize>,
    note: String,
    changed: bool,
    /// a format made from a sample file, waiting for its name; true = the box was just opened
    naming: Option<(Profile, bool)>,
}

fn delim_name(c: char) -> String {
    match c {
        '\t' => "Tab".into(),
        c => c.to_string(),
    }
}

fn same(a: &Profile, b: &Profile) -> bool {
    a.name.eq_ignore_ascii_case(&b.name) && a.version == b.version
}

/// The format is the only one in its file (an own file can hold several).
fn self_only(all: &[Profile], p: &Profile) -> bool {
    all.iter().filter(|o| o.file == p.file).count() == 1
}

/// Put the content of `src` into `dst`, keeping the file it is stored in.
fn replace_content(dst: &mut Profile, src: &Profile, builtin: bool) {
    let file = dst.file.clone();
    *dst = src.clone();
    dst.file = file;
    dst.builtin = builtin;
}

impl ProfilesDlg {
    pub fn open(&mut self, app: &App) {
        self.is_open = true;
        self.work = app.profiles.clone();
        self.work.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.version.cmp(&b.version)));
        self.deleted.clear();
        self.sel = if self.work.is_empty() { None } else { Some(0) };
        self.sel_col = None;
        self.note.clear();
        self.changed = false;
        self.naming = None;
    }

    /// The box that asks the name of a format made from a sample file.
    fn name_box(&mut self, ctx: &Context) {
        let Some((p, fresh)) = &mut self.naming else { return };
        let mut done = None;
        egui::Modal::new(egui::Id::new("pf_name")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.heading("Naam van het importformaat");
            ui.add_space(4.0);
            let r = ui.add(egui::TextEdit::singleline(&mut p.name).desired_width(f32::INFINITY));
            if *fresh {
                r.request_focus();
                *fresh = false;
            }
            let name = p.name.trim();
            let taken = self.work.iter().any(|w| w.name.trim().eq_ignore_ascii_case(name) && w.version == p.version);
            if taken {
                ui.colored_label(egui::Color32::from_rgb(180, 0, 0), format!("Er is al een formaat '{name}' met versie {}.", p.version));
            } else {
                ui.weak("Bijvoorbeeld de naam van de bank.");
            }
            ui.add_space(6.0);
            let ok = !name.is_empty() && !taken;
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                if ui.add_enabled(ok, egui::Button::new("  OK  ")).clicked() || (enter && ok) {
                    done = Some(true);
                }
                if ui.button("Annuleren").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    done = Some(false);
                }
            });
            if enter && !ok {
                r.request_focus();
            }
        });
        if let Some(ok) = done {
            let (mut p, _) = self.naming.take().unwrap();
            if ok {
                p.name = p.name.trim().to_string();
                self.work.push(p);
                self.sel = Some(self.work.len() - 1);
                self.sel_col = None;
                self.changed = true;
            }
        }
    }

    /// Opens the name box with a made-up format (screenshots).
    pub fn demo_name(&mut self, app: &App) {
        self.open(app);
        self.naming = Some((Profile { name: "Knab Transactieoverzicht".into(), version: "2026-12".into(), ..Default::default() }, true));
    }

    fn add_new(&mut self) {
        let mut p = Profile { name: "Nieuw formaat".into(), version: Local::now().format("%Y-%m").to_string(), ..Default::default() };
        p.columns.push(Column { name: "Datum".into(), target: Target::PostedDate, prefix: String::new() });
        p.columns.push(Column { name: "Omschrijving".into(), target: Target::Description, prefix: String::new() });
        p.columns.push(Column { name: "Bedrag".into(), target: Target::Amount, prefix: String::new() });
        let at = self.sel.map(|k| k + 1).unwrap_or(self.work.len()).min(self.work.len());
        self.work.insert(at, p);
        self.sel = Some(at);
        self.sel_col = None;
        self.changed = true;
    }

    fn delete_selected(&mut self) {
        if let Some(k) = self.sel.filter(|k| *k < self.work.len()) {
            let p = self.work.remove(k);
            if let Some(f) = p.file {
                self.deleted.push(f);
            }
            self.sel = if self.work.is_empty() { None } else { Some(k.min(self.work.len() - 1)) };
            self.sel_col = None;
            self.changed = true;
            self.note = format!("'{}' wordt verwijderd bij OK.", p.name);
        }
    }

    /// 0 = the selected format, 1 = all shipped formats (own formats stay), 2 = only the shipped formats.
    fn reset(&mut self, how: u8) {
        let shipped = profiles::shipped();
        match how {
            0 => {
                let Some(k) = self.sel else { return };
                let cur = self.work[k].clone();
                match shipped.iter().find(|s| same(s, &cur) || cur.file.as_ref().is_some_and(|f| f.file_name().is_some_and(|n| n.to_string_lossy() == s.file_name()))) {
                    Some(s) => {
                        replace_content(&mut self.work[k], s, true);
                        self.note = format!("'{}' is teruggezet naar het origineel.", s.title());
                    }
                    None => self.note = "Dit is een eigen formaat; daar is geen origineel van.".into(),
                }
            }
            _ => {
                if how == 2 {
                    let own: Vec<Profile> = self.work.iter().filter(|p| !shipped.iter().any(|s| same(s, p))).cloned().collect();
                    for p in own {
                        if let Some(f) = p.file {
                            self.deleted.push(f);
                        }
                    }
                    self.work.retain(|p| shipped.iter().any(|s| same(s, p)));
                }
                for s in &shipped {
                    match self.work.iter_mut().find(|p| same(p, s)) {
                        Some(p) => replace_content(p, s, true),
                        None => {
                            let mut n = s.clone();
                            n.file = None;
                            n.builtin = true;
                            self.work.push(n);
                        }
                    }
                }
                self.work.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.version.cmp(&b.version)));
                self.sel = if self.work.is_empty() { None } else { Some(0) };
                self.note = if how == 2 { "Alleen de originele formaten blijven over (na OK).".into() } else { "Alle originele formaten zijn teruggezet; eigen formaten blijven bestaan.".into() };
            }
        }
        self.sel_col = None;
        self.changed = true;
    }

    fn backup(&mut self, app: &App) {
        let name = format!("Importformaten_backup_{}.xml", Local::now().format("%Y%m%d"));
        let dir = app.profile_dir.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| app.profile_dir.clone());
        let Some(mut path) = rfd::FileDialog::new().add_filter("Importformaten", &["xml"]).set_directory(dir).set_file_name(name).save_file() else { return };
        if path.extension().is_none() {
            path.set_extension("xml");
        }
        self.note = match std::fs::write(&path, profiles::to_xml_all(&self.work)) {
            Ok(()) => format!("Backup van {} formaten gemaakt: {}", self.work.len(), path.display()),
            Err(e) => format!("Backup mislukt: {e}"),
        };
    }

    fn restore(&mut self, app: &App) {
        let dir = app.profile_dir.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| app.profile_dir.clone());
        let Some(path) = rfd::FileDialog::new().add_filter("Importformaten", &["xml"]).set_directory(dir).pick_file() else { return };
        let text = match std::fs::read(&path) {
            Ok(b) => crate::import::decode(&b),
            Err(e) => {
                self.note = format!("Het bestand kan niet gelezen worden: {e}");
                return;
            }
        };
        match profiles::parse_xml(&text, None, false) {
            Ok(list) if !list.is_empty() => {
                let shipped = profiles::shipped();
                let (mut replaced, mut added) = (0, 0);
                for p in list {
                    let builtin = shipped.iter().any(|s| same(s, &p));
                    match self.work.iter_mut().find(|w| same(w, &p)) {
                        Some(w) => {
                            replace_content(w, &p, builtin);
                            replaced += 1;
                        }
                        None => {
                            let mut n = p;
                            n.file = None;
                            n.builtin = builtin;
                            self.work.push(n);
                            added += 1;
                        }
                    }
                }
                self.work.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.version.cmp(&b.version)));
                self.changed = true;
                self.note = format!("Teruggezet: {replaced} formaten vervangen en {added} toegevoegd. Klik OK om ze te bewaren.");
            }
            Ok(_) => self.note = "Er staan geen importformaten in dit bestand.".into(),
            Err(e) => self.note = format!("Dit is geen bestand met importformaten: {e}"),
        }
    }

    /// Write everything to the Profiles folder and reload.
    fn commit(&mut self, app: &mut App) {
        let dir = app.profile_dir.clone();
        let mut errors = self.write_all(&app.profiles, &dir);
        let (ps, errs) = profiles::load_all(&dir, true);
        app.profiles = ps;
        errors.extend(errs);
        if !errors.is_empty() {
            app.info("Importformaten", format!("Niet alles kon worden opgeslagen:\n{}", errors.join("\n")));
        }
    }

    /// `before`: the formats as they were read from the folder. Returns what went wrong.
    fn write_all(&mut self, before: &[Profile], dir: &std::path::Path) -> Vec<String> {
        let mut errors = Vec::new();
        for f in std::mem::take(&mut self.deleted) {
            if f.starts_with(dir) && !self.work.iter().any(|p| p.file.as_ref() == Some(&f)) {
                if let Err(e) = std::fs::remove_file(&f) {
                    if f.exists() {
                        errors.push(format!("{}: {e}", f.display()));
                    }
                }
            }
        }
        // an own format with a new name also gets a new file; the old one goes after the new one is written
        let mut renamed: Vec<(usize, PathBuf)> = Vec::new();
        for (k, p) in self.work.iter_mut().enumerate() {
            let old = before.iter().find(|o| o.file.is_some() && o.file == p.file);
            if !p.builtin && old.is_some_and(|o| o.file_name() != p.file_name()) && self_only(before, p) {
                renamed.extend(p.file.take().filter(|f| f.starts_with(dir)).map(|f| (k, f)));
            }
        }
        let mut used: Vec<PathBuf> = self.work.iter().filter_map(|p| p.file.clone()).collect();
        for (k, p) in self.work.iter_mut().enumerate() {
            if p.file.is_none() {
                let base = p.file_name();
                let mut path = dir.join(&base);
                let mut n = 2;
                while used.contains(&path) || (path.exists() && !self.deleted.contains(&path)) {
                    path = dir.join(base.replace(".xml", &format!("_{n}.xml")));
                    n += 1;
                }
                used.push(path.clone());
                p.file = Some(path);
            }
            if let Err(e) = profiles::save(dir, p) {
                errors.push(format!("{}: {e}", p.title()));
            } else if let Some((_, old)) = renamed.iter().find(|(i, f)| *i == k && p.file.as_ref() != Some(f)) {
                let _ = std::fs::remove_file(old);
            }
        }
        errors
    }

    pub fn show(&mut self, app: &mut App, ctx: &Context) {
        if !self.is_open {
            return;
        }
        let mut open = true;
        let mut result: Option<bool> = None;
        let screen = ctx.content_rect();
        let win_w = (screen.width() - 30.0).clamp(600.0, 1250.0);
        let win_h = (screen.height() - 60.0).clamp(400.0, 820.0);
        let top_h = (win_h * 0.42).max(150.0);
        let cols_h = (win_h * 0.30).max(110.0);
        egui::Window::new("Importformaten").open(&mut open).default_size([win_w, win_h]).max_height(win_h + 40.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).resizable(true).show(ctx, |ui| {
            // ---------------- formats table
            ui.horizontal_top(|ui| {
                let w = ui.available_width() - 34.0;
                ui.vertical(|ui| {
                    ui.set_width(w);
                    egui::ScrollArea::both().id_salt("pf_table").max_height(top_h).auto_shrink([false, true]).show(ui, |ui| self.formats_grid(ui));
                });
                ui.vertical(|ui| {
                    if ui.button("+").on_hover_text("Nieuw importformaat").clicked() {
                        self.add_new();
                    }
                    if ui.add_enabled(self.sel.is_some(), egui::Button::new("−")).on_hover_text("Geselecteerd importformaat verwijderen").clicked() {
                        self.delete_selected();
                    }
                });
            });
            ui.separator();
            // ---------------- columns of the chosen format
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(560.0);
                    if let Some(k) = self.sel.filter(|k| *k < self.work.len()) {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Naam:").strong());
                            if ui.add(egui::TextEdit::singleline(&mut self.work[k].name).desired_width(400.0)).on_hover_text("Naam van het gekozen importformaat").changed() {
                                self.changed = true;
                            }
                        });
                        egui::ScrollArea::vertical().id_salt("pf_cols").max_height(cols_h).show(ui, |ui| self.columns_grid(ui, k));
                    } else {
                        ui.weak("Kies een importformaat in de lijst.");
                    }
                });
                ui.vertical(|ui| {
                    let has = self.sel.is_some();
                    if ui.add_enabled(has, egui::Button::new("+")).on_hover_text("Kolom toevoegen").clicked() {
                        if let Some(k) = self.sel {
                            let at = self.sel_col.map(|c| c + 1).unwrap_or(self.work[k].columns.len()).min(self.work[k].columns.len());
                            self.work[k].columns.insert(at, Column { name: String::new(), target: Target::None, prefix: String::new() });
                            self.sel_col = Some(at);
                            self.changed = true;
                        }
                    }
                    if ui.add_enabled(has && self.sel_col.is_some(), egui::Button::new("−")).on_hover_text("Kolom verwijderen").clicked() {
                        if let (Some(k), Some(c)) = (self.sel, self.sel_col) {
                            if c < self.work[k].columns.len() {
                                self.work[k].columns.remove(c);
                                self.sel_col = None;
                                self.changed = true;
                            }
                        }
                    }
                    if ui.add_enabled(has && self.sel_col.is_some_and(|c| c > 0), egui::Button::new("▲")).on_hover_text("Kolom omhoog").clicked() {
                        if let (Some(k), Some(c)) = (self.sel, self.sel_col) {
                            self.work[k].columns.swap(c, c - 1);
                            self.sel_col = Some(c - 1);
                            self.changed = true;
                        }
                    }
                    let n = self.sel.map(|k| self.work[k].columns.len()).unwrap_or(0);
                    if ui.add_enabled(has && self.sel_col.is_some_and(|c| c + 1 < n), egui::Button::new("▼")).on_hover_text("Kolom omlaag").clicked() {
                        if let (Some(k), Some(c)) = (self.sel, self.sel_col) {
                            self.work[k].columns.swap(c, c + 1);
                            self.sel_col = Some(c + 1);
                            self.changed = true;
                        }
                    }
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.label(RichText::new("Map met importformaten").strong());
                    ui.monospace(app.profile_dir.display().to_string());
                    ui.weak("Elk formaat is een eigen XML-bestand in deze map. Een backup bevat alle formaten in één bestand; ook het ImportFormatDef.xml van de oude BankTrans kan worden teruggezet.");
                    if !self.note.is_empty() {
                        ui.add_space(6.0);
                        egui::ScrollArea::vertical().id_salt("pf_note").max_height(160.0).show(ui, |ui| ui.monospace(&self.note));
                    }
                });
            });
            ui.separator();
            // ---------------- buttons
            ui.horizontal(|ui| {
                if ui.button("Nieuw").clicked() {
                    self.add_new();
                }
                if ui.add_enabled(self.sel.is_some(), egui::Button::new("Verwijderen")).clicked() {
                    self.delete_selected();
                }
                if ui.button("Maak van voorbeeldbestand...").clicked() {
                    if let Some(p) = crate::dialogs::profile_from_sample() {
                        self.naming = Some((p, true));
                    }
                }
                if ui.add_enabled(self.sel.is_some(), egui::Button::new("Test met bestand...")).clicked() {
                    if let (Some(k), Some(f)) = (self.sel, rfd::FileDialog::new().pick_file()) {
                        self.note = crate::dialogs::test_profile(&self.work[k], &f);
                    }
                }
                ui.separator();
                ui.menu_button("Herstel origineel", |ui| {
                    if ui.add_enabled(self.sel.is_some(), egui::Button::new("Geselecteerd formaat")).clicked() {
                        self.reset(0);
                        ui.close();
                    }
                    if ui.button("Alle originele formaten (eigen formaten blijven)").clicked() {
                        self.reset(1);
                        ui.close();
                    }
                    if ui.button("Alleen de originele formaten (eigen formaten verwijderen)").clicked() {
                        self.reset(2);
                        ui.close();
                    }
                });
                if ui.button("Backup...").on_hover_text("Alle formaten in één bestand bewaren").clicked() {
                    self.backup(app);
                }
                if ui.button("Terugzetten...").on_hover_text("Formaten uit een backup (of een oud ImportFormatDef.xml) terugzetten").clicked() {
                    self.restore(app);
                }
                if ui.button("Open map").clicked() {
                    let _ = std::fs::create_dir_all(&app.profile_dir);
                    open_with_system(&app.profile_dir);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Annuleren").clicked() {
                        result = Some(false);
                    }
                    if ui.button("  OK  ").clicked() {
                        result = Some(true);
                    }
                });
            });
        });
        self.name_box(ctx);
        if !open {
            result = Some(false);
        }
        match result {
            Some(true) => {
                self.commit(app);
                self.is_open = false;
            }
            Some(false) => self.is_open = false,
            None => {}
        }
    }

    fn formats_grid(&mut self, ui: &mut egui::Ui) {
        let mut pick: Option<usize> = None;
        let sel = self.sel;
        let mut changed = false;
        egui::Grid::new("pf_grid").striped(true).num_columns(12).spacing([4.0, 3.0]).show(ui, |ui| {
            for h in ["", "Naam", "Versie", "Type", "Datum formaat", "Scheidingsteken", "Decimaalteken", "Aanhalingsteken", "Standaard", "Kopregels", "Debit teken", "Rekening vragen"] {
                ui.strong(h);
            }
            ui.end_row();
            for (k, p) in self.work.iter_mut().enumerate() {
                let on = sel == Some(k);
                if ui.selectable_label(on, format!("{:>2}", k + 1)).clicked() {
                    pick = Some(k);
                }
                let mut rs = Vec::new();
                rs.push(ui.add_sized([150.0, 20.0], egui::TextEdit::singleline(&mut p.name)));
                rs.push(ui.add_sized([70.0, 20.0], egui::TextEdit::singleline(&mut p.version)));
                let r = egui::ComboBox::from_id_salt(("pf_kind", k)).width(95.0).selected_text(if p.kind == Kind::Xlsx { "Excel" } else { "Afgebakend" }).show_ui(ui, |ui| {
                    changed |= ui.selectable_value(&mut p.kind, Kind::Delimited, "Afgebakend").changed();
                    changed |= ui.selectable_value(&mut p.kind, Kind::Xlsx, "Excel").changed();
                });
                rs.push(r.response);
                rs.push(ui.add_sized([95.0, 20.0], egui::TextEdit::singleline(&mut p.date_format)));
                let delim = p.kind == Kind::Delimited;
                let r = ui.add_enabled_ui(delim, |ui| {
                    egui::ComboBox::from_id_salt(("pf_delim", k)).width(60.0).selected_text(if delim { delim_name(p.delimiter) } else { String::new() }).show_ui(ui, |ui| {
                        for c in [';', ',', '\t', '|'] {
                            changed |= ui.selectable_value(&mut p.delimiter, c, delim_name(c)).changed();
                        }
                    })
                });
                rs.push(r.response);
                let r = ui.add_enabled_ui(delim, |ui| {
                    egui::ComboBox::from_id_salt(("pf_dec", k)).width(50.0).selected_text(if delim { p.decimal.to_string() } else { String::new() }).show_ui(ui, |ui| {
                        changed |= ui.selectable_value(&mut p.decimal, ',', ",").changed();
                        changed |= ui.selectable_value(&mut p.decimal, '.', ".").changed();
                    })
                });
                rs.push(r.response);
                let mut q = p.quote.to_string();
                let r = ui.add_enabled_ui(delim, |ui| ui.add_sized([40.0, 20.0], egui::TextEdit::singleline(&mut q).char_limit(1))).inner;
                if r.changed() {
                    p.quote = q.chars().next().unwrap_or('"');
                }
                rs.push(r);
                let mut b = p.builtin;
                ui.add_enabled(false, egui::Checkbox::without_text(&mut b)).on_disabled_hover_text("Meegeleverd formaat (met 'Herstel origineel' terug te zetten)");
                rs.push(ui.add(egui::DragValue::new(&mut p.skip_lines).range(0..=50)));
                rs.push(ui.add_sized([60.0, 20.0], egui::TextEdit::singleline(&mut p.debit)).on_hover_text("Tekst in de Af/Bij-kolom bij een afschrijving, bijvoorbeeld 'Af' of 'D'"));
                rs.push(ui.checkbox(&mut p.select_account, ""));
                ui.end_row();
                for r in &rs {
                    if r.changed() {
                        changed = true;
                    }
                    if r.gained_focus() || r.clicked() {
                        pick = Some(k);
                    }
                }
            }
        });
        if changed {
            self.changed = true;
        }
        if let Some(k) = pick {
            if self.sel != Some(k) {
                self.sel_col = None;
            }
            self.sel = Some(k);
        }
    }

    fn columns_grid(&mut self, ui: &mut egui::Ui, k: usize) {
        let mut pick: Option<usize> = None;
        let sel_col = self.sel_col;
        let mut changed = false;
        egui::Grid::new(("pf_cols_grid", k)).striped(true).num_columns(4).spacing([4.0, 3.0]).show(ui, |ui| {
            ui.strong("");
            ui.strong("Naam");
            ui.strong("Veld");
            ui.strong("Prefix");
            ui.end_row();
            for (c, col) in self.work[k].columns.iter_mut().enumerate() {
                if ui.selectable_label(sel_col == Some(c), format!("{:>2}", c + 1)).clicked() {
                    pick = Some(c);
                }
                let r1 = ui.add_sized([200.0, 20.0], egui::TextEdit::singleline(&mut col.name));
                let r2 = egui::ComboBox::from_id_salt(("pf_map", k, c)).width(160.0).selected_text(col.target.label()).show_ui(ui, |ui| {
                    for t in Target::ALL {
                        changed |= ui.selectable_value(&mut col.target, t, t.label()).changed();
                    }
                });
                let r3 = ui.add_sized([110.0, 20.0], egui::TextEdit::singleline(&mut col.prefix));
                ui.end_row();
                changed |= r1.changed() || r3.changed();
                if r1.gained_focus() || r3.gained_focus() || r2.response.clicked() {
                    pick = Some(c);
                }
            }
        });
        if changed {
            self.changed = true;
        }
        if let Some(c) = pick {
            self.sel_col = Some(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_name_gives_a_new_file() {
        let dir = std::env::temp_dir().join(format!("bt2-formats-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let make = |name: &str| {
            let mut p = Profile { name: name.into(), version: "2026-12".into(), ..Default::default() };
            p.columns.push(Column { name: "Bedrag".into(), target: Target::Amount, prefix: String::new() });
            profiles::save(&dir, &mut p).unwrap();
            p
        };
        let mut shipped = make("Bank");
        shipped.builtin = true;
        let before = vec![shipped, make("Lange naam"), make("Blijft")];
        let mut d = ProfilesDlg { work: before.clone(), ..Default::default() };
        d.work[1].name = "Kort".into();
        assert!(d.write_all(&before, &dir).is_empty());
        let mut files: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        files.sort();
        assert_eq!(files, ["Bank_2026-12.xml", "Blijft_2026-12.xml", "Kort_2026-12.xml"]);
        assert!(std::fs::read_to_string(dir.join("Kort_2026-12.xml")).unwrap().contains("<name>Kort</name>"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
