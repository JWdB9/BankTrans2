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
        let mut errors = Vec::new();
        for f in std::mem::take(&mut self.deleted) {
            if f.starts_with(&dir) && !self.work.iter().any(|p| p.file.as_ref() == Some(&f)) {
                if let Err(e) = std::fs::remove_file(&f) {
                    if f.exists() {
                        errors.push(format!("{}: {e}", f.display()));
                    }
                }
            }
        }
        let mut used: Vec<PathBuf> = self.work.iter().filter_map(|p| p.file.clone()).collect();
        for p in &mut self.work {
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
            if let Err(e) = profiles::save(&dir, p) {
                errors.push(format!("{}: {e}", p.title()));
            }
        }
        let (ps, errs) = profiles::load_all(&dir, true);
        app.profiles = ps;
        errors.extend(errs);
        if !errors.is_empty() {
            app.info("Importformaten", format!("Niet alles kon worden opgeslagen:\n{}", errors.join("\n")));
        }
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
                        ui.label(RichText::new(format!("Kolommen van {}", self.work[k].title())).strong());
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
                        self.work.push(p);
                        self.sel = Some(self.work.len() - 1);
                        self.sel_col = None;
                        self.changed = true;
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
