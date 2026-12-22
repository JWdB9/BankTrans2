//! The windows opened from the menus: import, import formats, accounts, transaction types, password,
//! settings, export, column tools, attachments, transfer, help. Reports, budget and autocat have their own files.

use crate::app::{open_with_system, Act, App};
use crate::import;
use crate::model::*;
use crate::profiles::{self, Column, Kind, Profile, Target};
use crate::settings::{self, Settings};
use chrono::Local;
use eframe::egui::{self, Context, RichText, Ui};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub use crate::autocat::AutocatDlg;
pub use crate::reports::{BudgetDlg, ReportDlg};

// ------------------------------------------------------------------ import

struct QueueItem {
    path: PathBuf,
    profile: Profile,
    rows: Vec<Vec<String>>,
    start: usize,
}

pub struct ImportResult {
    file: String,
    profile: String,
    read: usize,
    added: usize,
    doubles: usize,
    errors: Vec<String>,
    /// what happened with the copy for the import folder
    note: String,
}

#[derive(Default)]
pub struct ImportJob {
    queue: Vec<QueueItem>,
    asking: Option<QueueItem>,
    account_input: String,
    parsed: Vec<(PathBuf, import::Parsed)>,
    results: Vec<ImportResult>,
    failed: Vec<String>,
    show_results: bool,
    /// the administration, filter and "changed" mark from before the import, for Annuleren
    before: Option<(Admin, Filter, bool)>,
    /// imported files, to copy and archive after OK; with the account they belong to
    files: Vec<(PathBuf, Option<Account>)>,
}

impl ImportJob {
    /// The result is shown and OK or Annuleren is not chosen yet.
    pub fn waiting(&self) -> bool {
        self.show_results
    }

    /// Made-up result, for the screenshot.
    pub fn demo() -> ImportJob {
        ImportJob {
            results: vec![ImportResult { file: "voorbeeld.csv".into(), profile: "Knab (2026-12)".into(), read: 12, added: 12, doubles: 0, errors: vec![SIGN_WARNING.into()], note: String::new() }],
            show_results: true,
            before: Some((Admin::default(), Filter::default(), false)),
            ..Default::default()
        }
    }
}

const SIGN_WARNING: &str = "let op: het bestand heeft een kolom Af/Bij, maar dit importformaat gebruikt die niet. Alle bedragen zijn als inkomsten gelezen. Kies Annuleren en stel in Bewerken, Importformaten bij die kolom Af/Bij en het 'Debit teken' in.";

// ------------------------------------------------------------------ profiles editor

pub use crate::profiles_dlg::ProfilesDlg;

// ------------------------------------------------------------------ small dialogs

#[derive(Default)]
pub struct AccountsDlg {
    pub open: bool,
    sel: usize,
    current_text: String,
    start_text: String,
    rename: String,
    /// Jaarsaldi: the typed official balance per year
    year_texts: std::collections::HashMap<i32, String>,
}

#[derive(Default)]
pub struct TypesDlg {
    pub open: bool,
    sel: usize,
    codes: String,
}

#[derive(Default)]
pub struct PasswordDlg {
    old: String,
    new1: String,
    new2: String,
}

pub struct ColumnTool {
    merge: bool,
    a: usize,
    b: usize,
    sep: String,
    clear_source: bool,
}

#[derive(Default)]
pub struct TransferDlg {
    from: String,
    to: String,
    date: String,
    amount: String,
    description: String,
}

pub struct SettingsDlg {
    s: Settings,
    import_dir: String,
    backup_dir: String,
    attachment_dir: String,
    join: bool,
    tab: u8,
}

#[derive(Default)]
pub struct Dialogs {
    pub import: ImportJob,
    pub profiles: ProfilesDlg,
    pub accounts: AccountsDlg,
    pub types: TypesDlg,
    pub password: Option<PasswordDlg>,
    pub settings: Option<SettingsDlg>,
    pub columns: Option<ColumnTool>,
    pub transfer: Option<TransferDlg>,
    pub autocat: AutocatDlg,
    pub learn: crate::learn::LearnDlg,
    pub migrate: crate::migrate::MigrateDlg,
    pub shortcut: crate::shortcut::ShortcutDlg,
    pub report: ReportDlg,
    pub budget: BudgetDlg,
    pub split: crate::split_dlg::SplitDlg,
    pub company: crate::company::CompanyDlg,
    pub help: bool,
    pub about: bool,
}

/// Text columns the column tools can work on.
const TEXT_FIELDS: [&str; 6] = ["Omschrijving", "Tegenrekening", "Ten name van", "Opmerkingen", "Banktype", "Bankcode"];

fn text_field(t: &mut Transaction, k: usize) -> &mut String {
    match k {
        0 => &mut t.description,
        1 => &mut t.ref_account,
        2 => &mut t.ref_name,
        3 => &mut t.remarks,
        4 => &mut t.bank_type,
        _ => &mut t.bank_code,
    }
}

/// A folder setting: a text field (empty = the default folder, shown greyed), a "..." button to
/// choose a folder, and an "x" button to go back to the default.
fn folder_row(ui: &mut Ui, label: &str, value: &mut String, default: &std::path::Path) {
    ui.horizontal(|ui| {
        ui.label(label);
        let hint = default.to_string_lossy().to_string();
        ui.add(egui::TextEdit::singleline(value).hint_text(hint).desired_width(300.0));
        if ui.button("...").on_hover_text("Map kiezen").clicked() {
            let start = if value.is_empty() { default.to_path_buf() } else { PathBuf::from(value.as_str()) };
            let mut dlg = rfd::FileDialog::new();
            if start.is_dir() {
                dlg = dlg.set_directory(&start);
            }
            if let Some(p) = dlg.pick_folder() {
                *value = p.to_string_lossy().to_string();
            }
        }
        if !value.is_empty() && ui.button("x").on_hover_text("Standaardmap gebruiken").clicked() {
            value.clear();
        }
    });
}

/// Where the import dialog opens: the folder set under Instellingen, else the Import folder.
pub fn import_dir(admin: &Admin) -> PathBuf {
    if admin.import_dir.is_empty() {
        settings::default_import_dir()
    } else {
        PathBuf::from(&admin.import_dir)
    }
}

pub fn attachment_dir(admin: &Admin) -> PathBuf {
    if admin.attachment_dir.is_empty() {
        settings::default_attachment_dir()
    } else {
        PathBuf::from(&admin.attachment_dir)
    }
}

/// Full path of an attachment: absolute paths stay, file names are looked up in the attachment folder.
pub fn attachment_path(admin: &Admin, a: &str) -> PathBuf {
    let p = PathBuf::from(a);
    if p.is_absolute() {
        p
    } else {
        attachment_dir(admin).join(p)
    }
}

/// Space for a vertical line between two columns in a `horizontal_top` row. Returns where the line goes;
/// draw it with `column_line` once the row is done. (`ui.separator()` there takes all the height it can
/// get, which makes a resizable window grow to the bottom of the screen.)
pub fn column_gap(ui: &mut Ui) -> f32 {
    let x = ui.cursor().left() + 6.0;
    ui.add_space(12.0);
    x
}

/// Draws the line between columns, as high as the row.
pub fn column_line(ui: &Ui, x: Option<f32>, row: egui::Rect) {
    if let Some(x) = x {
        ui.painter().vline(x, row.y_range(), ui.visuals().widgets.noninteractive.bg_stroke);
    }
}

fn window(title: &str) -> egui::Window<'static> {
    crate::app::popup(title, egui::Window::new(title.to_string()).collapsible(false).resizable(true))
}

impl Dialogs {
    pub fn handle(&mut self, act: Act, app: &mut App) {
        match act {
            Act::Import => self.start_import(app),
            Act::Profiles => self.profiles.open(app),
            Act::Accounts => {
                self.accounts = AccountsDlg { open: true, ..Default::default() };
                self.accounts.load(app, 0);
            }
            Act::SplitTx(id) => self.split.open(app, id),
            Act::Types => {
                self.types = TypesDlg { open: true, ..Default::default() };
                self.types.load(app, 0);
            }
            Act::Password => self.password = Some(PasswordDlg::default()),
            Act::Settings => {
                self.settings = Some(SettingsDlg {
                    s: app.settings.clone(),
                    import_dir: app.admin.import_dir.clone(),
                    backup_dir: app.admin.backup_dir.clone(),
                    attachment_dir: app.admin.attachment_dir.clone(),
                    join: app.admin.join_descriptions,
                    tab: 0,
                })
            }
            Act::Swap => self.columns = Some(ColumnTool { merge: false, a: 0, b: 3, sep: " ".into(), clear_source: false }),
            Act::Merge => self.columns = Some(ColumnTool { merge: true, a: 3, b: 0, sep: " ".into(), clear_source: true }),
            Act::Transfer => {
                let mut d = TransferDlg { date: fmt_date(Local::now().date_naive()), ..Default::default() };
                if let Some(a) = app.admin.accounts.first() {
                    d.from = a.number.clone();
                }
                if let Some(a) = app.admin.accounts.get(1) {
                    d.to = a.number.clone();
                }
                self.transfer = Some(d);
            }
            Act::Export => export_csv(app),
            Act::CheckAttachments => check_attachments(app),
            Act::AddAttachment => add_attachment(app),
            Act::Autocat => self.autocat.open(app),
            Act::LearnHistory => self.learn.learn_history(app),
            Act::Migrate => self.migrate.open(false),
            Act::DesktopShortcut => crate::shortcut::on_desktop(app),
            Act::Report(k) => self.report.open(k),
            Act::Budget => self.budget.open(app),
            Act::Help => self.help = true,
            Act::About => self.about = true,
            _ => {}
        }
    }

    pub fn show(&mut self, app: &mut App, ctx: &Context) {
        self.import_windows(app, ctx);
        self.profiles.show(app, ctx);
        self.accounts_window(app, ctx);
        self.split.show(app, ctx);
        self.company.show(app, ctx);
        self.types_window(app, ctx);
        self.password_window(app, ctx);
        self.settings_window(app, ctx);
        self.columns_window(app, ctx);
        self.transfer_window(app, ctx);
        self.autocat.show(app, ctx);
        self.learn.show(app, ctx);
        self.migrate.show(app, ctx);
        if !self.migrate.is_open() {
            self.shortcut.show(app, ctx);
        }
        self.report.show(app, ctx);
        self.budget.show(app, ctx);
        self.help_window(ctx);
    }

    /// Opens Instellingen on the tab Import (screenshots).
    pub fn settings_import_tab(&mut self) {
        self.settings = Some(SettingsDlg { s: Settings { import_copy: true, ..Default::default() }, import_dir: String::new(), backup_dir: String::new(), attachment_dir: String::new(), join: false, tab: 2 });
    }

    // ============================================================ import

    fn start_import(&mut self, app: &mut App) {
        let dir = import_dir(&app.admin);
        let _ = std::fs::create_dir_all(&dir);
        let Some(files) = rfd::FileDialog::new()
            .add_filter("Bankbestanden", &["csv", "txt", "tab", "xlsx", "xls"])
            .add_filter("Alle bestanden", &["*"])
            .set_directory(dir)
            .pick_files()
        else {
            return;
        };
        self.import_files(app, files);
    }

    pub fn import_files(&mut self, app: &mut App, files: Vec<PathBuf>) {
        let mut job = ImportJob::default();
        // the import folder is a fixed setting (Instellingen), not the folder of the last import
        for f in files {
            match import::detect_any(&f, &app.profiles) {
                Some((profile, rows, start)) => job.queue.push(QueueItem { path: f, profile, rows, start }),
                None => job.failed.push(format!(
                    "{}: er is geen importformaat gevonden dat bij dit bestand past. Maak er een aan via Bewerken, Importformaten.",
                    f.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
                )),
            }
        }
        self.import = job;
        self.import_continue(app);
    }

    fn import_continue(&mut self, app: &mut App) {
        while self.import.asking.is_none() {
            let Some(item) = (if self.import.queue.is_empty() { None } else { Some(self.import.queue.remove(0)) }) else { break };
            if item.profile.needs_account() {
                self.import.account_input = app.admin.accounts.first().map(|a| a.number.clone()).unwrap_or_default();
                self.import.asking = Some(item);
                return;
            }
            let parsed = import::parse(&item.profile, &item.rows, item.start, None);
            self.import.parsed.push((item.path, parsed));
        }
        if self.import.asking.is_none() && (!self.import.parsed.is_empty() || !self.import.failed.is_empty()) {
            self.import_finish(app);
        }
    }

    fn import_finish(&mut self, app: &mut App) {
        let mode = app.settings.check_double_mode;
        let existing: HashSet<String> = app.admin.transactions.iter().map(|t| import::double_key(t, mode)).collect();
        let parsed = std::mem::take(&mut self.import.parsed);
        self.import.before = Some((app.admin.clone(), app.filter.clone(), app.dirty));
        let mut new_idx: Vec<usize> = Vec::new();
        let any_new = parsed.iter().any(|(_, p)| !p.transactions.is_empty());
        if any_new {
            for t in &mut app.admin.transactions {
                t.last_import = false;
            }
        }
        for (path, p) in parsed {
            let mut res = ImportResult {
                file: path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
                profile: p.profile.title(),
                read: p.transactions.len(),
                added: 0,
                doubles: 0,
                errors: p.errors.clone(),
                note: String::new(),
            };
            if p.profile.ignores_sign() && !p.transactions.is_empty() && p.transactions.iter().all(|t| t.amount >= 0.0) {
                res.errors.insert(0, SIGN_WARNING.into());
            }
            let mut first_account = String::new();
            for mut t in p.transactions {
                if existing.contains(&import::double_key(&t, mode)) {
                    res.doubles += 1;
                    continue;
                }
                if app.settings.case_convert_import {
                    t.description = title_case(&t.description);
                    t.ref_name = title_case(&t.ref_name);
                }
                if app.admin.join_descriptions && !t.remarks.is_empty() {
                    t.description = format!("{} {}", t.description, t.remarks).trim().to_string();
                }
                for s in &t.splits {
                    if !s.category.is_empty() && app.admin.cat_index(&s.category).is_none() {
                        let _ = app.admin.add_category(None, &s.category);
                    }
                }
                t.id = app.admin.alloc_id();
                t.last_import = true;
                if first_account.is_empty() {
                    first_account = t.account.clone();
                }
                app.admin.transactions.push(t);
                new_idx.push(app.admin.transactions.len() - 1);
                res.added += 1;
            }
            if app.settings.import_copy && !inside(&path, &import_dir(&app.admin)) {
                res.note = format!("met OK komt er een kopie in {}", import_dir(&app.admin).display());
            }
            // the file itself is copied and archived after OK
            let acc = app.admin.accounts.iter().find(|a| !first_account.is_empty() && a.number == first_account && !a.archive_dir.is_empty()).cloned();
            self.import.files.push((path, acc));
            self.import.results.push(res);
        }
        app.admin.ensure_accounts();
        if app.settings.auto_cat_import && !new_idx.is_empty() {
            crate::matching::auto_categorise(&mut app.admin, &new_idx);
        }
        if app.settings.transfer_auto && !new_idx.is_empty() {
            crate::matching::check_transfers(&mut app.admin, app.settings.transfer_days);
        }
        if !new_idx.is_empty() {
            if app.settings.filter_last_import {
                let mut f = Filter::default();
                f.last_import = true;
                f.transfer = app.filter.transfer;
                app.set_filter(f);
            }
            app.changed();
        }
        self.import.show_results = true;
    }

    /// OK after an import: copy the bank files to the import folder and archive them, where asked.
    pub fn import_accept(&mut self, app: &mut App) {
        let job = std::mem::take(&mut self.import);
        let mut errors = Vec::new();
        for (path, acc) in job.files {
            let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            // first the copy: archiving may move the file
            if app.settings.import_copy {
                if let Err(e) = copy_to_import(&path, &import_dir(&app.admin)) {
                    errors.push(format!("{name}: kopiëren naar de importmap mislukt: {e}"));
                }
            }
            if let Some(acc) = acc {
                if let Err(e) = archive_file(&path, &acc) {
                    errors.push(format!("{name}: archiveren mislukt: {e}"));
                }
            }
        }
        if !errors.is_empty() {
            app.info("Importeren", errors.join("\n"));
        }
    }

    /// Annuleren after an import: nothing of it stays, and no file is copied or moved.
    pub fn import_cancel(&mut self, app: &mut App) {
        let job = std::mem::take(&mut self.import);
        if let Some((admin, filter, dirty)) = job.before {
            app.undo_import(admin, filter, dirty);
        }
    }

    fn import_windows(&mut self, app: &mut App, ctx: &Context) {
        if self.import.asking.is_some() {
            let mut done: Option<bool> = None;
            let mut cancel = false;
            let item = self.import.asking.as_ref().unwrap();
            let fname = item.path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let ptitle = item.profile.title();
            window("Rekening kiezen").anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).resizable(false).show(ctx, |ui| {
                ui.label(format!("Het bestand '{fname}' (formaat {ptitle}) bevat geen rekeningnummer."));
                ui.label("Bij welke rekening horen deze transacties?");
                egui::ComboBox::from_id_salt("imp_acc").width(260.0).selected_text(self.import.account_input.clone()).show_ui(ui, |ui| {
                    for a in &app.admin.accounts {
                        ui.selectable_value(&mut self.import.account_input, a.number.clone(), &a.number);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Of een nieuwe rekening:");
                    ui.text_edit_singleline(&mut self.import.account_input);
                });
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() && !self.import.account_input.trim().is_empty() {
                        done = Some(true);
                    }
                    if ui.button("Overslaan").on_hover_text("Dit bestand niet importeren").clicked() {
                        done = Some(false);
                    }
                    if ui.button("Annuleren").on_hover_text("Niets importeren").clicked() {
                        cancel = true;
                    }
                });
            });
            if cancel {
                self.import = ImportJob::default();
            } else if let Some(ok) = done {
                let item = self.import.asking.take().unwrap();
                if ok {
                    let acc = self.import.account_input.clone();
                    let parsed = import::parse(&item.profile, &item.rows, item.start, Some(&acc));
                    self.import.parsed.push((item.path, parsed));
                }
                self.import_continue(app);
            }
        }
        if self.import.show_results {
            let mut close = false;
            let mut cancel = false;
            // the rest of the program waits for the answer
            egui::Modal::new(egui::Id::new("import_result")).show(ctx, |ui| {
                ui.set_max_width((ctx.content_rect().width() - 80.0).max(300.0));
                // no separator line: it would stretch the window over the whole screen
                ui.heading("Importeren");
                ui.add_space(6.0);
                egui::ScrollArea::both().max_height(400.0).show(ui, |ui| {
                    if self.import.results.is_empty() && self.import.failed.is_empty() {
                        ui.label("Er is niets ingelezen.");
                    }
                    if !self.import.results.is_empty() {
                        egui::Grid::new("imp_res").striped(true).num_columns(5).show(ui, |ui| {
                        ui.strong("Bestand");
                        ui.strong("Formaat");
                        ui.strong("Gelezen");
                        ui.strong("Nieuw");
                        ui.strong("Dubbel");
                        ui.end_row();
                        for r in &self.import.results {
                            ui.label(&r.file);
                            ui.label(&r.profile);
                            ui.label(r.read.to_string());
                            ui.label(r.added.to_string());
                            ui.label(r.doubles.to_string());
                            ui.end_row();
                        }
                        });
                    }
                    // long messages wrap
                    ui.set_max_width(ui.available_width().min(720.0));
                    for r in &self.import.results {
                        for e in r.errors.iter().take(30) {
                            ui.colored_label(egui::Color32::from_rgb(180, 0, 0), format!("{}: {}", r.file, e));
                        }
                    }
                    for r in self.import.results.iter().filter(|r| !r.note.is_empty()) {
                        ui.weak(format!("{}: {}", r.file, r.note));
                    }
                    for f in &self.import.failed {
                        ui.colored_label(egui::Color32::from_rgb(180, 0, 0), f);
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        close = true;
                    }
                    if self.import.results.iter().any(|r| r.added > 0) && ui.button("Annuleren").on_hover_text("De import ongedaan maken: alles wordt weer zoals ervoor").clicked() {
                        cancel = true;
                    }
                });
            });
            if close {
                self.import_accept(app);
            } else if cancel {
                self.import_cancel(app);
            }
        }
    }

    // ============================================================ accounts

    fn accounts_window(&mut self, app: &mut App, ctx: &Context) {
        if !self.accounts.open {
            return;
        }
        let mut open = true;
        let af = app.settings.account_format;
        window("Rekeningen").open(&mut open).default_size([820.0, 700.0]).show(ctx, |ui| {
            let mut line = None;
            let row = ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(250.0);
                    egui::ScrollArea::vertical().id_salt("acc_list").max_height(380.0).show(ui, |ui| {
                        let mut pick = None;
                        for (k, a) in app.admin.accounts.iter().enumerate() {
                            let label = if a.description.is_empty() { fmt_account(&a.number, af) } else { format!("{} - {}", fmt_account(&a.number, af), a.description) };
                            if ui.selectable_label(self.accounts.sel == k, label).clicked() {
                                pick = Some(k);
                            }
                        }
                        if let Some(k) = pick {
                            self.accounts.load(app, k);
                        }
                    });
                    ui.horizontal(|ui| {
                        let k = self.accounts.sel;
                        if ui.button("Toevoegen...").on_hover_text("Een nieuwe rekening toevoegen").clicked() {
                            app.ask_new_account();
                        }
                        if ui.add_enabled(k < app.admin.accounts.len(), egui::Button::new("Verwijderen...")).on_hover_text("Verwijdert de rekening en al haar transacties").clicked() {
                            let num = app.admin.accounts[k].number.clone();
                            app.ask_delete_account(&num);
                        }
                    });
                });
                line = Some(column_gap(ui));
                let k = self.accounts.sel;
                if k >= app.admin.accounts.len() {
                    ui.weak("Er zijn nog geen rekeningen. Rekeningen ontstaan bij het importeren.");
                    return;
                }
                ui.vertical(|ui| {
                    let mut changed = false;
                    let number = app.admin.accounts[k].number.clone();
                    let current = app.admin.account_balance(&number, None, false);
                    egui::Grid::new("acc_grid").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                        let a = &mut app.admin.accounts[k];
                        ui.label("Rekeningnummer");
                        ui.horizontal(|ui| {
                            ui.text_edit_singleline(&mut self.accounts.rename);
                            if ui.button("Wijzig nummer").on_hover_text("Past ook alle transacties en tegenrekeningen aan").clicked() {
                                let new = normalize_account(&self.accounts.rename);
                                if !new.is_empty() && new != number {
                                    self.accounts.rename = new.clone();
                                    changed = true;
                                }
                            }
                        });
                        ui.end_row();
                        ui.label("Omschrijving");
                        changed |= ui.text_edit_singleline(&mut a.description).changed();
                        ui.end_row();
                        ui.label("Soort");
                        egui::ComboBox::from_id_salt("acc_kind").selected_text(if a.kind == 1 { "Spaarrekening" } else { "Betaalrekening" }).show_ui(ui, |ui| {
                            changed |= ui.selectable_value(&mut a.kind, 0, "Betaalrekening").changed();
                            changed |= ui.selectable_value(&mut a.kind, 1, "Spaarrekening").changed();
                        });
                        ui.end_row();
                        ui.label("Beginsaldo");
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut self.accounts.start_text).desired_width(110.0));
                            if ui.button("Toepassen").clicked() {
                                if let Some(v) = parse_amount_nl(&self.accounts.start_text) {
                                    a.start_balance = round2(v);
                                    changed = true;
                                }
                            }
                        });
                        ui.end_row();
                        ui.label("Huidig saldo");
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut self.accounts.current_text).desired_width(110.0));
                            if ui.button("Toepassen").on_hover_text("Berekent het beginsaldo zo dat het saldo na de laatste transactie dit bedrag is").clicked() {
                                if let Some(v) = parse_amount_nl(&self.accounts.current_text) {
                                    a.start_balance = round2(a.start_balance + v - current);
                                    changed = true;
                                }
                            }
                        });
                        ui.end_row();
                        ui.label("Website");
                        changed |= ui.text_edit_singleline(&mut a.website).changed();
                        ui.end_row();
                        ui.label("Archiefmap bankbestanden");
                        ui.horizontal(|ui| {
                            changed |= ui.text_edit_singleline(&mut a.archive_dir).changed();
                            if ui.button("...").clicked() {
                                if let Some(d) = rfd::FileDialog::new().pick_folder() {
                                    a.archive_dir = d.to_string_lossy().to_string();
                                    changed = true;
                                }
                            }
                        });
                        ui.end_row();
                        ui.label("");
                        ui.horizontal(|ui| {
                            changed |= ui.checkbox(&mut a.archive_datetime, "Datum/tijd voor de naam").changed();
                            changed |= ui.checkbox(&mut a.archive_move, "Verplaatsen (anders kopiëren)").changed();
                        });
                        ui.end_row();
                        ui.label("Specificatie");
                        let names = ["Omschrijving", "Opmerkingen", "Ten name van"];
                        let cur = a.spec.iter().map(|&x| names[x as usize % 3]).collect::<Vec<_>>().join(", ");
                        egui::ComboBox::from_id_salt("acc_spec").width(300.0).selected_text(cur).show_ui(ui, |ui| {
                            for order in [[0u8, 2, 1], [0, 1, 2], [2, 0, 1], [1, 0, 2], [2, 1, 0], [1, 2, 0]] {
                                let label = order.iter().map(|&x| names[x as usize]).collect::<Vec<_>>().join(", ");
                                if ui.selectable_label(a.spec == order, label).clicked() {
                                    a.spec = order.to_vec();
                                    changed = true;
                                }
                            }
                        });
                        ui.end_row();
                    });
                    if self.accounts.rename != number && changed && !self.accounts.rename.is_empty() {
                        let new = self.accounts.rename.clone();
                        if app.admin.accounts.iter().any(|a| a.number == new) {
                            app.info("Rekeningen", format!("De rekening {new} bestaat al."));
                            self.accounts.rename = number.clone();
                        } else {
                            for t in &mut app.admin.transactions {
                                if t.account == number {
                                    t.account = new.clone();
                                }
                                if t.ref_account == number {
                                    t.ref_account = new.clone();
                                }
                            }
                            app.admin.accounts[k].number = new.clone();
                            app.admin.accounts.sort_by(|a, b| a.number.cmp(&b.number));
                            let nk = app.admin.accounts.iter().position(|a| a.number == new).unwrap_or(0);
                            self.accounts.sel = nk;
                        }
                    }
                    if changed {
                        app.changed();
                        let k = self.accounts.sel;
                        self.accounts.load(app, k);
                    }
                    ui.add_space(6.0);
                    ui.label(format!("Saldo na de laatste transactie: {}", fmt_amount(app.admin.account_balance(&app.admin.accounts[self.accounts.sel.min(app.admin.accounts.len() - 1)].number, None, false))));
                    ui.add_space(8.0);
                    ui.separator();
                    self.accounts.year_ends(ui, app);
                });
            });
            column_line(ui, line, row.response.rect);
        });
        self.accounts.open = open;
    }

    // ============================================================ transaction types

    fn types_window(&mut self, app: &mut App, ctx: &Context) {
        if !self.types.open {
            return;
        }
        let mut open = true;
        window("Transactietypes").open(&mut open).default_size([560.0, 400.0]).show(ctx, |ui| {
            ui.weak("Een transactietype hoort bij een of meer banktypes of bankcodes (gescheiden door ';'). Het eerste type dat past wordt gebruikt.");
            let mut line = None;
            let row = ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(220.0);
                    egui::ScrollArea::vertical().id_salt("types_list").max_height(300.0).show(ui, |ui| {
                        let mut pick = None;
                        for (k, t) in app.admin.types.iter().enumerate() {
                            if ui.selectable_label(self.types.sel == k, &t.name).clicked() {
                                pick = Some(k);
                            }
                        }
                        if let Some(k) = pick {
                            self.types.load(app, k);
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Nieuw").clicked() {
                            app.admin.types.push(TransType { name: format!("Type {}", app.admin.types.len() + 1), codes: Vec::new() });
                            let k = app.admin.types.len() - 1;
                            self.types.load(app, k);
                            app.changed();
                        }
                        let k = self.types.sel;
                        if ui.add_enabled(k < app.admin.types.len(), egui::Button::new("Verwijderen")).clicked() {
                            app.admin.types.remove(k);
                            self.types.load(app, 0);
                            app.changed();
                        }
                        if ui.add_enabled(k > 0 && k < app.admin.types.len(), egui::Button::new("▲")).clicked() {
                            app.admin.types.swap(k, k - 1);
                            self.types.sel = k - 1;
                            app.changed();
                        }
                        if ui.add_enabled(k + 1 < app.admin.types.len(), egui::Button::new("▼")).clicked() {
                            app.admin.types.swap(k, k + 1);
                            self.types.sel = k + 1;
                            app.changed();
                        }
                    });
                });
                line = Some(column_gap(ui));
                let k = self.types.sel;
                if k < app.admin.types.len() {
                    ui.vertical(|ui| {
                        ui.label("Naam");
                        if ui.text_edit_singleline(&mut app.admin.types[k].name).changed() {
                            app.changed();
                        }
                        ui.label("Banktypes / bankcodes");
                        if ui.add(egui::TextEdit::multiline(&mut self.types.codes).desired_rows(6)).changed() {
                            app.admin.types[k].codes = self.types.codes.split([';', '\n']).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                            app.changed();
                        }
                        let used = app.admin.transactions.iter().filter(|t| app.admin.type_of(t) == app.admin.types[k].name).count();
                        ui.weak(format!("{used} transacties hebben dit type."));
                    });
                }
            });
            column_line(ui, line, row.response.rect);
            ui.separator();
            ui.collapsing("Banktypes die nog geen type hebben", |ui| {
                let mut seen: Vec<String> = Vec::new();
                for t in &app.admin.transactions {
                    if !t.bank_type.is_empty() && app.admin.type_of(t).is_empty() && !seen.contains(&t.bank_type) {
                        seen.push(t.bank_type.clone());
                    }
                }
                seen.sort();
                ui.label(if seen.is_empty() { "Geen.".to_string() } else { seen.join("; ") });
            });
        });
        self.types.open = open;
    }

    // ============================================================ password

    fn password_window(&mut self, app: &mut App, ctx: &Context) {
        let Some(d) = &mut self.password else { return };
        let mut close = false;
        window("Wijzig wachtwoord").anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).resizable(false).show(ctx, |ui| {
            egui::Grid::new("pw_grid").num_columns(2).show(ui, |ui| {
                if !app.admin.password.is_empty() {
                    ui.label("Huidig wachtwoord");
                    ui.add(egui::TextEdit::singleline(&mut d.old).password(true));
                    ui.end_row();
                }
                ui.label("Nieuw wachtwoord");
                ui.add(egui::TextEdit::singleline(&mut d.new1).password(true));
                ui.end_row();
                ui.label("Herhaal nieuw wachtwoord");
                ui.add(egui::TextEdit::singleline(&mut d.new2).password(true));
                ui.end_row();
            });
            ui.weak("Laat het nieuwe wachtwoord leeg om het wachtwoord te verwijderen. Let op: het wachtwoord beschermt alleen tegen openen in BankTrans2, het bestand is niet versleuteld.");
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    if !app.admin.password.is_empty() && d.old != app.admin.password {
                        app.info("Wachtwoord", "Het gegeven wachtwoord is niet correct.");
                    } else if d.new1 != d.new2 {
                        app.info("Wachtwoord", "De nieuwe wachtwoorden zijn niet gelijk.");
                    } else {
                        app.admin.password = d.new1.clone();
                        app.dirty = true;
                        close = true;
                    }
                }
                if ui.button("Annuleren").clicked() {
                    close = true;
                }
            });
        });
        if close {
            self.password = None;
        }
    }

    // ============================================================ settings

    fn settings_window(&mut self, app: &mut App, ctx: &Context) {
        let Some(d) = &mut self.settings else { return };
        let mut result: Option<bool> = None;
        // the folders used when a field is left empty, shown greyed in the field
        let def_admin = settings::default_admin_dir();
        let def_backup = settings::default_backup_dir();
        let def_attach = settings::default_attachment_dir();
        let def_import = settings::default_import_dir();
        window("Instellingen").default_size([620.0, 460.0]).show(ctx, |ui| {
            ui.horizontal(|ui| {
                for (k, name) in ["Algemeen", "Transacties", "Import", "Weergave", "Kleuren"].iter().enumerate() {
                    ui.selectable_value(&mut d.tab, k as u8, *name);
                }
            });
            ui.separator();
            let s = &mut d.s;
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| match d.tab {
                0 => {
                    ui.checkbox(&mut s.auto_open, "Bij het starten de laatste administratie openen");
                    folder_row(ui, "Map voor administraties:", &mut s.data_dir, &def_admin);
                    folder_row(ui, "Map voor backups:", &mut d.backup_dir, &def_backup);
                    folder_row(ui, "Map voor bijlagen:", &mut d.attachment_dir, &def_attach);
                    ui.horizontal(|ui| {
                        ui.label("Bij een bijlage het bestand:");
                        egui::ComboBox::from_id_salt("att_act").selected_text(["alleen koppelen", "kopiëren naar de bijlagenmap", "verplaatsen naar de bijlagenmap"][s.attachment_action.min(2) as usize]).show_ui(ui, |ui| {
                            ui.selectable_value(&mut s.attachment_action, 0, "alleen koppelen");
                            ui.selectable_value(&mut s.attachment_action, 1, "kopiëren naar de bijlagenmap");
                            ui.selectable_value(&mut s.attachment_action, 2, "verplaatsen naar de bijlagenmap");
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label("Tekst voor 'geen categorie' in overzichten:");
                        ui.text_edit_singleline(&mut s.unknown_cat_text);
                    });
                }
                1 => {
                    ui.checkbox(&mut s.edit_all_fields, "Alle velden van geïmporteerde transacties mogen gewijzigd worden");
                    ui.checkbox(&mut s.sort_desc, "Nieuwste transacties bovenaan");
                    ui.horizontal(|ui| {
                        ui.label("Dubbelklikken op een transactie:");
                        egui::ComboBox::from_id_salt("dbl").selected_text(["doet niets", "aanpassen"][s.double_click.min(1) as usize]).show_ui(ui, |ui| {
                            ui.selectable_value(&mut s.double_click, 0, "doet niets");
                            ui.selectable_value(&mut s.double_click, 1, "aanpassen");
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label("Datumfilter op:");
                        ui.radio_value(&mut s.filter_posted, true, "Boekingsdatum");
                        ui.radio_value(&mut s.filter_posted, false, "Rentedatum");
                    });
                    ui.horizontal(|ui| {
                        ui.label("Standaard filter op overboekingen:");
                        egui::ComboBox::from_id_salt("trf").selected_text(["alles tonen", "alleen overboekingen", "zonder overboekingen"][s.transfer_filter.min(2) as usize]).show_ui(ui, |ui| {
                            ui.selectable_value(&mut s.transfer_filter, 0, "alles tonen");
                            ui.selectable_value(&mut s.transfer_filter, 1, "alleen overboekingen");
                            ui.selectable_value(&mut s.transfer_filter, 2, "zonder overboekingen");
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label("Overboekingen zoeken binnen");
                        ui.add(egui::DragValue::new(&mut s.transfer_days).range(0..=60));
                        ui.label("dagen");
                    });
                    ui.checkbox(&mut s.cat_allow_parents, "Categorieën met subcategorieën mogen ook toegekend worden");
                }
                2 => {
                    ui.horizontal(|ui| {
                        ui.label("Dubbele transacties herkennen aan:");
                        egui::ComboBox::from_id_salt("dbl_mode")
                            .selected_text(["rekening, datum, bedrag", "rekening, datum, bedrag, tegenrekening", "rekening, datum, bedrag, tegenrekening, omschrijving"][s.check_double_mode.min(2) as usize])
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut s.check_double_mode, 0, "rekening, datum, bedrag");
                                ui.selectable_value(&mut s.check_double_mode, 1, "rekening, datum, bedrag, tegenrekening");
                                ui.selectable_value(&mut s.check_double_mode, 2, "rekening, datum, bedrag, tegenrekening, omschrijving");
                            });
                    });
                    ui.checkbox(&mut s.auto_cat_import, "Na importeren automatisch categoriseren");
                ui.checkbox(&mut s.learn_offer, "Na handmatig categoriseren een criterium voorstellen");
                    ui.checkbox(&mut s.transfer_auto, "Na importeren overboekingen zoeken");
                    ui.checkbox(&mut s.filter_last_import, "Na importeren alleen de laatste import tonen");
                    ui.checkbox(&mut s.case_convert_import, "Omschrijving en naam omzetten naar beginhoofdletters");
                    ui.checkbox(&mut d.join, "Opmerkingen achter de omschrijving zetten");
                    folder_row(ui, "Map voor bankbestanden:", &mut d.import_dir, &def_import);
                    ui.checkbox(&mut s.import_copy, "Bankbestand uit een andere map ook naar deze map kopiëren").on_hover_text("Kiest u bij Importeren een bestand uit bijvoorbeeld Downloads, dan komt er een kopie in de map voor bankbestanden. Het origineel blijft staan.");
                }
                3 => {
                    ui.checkbox(&mut s.dark_mode, "Donkere modus");
                    ui.horizontal(|ui| {
                        ui.label("Lettergrootte");
                        ui.add(egui::Slider::new(&mut s.font_size, 9.0..=24.0));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Extra regelafstand");
                        ui.add(egui::Slider::new(&mut s.row_spacing, 0.0..=12.0));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Rekeningnummers tonen:");
                        egui::ComboBox::from_id_salt("accfmt").selected_text(["zoals opgeslagen", "makkelijk leesbaar (groepen van 4)", "alleen rekeningnummer (IBAN)"][s.account_format.min(2) as usize]).show_ui(ui, |ui| {
                            ui.selectable_value(&mut s.account_format, 0, "zoals opgeslagen");
                            ui.selectable_value(&mut s.account_format, 1, "makkelijk leesbaar (groepen van 4)");
                            ui.selectable_value(&mut s.account_format, 2, "alleen rekeningnummer (IBAN)");
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label("Bedragen uitlijnen:");
                        ui.radio_value(&mut s.amount_alignment, 0, "rechts");
                        ui.radio_value(&mut s.amount_alignment, 1, "negatief rechts, positief links");
                    });
                    ui.checkbox(&mut s.expand_category, "Categorieën in Elementenbeheer openklappen");
                    ui.checkbox(&mut s.expand_account, "Rekeningen in Elementenbeheer openklappen");
                    ui.checkbox(&mut s.expand_filter, "Filters in Elementenbeheer openklappen");
                }
                _ => {
                    ui.checkbox(&mut s.color_amounts, "Bedragen in kleur");
                    ui.checkbox(&mut s.color_balances, "Saldi in kleur");
                    egui::Grid::new("colors").num_columns(2).show(ui, |ui| {
                        for (label, c) in [
                            ("Negatief bedrag", &mut s.color_neg),
                            ("Positief bedrag", &mut s.color_pos),
                            ("Budget: binnen budget", &mut s.budget_in),
                            ("Budget: waarschuwing", &mut s.budget_warning),
                            ("Budget: buiten budget", &mut s.budget_out),
                        ] {
                            ui.label(label);
                            ui.color_edit_button_srgb(c);
                            ui.end_row();
                        }
                    });
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    result = Some(true);
                }
                if ui.button("Annuleren").clicked() {
                    result = Some(false);
                }
                if ui.button("Standaardwaarden").clicked() {
                    let keep = (d.s.column_order.clone(), d.s.hidden_columns.clone(), d.s.column_widths.clone(), d.s.file_name.clone());
                    d.s = Settings::default();
                    d.s.column_order = keep.0;
                    d.s.hidden_columns = keep.1;
                    d.s.column_widths = keep.2;
                    d.s.file_name = keep.3;
                }
            });
        });
        if let Some(ok) = result {
            if ok {
                let d = self.settings.take().unwrap();
                let posted_changed = d.s.filter_posted != app.settings.filter_posted;
                // keep things changed in the main window since the dialog opened
                let mut s = d.s;
                s.column_order = app.settings.column_order.clone();
                s.hidden_columns = app.settings.hidden_columns.clone();
                s.column_widths = app.settings.column_widths.clone();
                s.file_name = app.settings.file_name.clone();
                app.settings = s;
                if !app.shot_mode {
                    settings::save(&app.settings);
                }
                if app.admin.import_dir != d.import_dir || app.admin.backup_dir != d.backup_dir || app.admin.attachment_dir != d.attachment_dir || app.admin.join_descriptions != d.join {
                    app.admin.import_dir = d.import_dir;
                    app.admin.backup_dir = d.backup_dir;
                    app.admin.attachment_dir = d.attachment_dir;
                    app.admin.join_descriptions = d.join;
                    app.dirty = true;
                }
                let _ = posted_changed;
                app.needs_refresh = true;
            } else {
                self.settings = None;
            }
        }
    }

    // ============================================================ column tools

    fn columns_window(&mut self, app: &mut App, ctx: &Context) {
        let Some(d) = &mut self.columns else { return };
        let mut close = false;
        let title = if d.merge { "Gegevens in kolommen samenvoegen" } else { "Gegevens omwisselen tussen kolommen" };
        let n = app.selection_sorted().len();
        window(title).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).resizable(false).show(ctx, |ui| {
            ui.label(format!("Dit wordt gedaan voor {n} geselecteerde transacties."));
            egui::Grid::new("coltool").num_columns(2).show(ui, |ui| {
                ui.label(if d.merge { "Van kolom" } else { "Kolom" });
                egui::ComboBox::from_id_salt("ct_a").selected_text(TEXT_FIELDS[d.a]).show_ui(ui, |ui| {
                    for (k, f) in TEXT_FIELDS.iter().enumerate() {
                        ui.selectable_value(&mut d.a, k, *f);
                    }
                });
                ui.end_row();
                ui.label(if d.merge { "Achter kolom" } else { "met kolom" });
                egui::ComboBox::from_id_salt("ct_b").selected_text(TEXT_FIELDS[d.b]).show_ui(ui, |ui| {
                    for (k, f) in TEXT_FIELDS.iter().enumerate() {
                        ui.selectable_value(&mut d.b, k, *f);
                    }
                });
                ui.end_row();
                if d.merge {
                    ui.label("Scheidingsteken");
                    ui.text_edit_singleline(&mut d.sep);
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut d.clear_source, "Van-kolom daarna leegmaken");
                    ui.end_row();
                }
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(d.a != d.b && n > 0, egui::Button::new("OK")).clicked() {
                    for i in app.selection_sorted() {
                        let t = &mut app.admin.transactions[i];
                        let a = text_field(t, d.a).clone();
                        let b = text_field(t, d.b).clone();
                        if d.merge {
                            if !a.is_empty() {
                                *text_field(t, d.b) = if b.is_empty() { a.clone() } else { format!("{b}{}{a}", d.sep) };
                                if d.clear_source {
                                    text_field(t, d.a).clear();
                                }
                            }
                        } else {
                            *text_field(t, d.a) = b;
                            *text_field(t, d.b) = a;
                        }
                    }
                    app.changed();
                    close = true;
                }
                if ui.button("Annuleren").clicked() {
                    close = true;
                }
            });
        });
        if close {
            self.columns = None;
        }
    }

    // ============================================================ transfer

    fn transfer_window(&mut self, app: &mut App, ctx: &Context) {
        let Some(d) = &mut self.transfer else { return };
        let mut close = false;
        window("Overboeken").anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).resizable(false).show(ctx, |ui| {
            ui.weak("Maakt twee transacties aan (af van de ene, bij op de andere eigen rekening), beide gemarkeerd als overboeking.");
            egui::Grid::new("trf_grid").num_columns(2).show(ui, |ui| {
                for (label, v, id) in [("Van rekening", &mut d.from, "trf_from"), ("Naar rekening", &mut d.to, "trf_to")] {
                    ui.label(label);
                    egui::ComboBox::from_id_salt(id).width(240.0).selected_text(v.clone()).show_ui(ui, |ui| {
                        for a in &app.admin.accounts {
                            ui.selectable_value(v, a.number.clone(), &a.number);
                        }
                    });
                    ui.end_row();
                }
                ui.label("Datum");
                ui.text_edit_singleline(&mut d.date);
                ui.end_row();
                ui.label("Bedrag");
                ui.text_edit_singleline(&mut d.amount);
                ui.end_row();
                ui.label("Omschrijving");
                ui.text_edit_singleline(&mut d.description);
                ui.end_row();
            });
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    match (parse_date_nl(&d.date), parse_amount_nl(&d.amount)) {
                        (Some(date), Some(amount)) if d.from != d.to && !d.from.is_empty() && !d.to.is_empty() => {
                            let amount = round2(amount.abs());
                            for (acc, other, sign) in [(&d.from, &d.to, -1.0), (&d.to, &d.from, 1.0)] {
                                let t = Transaction {
                                    id: app.admin.alloc_id(),
                                    account: acc.clone(),
                                    ref_account: other.clone(),
                                    interest_date: date,
                                    posted_date: date,
                                    amount: sign * amount,
                                    description: d.description.clone(),
                                    transfer: true,
                                    ..Default::default()
                                };
                                app.admin.transactions.push(t);
                            }
                            app.changed();
                            close = true;
                        }
                        _ => app.info("Overboeken", "Vul twee verschillende rekeningen, een geldige datum en een bedrag in."),
                    }
                }
                if ui.button("Annuleren").clicked() {
                    close = true;
                }
            });
        });
        if close {
            self.transfer = None;
        }
    }

    // ============================================================ help

    fn help_window(&mut self, ctx: &Context) {
        if self.help {
            let mut open = true;
            window("Help").open(&mut open).default_size([620.0, 520.0]).show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (title, text) in HELP {
                        ui.heading(*title);
                        ui.label(*text);
                        ui.add_space(8.0);
                    }
                });
            });
            self.help = open;
        }
        if self.about {
            let mut open = true;
            window("Over BankTrans2").open(&mut open).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.heading(format!("BankTrans2 {}", env!("CARGO_PKG_VERSION")));
                ui.label("Bankafschriften inlezen, categoriseren, filteren en overzichten maken.");
                ui.label("Een nieuwe, zelfstandige versie in Rust van het niet meer onderhouden programma BankTrans. Leest oude .bav administraties.");
                ui.label("Open source, licentie GPL-3.0-or-later.");
                ui.label("Gemaakt met egui / eframe.");
            });
            self.about = open;
        }
    }
}

const HELP: &[(&str, &str)] = &[
    ("Het scherm", "Links staan Elementenbeheer (categorieën, rekeningen en bewaarde filters), het Filter en de Totalen. In het midden staat de lijst met transacties, onder de lijst de Details van de gekozen transactie. Grafieken staan onder Overzichten. Vensters kunnen gesloten en via Beeld, Vensters weer geopend worden."),
    ("Importeren", "Kies Bestand, Importeren en selecteer een of meer bestanden van de bank. Het programma zoekt zelf het importformaat dat bij het bestand past. Transacties die al bestaan worden overgeslagen. Na het importeren worden de nieuwe transacties automatisch gecategoriseerd en (als ingesteld) alleen de laatste import getoond."),
    ("Importformaten", "Elk importformaat is een XML-bestand in de map Profiles (zie Bewerken, Importformaten, Open map). Een formaat beschrijft het scheidingsteken, het datumformaat, het decimaalteken en per kolom welk veld erin staat. Met 'Maak van voorbeeldbestand' wordt een formaat gemaakt uit de kopregel van een bankbestand. Eigen formaten staan vetgedrukt en kunnen met anderen gedeeld worden."),
    ("Categorieën", "Een categorie kan met de rechter muisknop worden toegekend aan de geselecteerde transacties. Een transactie kan over meerdere categorieën worden gesplitst (Details, Categorie(ën)); een extra categorie telt altijd het volledige bedrag mee. Categorieën worden beheerd in Elementenbeheer (rechter muisknop)."),
    ("Automatisch categoriseren", "Bij elke categorie kunnen criteria worden opgegeven (Bewerken, Categoriseren). Een transactie die precies bij één categorie past krijgt die categorie. Handmatig toegekende categorieën blijven altijd staan. In de eenvoudige weergave is elk criterium een zoektekst; in de uitgebreide weergave kunnen veld, voorwaarde, 'en/of' en groepen gekozen worden."),
    ("Filter", "Het filter beperkt de lijst. Datum en bedrag kunnen een bereik ('..') of één waarde ('=') zijn. In Tekstvelden kan '*' (nul of meer tekens) en '?' (één teken) gebruikt worden; begin met '~' voor een reguliere expressie. Een filter kan onder een naam bewaard worden."),
    ("Overboekingen", "Een overboeking tussen eigen rekeningen telt niet mee in het totaalsaldo. Extra, Controleer overboekingen zoekt paren van transacties tussen eigen rekeningen met tegengestelde bedragen binnen het ingestelde aantal dagen."),
    ("Overzichten en budget", "Onder Overzichten staan vier overzichten over de gefilterde transacties; elk overzicht kan als CSV-bestand bewaard worden. Met Bewerken, Budgetteren wordt per jaar en per categorie een budget per maand vastgelegd en met de werkelijke bedragen vergeleken."),
    ("Bestanden", "Een administratie wordt bewaard als .bt2-bestand. Oude BankTrans-bestanden (.bav) kunnen geopend worden en worden bij opslaan als .bt2 bewaard; het oude bestand blijft ongewijzigd. Bestand, Backup administratie maakt een alleen-lezen kopie (.bac)."),
];

impl AccountsDlg {
    pub fn select(&mut self, app: &App, k: usize) {
        self.load(app, k);
    }

    /// Jaarsaldi: the official balance on 31 December per year. Filling one in books (or updates)
    /// a correction on 31 December for the difference with BankTrans2's balance.
    fn year_ends(&mut self, ui: &mut Ui, app: &mut App) {
        let Some(number) = app.admin.accounts.get(self.sel).map(|a| a.number.clone()) else { return };
        ui.label(RichText::new("Jaarsaldi").strong());
        ui.weak("Vul het officiële saldo op 31 december in (jaarafschrift van de bank). Is het saldo in BankTrans2 anders, dan wordt op 31-12 een correctie geboekt in de categorie 'Correctie'. Leegmaken haalt de correctie weg.");
        let rows = crate::year_end::rows(&app.admin, &number);
        if rows.is_empty() {
            ui.weak("Deze rekening heeft nog geen transacties.");
            return;
        }
        let neg = app.neg();
        let mut commit: Option<i32> = None;
        egui::ScrollArea::vertical().id_salt("year_ends").max_height(230.0).show(ui, |ui| {
            egui::Grid::new("year_grid").num_columns(5).striped(true).spacing([18.0, 4.0]).show(ui, |ui| {
                for h in ["Jaar", "Officieel saldo 31-12", "Saldo BankTrans2", "Verschil", "Correctie"] {
                    ui.label(RichText::new(h).strong());
                }
                ui.end_row();
                let amount = |ui: &mut Ui, v: f64| {
                    let t = RichText::new(fmt_amount(v));
                    ui.label(if v < -0.0049 { t.color(neg) } else { t });
                };
                for r in rows.iter().rev() {
                    ui.label(r.year.to_string());
                    let text = self.year_texts.entry(r.year).or_default();
                    let resp = ui.add(egui::TextEdit::singleline(text).desired_width(110.0).hint_text("invullen").horizontal_align(egui::Align::Max));
                    if resp.lost_focus() {
                        commit = Some(r.year);
                    }
                    amount(ui, r.computed);
                    match r.difference() {
                        Some(d) if d.abs() >= 0.005 => amount(ui, d),
                        Some(_) => {
                            ui.label("klopt");
                        }
                        None => {
                            ui.weak("-");
                        }
                    }
                    match r.correction {
                        Some(c) => amount(ui, c),
                        None => {
                            ui.weak("-");
                        }
                    };
                    ui.end_row();
                }
            });
        });
        // after importing or adding transactions in an earlier year, a correction may no longer fit
        let stale = rows.iter().any(|r| r.difference().is_some_and(|d| (d - r.correction.unwrap_or(0.0)).abs() >= 0.005));
        if stale {
            ui.horizontal(|ui| {
                ui.colored_label(neg, "Een correctie past niet meer bij het verschil (er zijn transacties bijgekomen of veranderd).");
                if ui.button("Correcties bijwerken").clicked() {
                    crate::year_end::apply(&mut app.admin, &number);
                    app.changed();
                }
            });
        }
        if let Some(year) = commit {
            let text = self.year_texts.get(&year).cloned().unwrap_or_default();
            let acc = &mut app.admin.accounts[self.sel];
            let before = acc.year_ends.get(&year).copied();
            let after = if text.trim().is_empty() {
                None
            } else {
                match parse_amount_nl(&text) {
                    Some(v) => Some(round2(v)),
                    None => {
                        app.info("Jaarsaldi", format!("'{}' is geen bedrag.", text.trim()));
                        self.year_texts.insert(year, before.map(fmt_amount).unwrap_or_default());
                        return;
                    }
                }
            };
            if after != before {
                match after {
                    Some(v) => acc.year_ends.insert(year, v),
                    None => acc.year_ends.remove(&year),
                };
                crate::year_end::apply(&mut app.admin, &number);
                app.changed();
            }
            self.year_texts.insert(year, after.map(fmt_amount).unwrap_or_default());
            self.current_text = fmt_amount(app.admin.account_balance(&number, None, false));
        }
    }

    fn load(&mut self, app: &App, k: usize) {
        self.sel = k;
        if let Some(a) = app.admin.accounts.get(k) {
            self.start_text = fmt_amount(a.start_balance);
            self.current_text = fmt_amount(app.admin.account_balance(&a.number, None, false));
            self.rename = a.number.clone();
            self.year_texts = a.year_ends.iter().map(|(y, v)| (*y, fmt_amount(*v))).collect();
        }
    }
}

impl TypesDlg {
    fn load(&mut self, app: &App, k: usize) {
        self.sel = k;
        self.codes = app.admin.types.get(k).map(|t| t.codes.join("; ")).unwrap_or_default();
    }
}

/// Build a new profile from the header row of a bank file.
pub fn profile_from_sample() -> Option<Profile> {
    let f = rfd::FileDialog::new().add_filter("Bankbestanden", &["csv", "txt", "tab", "xlsx"]).add_filter("Alle bestanden", &["*"]).pick_file()?;
    let is_xlsx = f.extension().is_some_and(|e| e.eq_ignore_ascii_case("xlsx"));
    let mut p = Profile {
        name: short_name(&f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()),
        version: Local::now().format("%Y-%m").to_string(),
        kind: if is_xlsx { Kind::Xlsx } else { Kind::Delimited },
        ..Default::default()
    };
    let rows = if is_xlsx {
        import::read_xlsx(&f).ok()?.rows
    } else {
        let text = import::decode(&std::fs::read(&f).ok()?);
        let first = text.lines().next().unwrap_or("");
        let delim = [';', '\t', ',', '|'].into_iter().max_by_key(|d| first.matches(*d).count()).unwrap_or(';');
        p.delimiter = delim;
        import::split_delimited(&text, delim, '"')
    };
    guess_columns(&mut p, &rows)?;
    Some(p)
}

/// A short name for a format from a file name: at most two words, up to the first one with a digit
/// (account numbers and dates).
fn short_name(stem: &str) -> String {
    let words: Vec<&str> = stem.split(|c: char| c.is_whitespace() || c == '_').filter(|w| !w.is_empty()).take_while(|w| !w.chars().any(|c| c.is_ascii_digit())).filter(|w| w.chars().any(|c| c.is_alphabetic())).take(2).collect();
    if words.is_empty() { "Nieuw formaat".into() } else { words.join(" ") }
}

/// Fills the columns, date format, decimal sign and debit text of a new format from a sample file.
fn guess_columns(p: &mut Profile, rows: &[Vec<String>]) -> Option<()> {
    let header = rows.first()?;
    let sample = rows.get(1);
    for (k, h) in header.iter().enumerate() {
        let name = h.trim().to_string();
        let low = name.to_lowercase();
        let mut target = guess_target(&low);
        // these hold one value: a second column would overwrite the first
        if matches!(target, Target::PostedDate | Target::InterestDate | Target::Account | Target::RefAccount | Target::RefAccountBic | Target::Currency | Target::CreditDebit) && p.columns.iter().any(|c| c.target == target) {
            target = Target::None;
        }
        if target == Target::CreditDebit {
            p.debit = guess_debit(rows.iter().skip(1).filter_map(|r| r.get(k)).map(|s| s.trim()));
        }
        p.columns.push(Column { name, target, prefix: String::new() });
        if target == Target::Amount {
            if let Some(v) = sample.and_then(|r| r.get(k)) {
                if v.contains('.') && !v.contains(',') {
                    p.decimal = '.';
                }
            }
        }
        if matches!(target, Target::PostedDate | Target::InterestDate) {
            if let Some(v) = sample.and_then(|r| r.get(k)) {
                p.date_format = guess_date_format(v.trim());
            }
        }
    }
    Some(())
}

/// The text that marks an expense in an Af/Bij column. When the sample holds only income, it follows from that.
fn guess_debit<'a>(values: impl Iterator<Item = &'a str>) -> String {
    let mut income = "";
    for v in values {
        let low = v.to_lowercase();
        for (start, debit) in [("af", "Af"), ("d", "D"), ("-", "-")] {
            if low.starts_with(start) {
                return debit.into();
            }
        }
        for (start, debit) in [("bij", "Af"), ("c", "D"), ("+", "-")] {
            if low.starts_with(start) {
                income = debit;
            }
        }
    }
    income.into()
}

pub fn guess_target(h: &str) -> Target {
    let has = |w: &[&str]| w.iter().any(|x| h.contains(x));
    if has(&["creditdebet", "creditdebit", "debetcredit", "debitcredit", "credit/debet", "debet/credit", "bij/af", "bij af"]) {
        Target::CreditDebit
    } else if has(&["rekeninghouder"]) {
        Target::RefAccountName
    } else if has(&["tegenrekening", "counterparty", "tegenpartij iban", "rekening tegenpartij"]) {
        Target::RefAccount
    } else if has(&["bic"]) {
        Target::RefAccountBic
    } else if has(&["naam", "name", "ten name"]) {
        Target::RefAccountName
    } else if has(&["rentedatum", "valutadatum", "value date"]) {
        Target::InterestDate
    } else if has(&["datum", "date", "boekdatum"]) {
        Target::PostedDate
    } else if has(&["af bij", "af/bij", "debit/credit", "credit/debit"]) {
        Target::CreditDebit
    } else if has(&["bedrag", "amount"]) {
        Target::Amount
    } else if has(&["munt", "valuta", "currency"]) {
        Target::Currency
    } else if has(&["rekening", "iban", "account"]) {
        Target::Account
    } else if has(&["omschrijving", "description", "mededeling"]) {
        Target::Description
    } else if has(&["mutatiesoort", "type", "soort", "betaalwijze"]) {
        Target::BankType
    } else if has(&["code"]) {
        Target::BankCode
    } else if has(&["opmerking", "remark", "notitie"]) {
        Target::Remarks
    } else if has(&["categorie", "category"]) {
        Target::Category
    } else {
        Target::None
    }
}

fn guess_date_format(v: &str) -> String {
    if v.starts_with("#DATE#") {
        return "yyyy-MM-dd".into();
    }
    if v.len() == 8 && v.chars().all(|c| c.is_ascii_digit()) {
        return "yyyyMMdd".into();
    }
    let sep = v.chars().find(|c| !c.is_ascii_digit()).unwrap_or('-');
    let parts: Vec<&str> = v.split(sep).collect();
    if parts.first().is_some_and(|p| p.len() == 4) {
        format!("yyyy{sep}MM{sep}dd")
    } else {
        format!("dd{sep}MM{sep}yyyy")
    }
}

pub fn test_profile(p: &Profile, f: &Path) -> String {
    let rows = match import::load_rows(f, p) {
        Ok(r) => r,
        Err(e) => return format!("Het bestand kan niet gelezen worden: {e}"),
    };
    let Some(start) = import::fits(p, &rows) else {
        let first = rows.get(p.skip_lines).map(|r| r.join(" | ")).unwrap_or_default();
        return format!("Dit formaat past niet bij het bestand.\nEerste regel van het bestand:\n{first}");
    };
    let r = import::parse(p, &rows, start, Some("TEST"));
    let mut out = format!("Het formaat past. {} transacties gelezen, {} fouten.\n", r.transactions.len(), r.errors.len());
    for t in r.transactions.iter().take(5) {
        out.push_str(&format!("{}  {:>12}  {}  {}\n", fmt_date(t.posted_date), fmt_amount(t.amount), t.ref_name, t.description));
    }
    for e in r.errors.iter().take(5) {
        out.push_str(&format!("{e}\n"));
    }
    out
}

/// Is the file in this folder, or in a folder below it?
fn inside(path: &Path, dir: &Path) -> bool {
    matches!((std::fs::canonicalize(path), std::fs::canonicalize(dir)), (Ok(p), Ok(d)) if p.starts_with(&d))
}

/// Copies an imported bank file to the import folder. None: it is already there (in the folder or a
/// folder below it, or the same file was copied before). Another file with that name is never replaced:
/// the copy becomes "name (2).csv".
fn copy_to_import(path: &Path, dir: &Path) -> std::io::Result<Option<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    if inside(path, dir) {
        return Ok(None);
    }
    let data = std::fs::read(path)?;
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut n = 1;
    loop {
        let target = dir.join(if n == 1 { format!("{stem}{ext}") } else { format!("{stem} ({n}){ext}") });
        if !target.exists() {
            std::fs::copy(path, &target)?;
            return Ok(Some(target));
        }
        if target.is_file() && std::fs::read(&target)? == data {
            return Ok(None);
        }
        n += 1;
    }
}

fn archive_file(path: &Path, acc: &Account) -> Result<(), String> {
    let dir = PathBuf::from(&acc.archive_dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let name = if acc.archive_datetime { format!("{}_{}", Local::now().format("%Y%m%d_%H%M%S"), name) } else { name };
    let target = dir.join(name);
    if acc.archive_move {
        if std::fs::rename(path, &target).is_err() {
            std::fs::copy(path, &target).map_err(|e| e.to_string())?;
            std::fs::remove_file(path).map_err(|e| e.to_string())?;
        }
    } else {
        std::fs::copy(path, &target).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn export_csv(app: &mut App) {
    let Some(mut path) = rfd::FileDialog::new().add_filter("CSV", &["csv"]).set_file_name("transacties.csv").save_file() else { return };
    if path.extension().is_none() {
        path.set_extension("csv");
    }
    let cols = crate::table::visible_columns(app);
    let q = |s: &str| if s.contains(';') || s.contains('"') || s.contains('\n') { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() };
    let mut out = String::from("\u{feff}");
    out.push_str(&cols.iter().map(|&c| crate::app::COLS[c]).collect::<Vec<_>>().join(";"));
    out.push('\n');
    for &i in &app.shown {
        let line: Vec<String> = cols
            .iter()
            .map(|&c| if crate::app::CHECK_COLS.contains(&c) { if app.check_value(i, c) { "1".into() } else { "0".into() } } else { q(&app.cell(i, c)) })
            .collect();
        out.push_str(&line.join(";"));
        out.push('\n');
    }
    match std::fs::write(&path, out) {
        Ok(()) => app.info("Exporteren", format!("{} transacties zijn geëxporteerd naar\n{}", app.shown.len(), path.display())),
        Err(e) => app.info("Exporteren", format!("Exporteren is mislukt: {e}")),
    }
}

pub fn check_attachments(app: &mut App) {
    let mut missing = HashSet::new();
    let mut with = 0;
    for t in &app.admin.transactions {
        if !t.attachment.is_empty() {
            with += 1;
            if !attachment_path(&app.admin, &t.attachment).exists() {
                missing.insert(t.id);
            }
        }
    }
    let n = missing.len();
    if n > 0 {
        let mut f = Filter::default();
        f.only_ids = Some(missing);
        app.set_filter(f);
        app.info("Controleren bijlagen", format!("Van de {with} transacties met een bijlage zijn er {n} waarvan het bestand niet gevonden is. Deze transacties worden nu getoond."));
    } else {
        app.info("Controleren bijlagen", format!("Alle {with} bijlagen zijn gevonden."));
    }
}

pub fn add_attachment(app: &mut App) {
    let Some(c) = app.current else {
        app.info("Bijlage", "Selecteer eerst een transactie.");
        return;
    };
    let Some(f) = rfd::FileDialog::new().pick_file() else { return };
    let value = match app.settings.attachment_action {
        0 => f.to_string_lossy().to_string(),
        action => {
            let dir = attachment_dir(&app.admin);
            let _ = std::fs::create_dir_all(&dir);
            let name = f.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let target = dir.join(&name);
            let r = if action == 2 { std::fs::rename(&f, &target).or_else(|_| std::fs::copy(&f, &target).map(|_| ())) } else { std::fs::copy(&f, &target).map(|_| ()) };
            if let Err(e) = r {
                app.info("Bijlage", format!("Het bestand kan niet naar de bijlagenmap gezet worden: {e}"));
                return;
            }
            name
        }
    };
    app.admin.transactions[c].attachment = value;
    let t = app.admin.transactions[c].clone();
    app.edit.load(&t, Some(c));
    app.changed();
}

#[cfg(test)]
mod tests {
    use super::*;

    const KNAB: &str = "Rekeningnummer;Transactiedatum;Valutacode;CreditDebet;Bedrag;Tegenrekeningnummer;Tegenrekeninghouder;Valutadatum;Betaalwijze;Omschrijving;Type betaling;Machtigingsnummer;Incassant ID;Referentie;Boekdatum\nNL00DEMO0000000001;02-01-2026;EUR;Bijschrijvingen;200,00;NL00DEMO0000000002;Voorbeeld;02-01-2026;Overboeking;Test;;;;A1;03-01-2026\nNL00DEMO0000000001;05-01-2026;EUR;Afschrijvingen;2,46;NL00DEMO0000000003;Parkeren;05-01-2026;iDEAL;Test;;;;A2;06-01-2026\n";

    #[test]
    fn knab_2026_expenses_are_negative() {
        let dir = std::env::temp_dir().join(format!("bt2-knab-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("knab.csv");
        std::fs::write(&f, KNAB).unwrap();
        // a format made earlier from a sample, which ignored the column, must not win
        let mut ps = profiles::shipped();
        let mut bad = ps.iter().find(|p| p.name == "Knab" && p.version == "2026-12").unwrap().clone();
        bad.name = "Eigen".into();
        bad.version = "2027-01".into();
        bad.columns[3].target = Target::None;
        assert!(bad.ignores_sign());
        assert!(profiles::shipped().iter().all(|p| !p.ignores_sign()));
        ps.push(bad);
        let (p, rows, start) = import::detect(&f, &ps).unwrap();
        assert_eq!(p.title(), "Knab (2026-12)");
        // also when the shipped format was deleted from the list
        let without: Vec<Profile> = profiles::shipped().into_iter().filter(|p| p.name != "Knab").collect();
        assert!(import::detect(&f, &without).is_none());
        assert_eq!(import::detect_any(&f, &without).unwrap().0.title(), "Knab (2026-12)");
        let check = |p: &Profile, start| {
            let t = import::parse(p, &rows, start, None).transactions;
            assert_eq!(t.iter().map(|t| t.amount).collect::<Vec<_>>(), [200.0, -2.46]);
            assert_eq!((t[1].ref_account.as_str(), t[1].ref_name.as_str(), fmt_date(t[1].posted_date).as_str()), ("NL00DEMO0000000003", "Parkeren", "05/01/2026"));
        };
        check(&p, start);
        // a new format made from this file gets it right by itself
        let mut own = Profile { delimiter: ';', ..Default::default() };
        guess_columns(&mut own, &rows).unwrap();
        assert_eq!(own.debit, "Af");
        check(&own, 1);
        assert_eq!(guess_debit(["C", "C"].into_iter()), "D");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// With an own file: BT2_FILE (administration), BT2_IMPORT (bank file). Only reads.
    #[test]
    #[ignore]
    fn import_of_an_own_file() {
        let a: Admin = serde_json::from_slice(&std::fs::read(std::env::var("BT2_FILE").unwrap()).unwrap()).unwrap();
        let (ps, _) = profiles::load_all(Path::new(&std::env::var("BT2_PROFILES").unwrap()), false);
        let ps: Vec<Profile> = ps.into_iter().chain(profiles::shipped()).collect();
        let (p, rows, start) = import::detect(Path::new(&std::env::var("BT2_IMPORT").unwrap()), &ps).unwrap();
        let r = import::parse(&p, &rows, start, None);
        println!("{} read {} errors {} expenses {}", p.title(), r.transactions.len(), r.errors.len(), r.transactions.iter().filter(|t| t.amount < 0.0).count());
        for mode in 0..3 {
            let have: HashSet<String> = a.transactions.iter().map(|t| import::double_key(t, mode)).collect();
            println!("mode {mode}: doubles {}", r.transactions.iter().filter(|t| have.contains(&import::double_key(t, mode))).count());
        }
    }

    #[test]
    fn short_names_for_formats() {
        assert_eq!(short_name("Knab Transactieoverzicht  betaalrekening  NL00DEMO0000000001 - 2026-01-01"), "Knab Transactieoverzicht");
        assert_eq!(short_name("CSV_O_accounts_20261221"), "CSV O");
        assert_eq!(short_name("NL00DEMO0000000001"), "Nieuw formaat");
    }

    #[test]
    fn copies_a_bank_file_to_the_import_folder() {
        let base = std::env::temp_dir().join(format!("bt2-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (down, imp) = (base.join("Downloads"), base.join("Import"));
        std::fs::create_dir_all(&down).unwrap();
        let f = down.join("bank.csv");
        std::fs::write(&f, "a").unwrap();
        // the folder is made, the original stays
        assert_eq!(copy_to_import(&f, &imp).unwrap(), Some(imp.join("bank.csv")));
        assert!(f.is_file());
        // the same file again: nothing to do; a file in the import folder itself, or below it, too
        assert_eq!(copy_to_import(&f, &imp).unwrap(), None);
        assert_eq!(copy_to_import(&imp.join("bank.csv"), &imp).unwrap(), None);
        std::fs::create_dir_all(imp.join("2025")).unwrap();
        std::fs::write(imp.join("2025/x.csv"), "x").unwrap();
        assert_eq!(copy_to_import(&imp.join("2025/x.csv"), &imp).unwrap(), None);
        // another file with the same name does not replace the first
        std::fs::write(&f, "b").unwrap();
        assert_eq!(copy_to_import(&f, &imp).unwrap(), Some(imp.join("bank (2).csv")));
        assert_eq!(copy_to_import(&f, &imp).unwrap(), None);
        assert_eq!(std::fs::read_to_string(imp.join("bank.csv")).unwrap(), "a");
        assert!(copy_to_import(&down.join("weg.csv"), &imp).is_err());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
