//! The main window: menus, toolbar, Elementenbeheer, Filter, Totalen, the transaction table and Details.
//! Layout follows the original main window (dock panels left, table in the middle, Details below).

use crate::dialogs::Dialogs;
use crate::matching::{Prepared, TextSearch, PERIODS};
use crate::model::*;
use crate::profiles::{self, Profile};
use crate::settings::{self, Settings};
use chrono::{Local, NaiveDate};
use eframe::egui::{self, Color32, Key, KeyboardShortcut, Modifiers, RichText, ViewportCommand};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Column titles, in the same order as in BankTrans.
pub const COLS: [&str; 23] = [
    "Rentedatum",
    "Rekening",
    "Omschrijving",
    "Tegenrekening",
    "Ten name van",
    "Bedrag",
    "Valuta",
    "Type",
    "Categorie",
    "Opmerkingen",
    "Boekingsdatum",
    "Banktype",
    "Bankcode",
    "Overboeking",
    "Rekeningsaldo",
    "Totaalsaldo",
    "Handmatig",
    "Specificatie",
    "Tegenrekening BIC",
    "Bijlage",
    "Laatste import",
    "Extra info",
    "Transactienummer",
];
pub const COL_W: [f32; 23] = [
    80.0, 100.0, 290.0, 100.0, 140.0, 75.0, 42.0, 70.0, 100.0, 100.0, 85.0, 70.0, 70.0, 72.0, 80.0, 80.0, 62.0, 100.0, 100.0, 90.0, 80.0, 100.0, 100.0,
];
/// Columns shown as check boxes.
pub const CHECK_COLS: [usize; 3] = [13, 16, 20];
/// Columns aligned right.
pub const RIGHT_COLS: [usize; 4] = [5, 14, 15, 22];

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Amount colours: in dark mode they are mixed with white so dark blue and red stay readable.
pub fn amount_color(c: [u8; 3], dark: bool) -> Color32 {
    if dark {
        let m = |v: u8| (v as f32 * 0.55 + 255.0 * 0.45) as u8;
        Color32::from_rgb(m(c[0]), m(c[1]), m(c[2]))
    } else {
        rgb(c)
    }
}

impl App {
    pub fn neg(&self) -> Color32 {
        amount_color(self.settings.color_neg, self.settings.dark_mode)
    }
    pub fn pos(&self) -> Color32 {
        amount_color(self.settings.color_pos, self.settings.dark_mode)
    }
}

/// When a restored backup (or old BankTrans file) has no criteria at all, learn them from the
/// categories that were given by hand. Returns the message for the user, or None when nothing was done.
fn learn_if_empty(admin: &mut Admin) -> Option<String> {
    if !crate::learn::has_no_criteria(admin) {
        return None;
    }
    let n = crate::learn::auto_learn(admin);
    if n == 0 {
        return None;
    }
    Some(format!(
        "Deze administratie had nog geen criteria voor automatisch categoriseren. Er zijn er {n} geleerd uit de categorieën die met de hand zijn toegekend \
         (tegenrekeningen en namen die minstens 3 keer en bijna altijd dezelfde categorie kregen). \
         Bekijk of wijzig ze via Bewerken, Categoriseren. Handmatig toegekende categorieën blijven staan."
    ))
}

/// How many recently used administrations the Bestand menu shows.
pub const RECENT_COUNT: usize = 2;

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    New,
    Open,
    OpenPath(PathBuf),
    Save,
    SaveAs,
    Import,
    Backup,
    ImportBackup,
    OpenBackupFolder,
    OpenImportFolder,
    ToggleDark,
    Exit,
    Autocat,
    CatAll,
    CatSelected,
    CatClearSelected,
    AssignCategory(String),
    LearnHistory,
    Migrate,
    Types,
    Accounts,
    Budget,
    Profiles,
    Password,
    ResetInfo,
    Settings,
    Report(u8),
    CheckTransfers,
    Export,
    Swap,
    Merge,
    TitleCase,
    CheckAttachments,
    Transfer,
    /// a shortcut to the program on the desktop
    DesktopShortcut,
    AddAttachment,
    OpenAttachment,
    Help,
    About,
    ZoomIn,
    ZoomOut,
    ResetLayout,
    Find,
    FindNext,
    Edit,
    /// split the transaction with this id over several categories
    SplitTx(u32),
    /// look up the company of this transaction (index) on the internet
    Company(usize),
    Add,
    Copy,
    Delete,
    SelectAll,
    First,
    Prev,
    Next,
    Last,
    Website,
}

#[derive(Clone, Debug)]
pub enum ConfirmKind {
    SaveThen(Act),
    DeleteTransactions(Vec<usize>),
    DeleteCategory(usize),
    DeleteFilter(usize),
    DeleteAccount(String),
}

pub struct Confirm {
    pub text: String,
    pub kind: ConfirmKind,
}

static SCREEN_CENTER: std::sync::Mutex<(f32, f32)> = std::sync::Mutex::new((640.0, 400.0));
static FRAME: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static LAST_SHOWN: std::sync::Mutex<Option<std::collections::HashMap<String, u64>>> = std::sync::Mutex::new(None);

fn set_screen_center(p: egui::Pos2) {
    if let Ok(mut c) = SCREEN_CENTER.lock() {
        *c = (p.x, p.y);
    }
    FRAME.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// A pop-up window that opens in the middle of the program each time it is opened
/// (egui would otherwise put it back where it was last time). While open it can be moved.
pub fn popup<'a>(key: impl Into<String>, w: egui::Window<'a>) -> egui::Window<'a> {
    let now = FRAME.load(std::sync::atomic::Ordering::Relaxed);
    let key = key.into();
    let fresh = match LAST_SHOWN.lock() {
        Ok(mut m) => {
            let m = m.get_or_insert_with(Default::default);
            let last = m.insert(key, now);
            !matches!(last, Some(l) if l + 1 >= now)
        }
        Err(_) => false,
    };
    let w = w.pivot(egui::Align2::CENTER_CENTER).default_pos(screen_center());
    if fresh {
        w.current_pos(screen_center())
    } else {
        w
    }
}

/// The middle of the program window, where pop-up windows open.
pub fn screen_center() -> egui::Pos2 {
    let (x, y) = SCREEN_CENTER.lock().map(|c| *c).unwrap_or((640.0, 400.0));
    egui::pos2(x, y)
}

/// A pop-up window that first opens in the middle of the program (it can still be moved).
pub fn centered(w: egui::Window<'_>) -> egui::Window<'_> {
    w.pivot(egui::Align2::CENTER_CENTER).default_pos(screen_center())
}

#[derive(Clone, Debug)]
pub enum NameAction {
    NewCategory(Option<usize>),
    RenameCategory(usize),
    SaveFilter,
    RenameFilter(usize),
    NewAccount,
    Find,
}

pub struct NamePrompt {
    pub title: String,
    pub label: String,
    pub text: String,
    pub action: NameAction,
}

pub struct PasswordPrompt {
    pub bytes: Vec<u8>,
    pub path: PathBuf,
    pub expected: String,
    pub input: String,
    pub bav: bool,
}

/// The text fields of the filter panel, applied with Toepassen or Enter.
#[derive(Default, Clone)]
pub struct FilterText {
    pub date_from: String,
    pub date_to: String,
    pub amount_from: String,
    pub amount_to: String,
    pub ref_account: String,
    pub text: String,
}

impl FilterText {
    pub fn from(f: &Filter) -> FilterText {
        FilterText {
            date_from: f.date_from.map(fmt_date).unwrap_or_default(),
            date_to: f.date_to.map(fmt_date).unwrap_or_default(),
            amount_from: f.amount_from.map(fmt_amount).unwrap_or_default(),
            amount_to: f.amount_to.map(fmt_amount).unwrap_or_default(),
            ref_account: f.ref_account.clone(),
            text: f.text.clone(),
        }
    }
}

/// The Details panel's edit buffer.
#[derive(Default)]
pub struct EditState {
    pub active: bool,
    pub new: bool,
    pub index: Option<usize>,
    pub t: Transaction,
    pub interest: String,
    pub posted: String,
    pub amount: String,
    pub split_amounts: Vec<String>,
}

impl EditState {
    pub fn load(&mut self, t: &Transaction, index: Option<usize>) {
        self.t = t.clone();
        self.index = index;
        self.interest = if t.interest_date == base_date() { String::new() } else { fmt_date(t.interest_date) };
        self.posted = if t.posted_date == base_date() { String::new() } else { fmt_date(t.posted_date) };
        self.amount = fmt_amount(t.amount);
        self.split_amounts = t.splits.iter().map(|s| fmt_amount(s.amount)).collect();
    }
}

/// Transactions (indexes) being dragged from the table onto a category.
#[derive(Clone)]
pub struct DragRows(pub Vec<usize>);

/// Transactions marked yellow in the table (the month of a clicked outlier), as long as the filter stays.
pub struct Marked {
    pub filter: Filter,
    pub ids: HashSet<u32>,
    /// still to scroll to the first one
    pub scroll: bool,
}

/// The pop-up while saving: "Bezig met opslaan..." is drawn first, then the file is written.
pub enum SaveNote {
    Busy { frames: u8, ask_name: bool },
    Done { path: PathBuf, since: std::time::Instant },
}

pub struct App {
    pub admin: Admin,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub settings: Settings,
    pub shot_mode: bool,
    pub profiles: Vec<Profile>,
    pub profile_dir: PathBuf,
    pub profile_errors: Vec<String>,
    pub filter: Filter,
    pub ftext: FilterText,
    pub ftext_pending: bool,
    pub types: Vec<String>,
    pub balances: HashMap<u32, (f64, f64)>,
    pub shown: Vec<usize>,
    pub shown_amounts: Vec<(f64, bool)>,
    pub selected: HashSet<usize>,
    pub anchor: Option<usize>,
    pub current: Option<usize>,
    pub sort_col: usize,
    pub sort_desc: bool,
    pub needs_refresh: bool,
    pub edit: EditState,
    pub dlg: Dialogs,
    pub pending: Vec<Act>,
    pub message: Option<(String, String)>,
    pub save_note: Option<SaveNote>,
    /// the file and its number of accounts in the previous frame, to notice a new account
    accs_seen: (Option<PathBuf>, usize),
    pub marked: Option<Marked>,
    /// the question before closing is answered: the window may close
    closing: bool,
    pub confirm: Option<Confirm>,
    pub name_prompt: Option<NamePrompt>,
    pub password_prompt: Option<PasswordPrompt>,
    pub status: String,
    pub cat_selected: Option<usize>,
    pub tree_cats: HashSet<usize>,
    pub tree_accs: HashSet<String>,
    pub find_text: String,
    pub scroll_to: Option<usize>,
    pub bottom_tab: u8,
    /// a pending "open the category tree to level n" (level, frames left)
    pub cat_levels: Option<(u8, u8)>,
    pub graph: crate::graph::GraphState,
    pub show_elements: bool,
    pub show_filter: bool,
    pub show_totals: bool,
    pub show_details: bool,
    pub show_toolbar: bool,
    pub title: String,
    shot: Option<PathBuf>,
    frames: u32,
    shot_requested: bool,
    shot_done: Arc<AtomicBool>,
    style_size: f32,
    style_dark: bool,
}

impl App {
    pub fn new(ctx: &egui::Context, start: crate::Start) -> App {
        let shot_mode = start.screenshot.is_some();
        // the first start of this copy: no settings.json of its own yet
        let first_run = !shot_mode && !settings::path().is_file();
        let mut settings = if shot_mode { Settings::default() } else { settings::load() };
        if start.dark {
            settings.dark_mode = true;
        }
        let profile_dir = profiles::folder();
        let (profiles, profile_errors) = if shot_mode { (profiles::shipped(), Vec::new()) } else { profiles::load_all(&profile_dir, true) };
        ctx.set_theme(egui::Theme::Light);
        let mut app = App {
            admin: Admin::new_default(),
            path: None,
            dirty: false,
            sort_desc: settings.sort_desc,
            settings,
            shot_mode,
            profiles,
            profile_dir,
            profile_errors,
            filter: Filter::default(),
            ftext: FilterText::default(),
            ftext_pending: false,
            types: Vec::new(),
            balances: HashMap::new(),
            shown: Vec::new(),
            shown_amounts: Vec::new(),
            selected: HashSet::new(),
            anchor: None,
            current: None,
            sort_col: 0,
            needs_refresh: true,
            edit: EditState::default(),
            dlg: Dialogs::default(),
            pending: Vec::new(),
            message: None,
            save_note: None,
            accs_seen: (None, 0),
            marked: None,
            closing: false,
            confirm: None,
            name_prompt: None,
            password_prompt: None,
            status: String::new(),
            cat_selected: None,
            tree_cats: HashSet::new(),
            tree_accs: HashSet::new(),
            find_text: String::new(),
            scroll_to: None,
            bottom_tab: 0,
            // the category tree opens to the 3rd level at the start
            cat_levels: Some((3, 4)),
            graph: Default::default(),
            show_elements: true,
            show_filter: true,
            show_totals: true,
            show_details: true,
            show_toolbar: true,
            title: String::new(),
            shot: start.screenshot,
            frames: 0,
            shot_requested: false,
            shot_done: Arc::new(AtomicBool::new(false)),
            style_size: 0.0,
            style_dark: false,
        };
        app.filter.transfer = match app.settings.transfer_filter {
            1 => Tri::Only,
            2 => Tri::Exclude,
            _ => Tri::Any,
        };
        if start.show_profiles {
            app.pending.push(Act::Profiles);
        }
        if start.show_period {
            app.pending.push(Act::Report(11));
        }
        if start.show_settings {
            app.pending.push(Act::Settings);
        }
        for w in &start.windows {
            match w.to_lowercase().as_str() {
                "categoriseren" => app.pending.push(Act::Autocat),
                "rekeningen" => app.pending.push(Act::Accounts),
                "jaarsaldi" => app.pending.push(Act::Accounts),

                "formaat-naam" => {
                    let mut d = std::mem::take(&mut app.dlg);
                    d.profiles.demo_name(&app);
                    app.dlg = d;
                }
                "import-resultaat" => app.dlg.import = crate::dialogs::ImportJob::demo(),
                "instellingen-import" => app.dlg.settings_import_tab(),
                "transactietypes" => app.pending.push(Act::Types),
                "leren" => app.pending.push(Act::LearnHistory),
                "overnemen" => app.pending.push(Act::Migrate),
                "overzicht" => app.pending.push(Act::Report(0)),
                "overzicht-voorbeeld" => app.pending.push(Act::Report(10)),
                "inkomsten" => app.pending.push(Act::Report(3)),
                "dashboard" => app.pending.push(Act::Report(2)),
                "totalen" => app.pending.push(Act::Report(1)),
                "niveau3" => app.cat_levels = Some((3, 4)),
                "inkomsten-afdruk" => app.pending.push(Act::Report(12)),
                // apply a column header command at the start (for screenshots)
                "kolommen-passen" => ctx.data_mut(|d| { d.insert_temp(egui::Id::new("col_cmd"), 1u8); }),
                "kolommen-optimaal" => ctx.data_mut(|d| { d.insert_temp(egui::Id::new("col_cmd"), 2u8); }),
                _ => {}
            }
        }
        if !app.shot_mode {
            let _ = std::fs::create_dir_all(app.admin_dir());
        }
        if app.shot_mode {
            app.load_demo();
            for w in &start.windows {
                match w.to_lowercase().as_str() {
                    "bedrijf" => app.dlg.company.demo(),
                    "snelkoppeling" => app.dlg.shortcut.open = true,
                    "afsluiten" => app.pending.push(Act::Exit),
                    "opgeslagen" => app.save_note = Some(SaveNote::Done { path: PathBuf::from("Administraties").join("Voorbeeld.bt2"), since: std::time::Instant::now() }),
                    "uitschieters" => {
                        app.pending.push(Act::Report(1));
                        app.dlg.report.per_period.screen.outliers = true;
                        app.dlg.report.per_period.screen.to_mark = true;
                    }
                    // Totalen per periode with a category selected in the tree
                    "totalen-keuze" => {
                        app.pending.push(Act::Report(1));
                        app.dlg.report.per_period.screen.select("Wonen");
                    }
                    // the main window after a click on an outlier
                    "uitschieter-klik" => {
                        app.refresh();
                        let mut s = std::mem::take(&mut app.dlg.report.per_period.screen);
                        s.jump(&mut app, CatFilter::One("Huishouden".into()), (2025, 5), false);
                        app.dlg.report.per_period.screen = s;
                    }
                    _ => {}
                }
            }
            // check of a real import: the file in BT2_IMPORT, and with "-annuleren" cancelled again
            for (key, cancel) in [("import-proef", false), ("import-proef-annuleren", true)] {
                if start.windows.iter().any(|w| w.eq_ignore_ascii_case(key)) {
                    if let Some(f) = std::env::var_os("BT2_IMPORT") {
                        let mut d = std::mem::take(&mut app.dlg);
                        d.import_files(&mut app, vec![PathBuf::from(f)]);
                        if cancel {
                            d.import_cancel(&mut app);
                        }
                        app.dlg = d;
                    }
                }
            }
            if start.windows.iter().any(|w| w.eq_ignore_ascii_case("oude-boom")) {
                // demo: an administration from the old program, with its Rekeningen folder in the categories
                app.admin.categories.truncate(1);
                let _ = app.admin.add_category(None, "Rekeningen");
                let c = app.admin.categories.len() - 1;
                let _ = app.admin.add_category(Some(c), "NL00DEMO0000000001");
                let _ = app.admin.add_category(None, "Filters");
                app.admin.accounts.push(Account::new("NL00DEMO0000000003"));
            }
            if start.windows.iter().any(|w| w.eq_ignore_ascii_case("splitsen")) {
                // demo: the split window for a supermarket payment, partly filled in
                if let Some(t) = app.admin.transactions.iter().find(|t| t.amount < -60.0 && t.amount > -100.0) {
                    app.pending.push(Act::SplitTx(t.id));
                }
            }
            if start.windows.iter().any(|w| w.eq_ignore_ascii_case("jaarsaldi")) {
                // demo: an official year-end balance 25,00 above BankTrans2's
                if let Some(num) = app.admin.accounts.first().map(|a| a.number.clone()) {
                    let b = crate::year_end::balance_without_correction(&app.admin, &num, 2024);
                    app.admin.accounts[0].year_ends.insert(2024, round2(b + 25.0));
                    crate::year_end::apply(&mut app.admin, &num);
                    app.needs_refresh = true;
                }
            }
        } else if let Some(p) = start.open {
            app.open_path(&p);
        } else if app.settings.auto_open && !app.settings.file_name.is_empty() && Path::new(&app.settings.file_name).exists() {
            let p = PathBuf::from(app.settings.file_name.clone());
            app.open_path(&p);
        }
        if !app.profile_errors.is_empty() {
            app.message = Some(("Importformaten".into(), format!("Niet alle importformaten konden worden gelezen:\n{}", app.profile_errors.join("\n"))));
        }
        if first_run {
            // offer to take everything over from a previous copy (only shown when one is found)
            app.dlg.migrate.open(true);
            // and then a shortcut on the desktop
            app.dlg.shortcut.open = cfg!(windows);
        }
        if !app.shot_mode {
            crate::migrate::register();
        }
        app
    }

    /// Made-up demo data (assets/demo.csv), used for the screenshot.
    fn load_demo(&mut self) {
        self.admin = demo_admin();
        self.needs_refresh = true;
    }

    // ---------------- data ----------------

    pub fn refresh(&mut self) {
        self.needs_refresh = false;
        self.types = self.admin.transactions.iter().map(|t| self.admin.type_of(t)).collect();
        self.balances = self.admin.balances();
        let today = Local::now().date_naive();
        let mut shown = Vec::new();
        {
            let prepared = Prepared::new(&self.filter, &self.admin, self.settings.filter_posted, today);
            for (i, t) in self.admin.transactions.iter().enumerate() {
                if prepared.matches(t, &self.admin, &self.types[i]) {
                    shown.push(i);
                }
            }
        }
        self.shown = shown;
        self.sort();
        let prepared = Prepared::new(&self.filter, &self.admin, self.settings.filter_posted, today);
        self.shown_amounts = self.shown.iter().map(|&i| prepared.shown_amount(&self.admin.transactions[i])).collect();
        let n = self.admin.transactions.len();
        self.selected.retain(|&i| i < n);
        if self.current.is_some_and(|c| c >= n) {
            self.current = None;
        }
        // another filter: the yellow marks have done their work
        if self.marked.as_ref().is_some_and(|m| m.filter != self.filter) {
            self.marked = None;
            self.status.clear();
        }
        if let Some(m) = self.marked.as_mut().filter(|m| m.scroll) {
            m.scroll = false;
            self.scroll_to = self.shown.iter().position(|&i| m.ids.contains(&self.admin.transactions[i].id));
        }
    }

    pub fn sort(&mut self) {
        let col = self.sort_col;
        let desc = self.sort_desc;
        let mut v = std::mem::take(&mut self.shown);
        v.sort_by(|&a, &b| {
            let o = self.cmp_col(a, b, col).then_with(|| {
                let (x, y) = (&self.admin.transactions[a], &self.admin.transactions[b]);
                x.interest_date.cmp(&y.interest_date).then(x.id.cmp(&y.id))
            });
            if desc { o.reverse() } else { o }
        });
        self.shown = v;
    }

    fn cmp_col(&self, a: usize, b: usize, col: usize) -> std::cmp::Ordering {
        let (x, y) = (&self.admin.transactions[a], &self.admin.transactions[b]);
        let f = |v: f64, w: f64| v.partial_cmp(&w).unwrap_or(std::cmp::Ordering::Equal);
        match col {
            0 => x.interest_date.cmp(&y.interest_date),
            10 => x.posted_date.cmp(&y.posted_date),
            5 => f(x.amount, y.amount),
            13 => x.transfer.cmp(&y.transfer),
            16 => x.manual.cmp(&y.manual),
            20 => x.last_import.cmp(&y.last_import),
            14 => f(self.balances.get(&x.id).map(|b| b.0).unwrap_or(0.0), self.balances.get(&y.id).map(|b| b.0).unwrap_or(0.0)),
            15 => f(self.balances.get(&x.id).map(|b| b.1).unwrap_or(0.0), self.balances.get(&y.id).map(|b| b.1).unwrap_or(0.0)),
            22 => x.id.cmp(&y.id),
            _ => self.cell(a, col).to_lowercase().cmp(&self.cell(b, col).to_lowercase()),
        }
    }

    /// The Specificatie column: the first filled field in the account's chosen order.
    pub fn spec_text(&self, t: &Transaction) -> String {
        let order = self.admin.accounts.iter().find(|a| a.number == t.account).map(|a| a.spec.clone()).unwrap_or_else(|| vec![0, 2, 1]);
        for k in order {
            let v = match k {
                0 => &t.description,
                1 => &t.remarks,
                _ => &t.ref_name,
            };
            if !v.trim().is_empty() {
                return v.clone();
            }
        }
        String::new()
    }

    /// Text of one cell. `i` is the index in the transaction list.
    pub fn cell(&self, i: usize, col: usize) -> String {
        let t = &self.admin.transactions[i];
        let af = self.settings.account_format;
        let date = |d: NaiveDate| if d == base_date() { String::new() } else { fmt_date(d) };
        match col {
            0 => date(t.interest_date),
            1 => fmt_account(&t.account, af),
            2 => t.description.clone(),
            3 => fmt_account(&t.ref_account, af),
            4 => t.ref_name.clone(),
            5 => fmt_amount(t.amount),
            6 => t.currency.clone(),
            7 => self.types.get(i).cloned().unwrap_or_default(),
            8 => t.category_text(),
            9 => t.remarks.clone(),
            10 => date(t.posted_date),
            11 => t.bank_type.clone(),
            12 => t.bank_code.clone(),
            14 => self.balances.get(&t.id).map(|b| fmt_amount(b.0)).unwrap_or_default(),
            15 => self.balances.get(&t.id).map(|b| fmt_amount(b.1)).unwrap_or_default(),
            17 => self.spec_text(t),
            18 => t.ref_bic.clone(),
            19 => t.attachment.clone(),
            21 => t.splits.iter().filter(|s| !s.remarks.is_empty() && s.remarks != SPLIT_REST).map(|s| s.remarks.clone()).collect::<Vec<_>>().join("; "),
            22 => t.id.to_string(),
            _ => String::new(),
        }
    }

    pub fn check_value(&self, i: usize, col: usize) -> bool {
        let t = &self.admin.transactions[i];
        match col {
            13 => t.transfer,
            16 => t.manual,
            20 => t.last_import,
            _ => false,
        }
    }

    pub fn changed(&mut self) {
        self.dirty = true;
        self.needs_refresh = true;
    }

    pub fn info(&mut self, title: &str, text: impl Into<String>) {
        self.message = Some((title.to_string(), text.into()));
    }

    pub fn selection_sorted(&self) -> Vec<usize> {
        let mut v: Vec<usize> = self.shown.iter().copied().filter(|i| self.selected.contains(i)).collect();
        if v.is_empty() {
            if let Some(c) = self.current {
                v.push(c);
            }
        }
        v
    }

    pub fn select_only(&mut self, i: usize) {
        self.selected.clear();
        self.selected.insert(i);
        self.current = Some(i);
        self.anchor = self.shown.iter().position(|&x| x == i);
        self.scroll_to = self.anchor;
        if !self.edit.active {
            let t = self.admin.transactions[i].clone();
            self.edit.load(&t, Some(i));
        }
    }

    pub fn apply_filter_text(&mut self) {
        let ft = self.ftext.clone();
        self.filter.date_from = parse_date_nl(&ft.date_from);
        self.filter.date_to = parse_date_nl(&ft.date_to);
        self.filter.amount_from = parse_amount_nl(&ft.amount_from);
        self.filter.amount_to = parse_amount_nl(&ft.amount_to);
        self.filter.ref_account = ft.ref_account.trim().to_string();
        self.filter.text = ft.text.trim().to_string();
        if self.filter.date_from.is_some() || self.filter.date_to.is_some() {
            self.filter.period = 0;
        }
        self.ftext_pending = false;
        self.needs_refresh = true;
    }

    pub fn set_filter(&mut self, f: Filter) {
        self.filter = f;
        self.ftext = FilterText::from(&self.filter);
        self.ftext_pending = false;
        self.needs_refresh = true;
    }

    pub fn clear_filter(&mut self) {
        let mut f = Filter::default();
        f.transfer = match self.settings.transfer_filter {
            1 => Tri::Only,
            2 => Tri::Exclude,
            _ => Tri::Any,
        };
        self.tree_cats.clear();
        self.tree_accs.clear();
        self.set_filter(f);
    }

    // ---------------- files ----------------

    pub fn file_label(&self) -> String {
        self.path.as_ref().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Naamloos".into())
    }

    /// Where the open and save dialogs for administrations start: the data folder set in the
    /// settings, otherwise the Administraties folder.
    pub fn admin_dir(&self) -> PathBuf {
        if !self.settings.data_dir.is_empty() {
            PathBuf::from(&self.settings.data_dir)
        } else {
            settings::default_admin_dir()
        }
    }

    pub fn data_dir(&self) -> PathBuf {
        if !self.settings.data_dir.is_empty() {
            PathBuf::from(&self.settings.data_dir)
        } else {
            settings::default_data_dir()
        }
    }

    /// The recent administrations; the current one from older settings counts too.
    pub fn recent_list(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = self.settings.recent_files.iter().map(PathBuf::from).collect();
        if out.is_empty() && !self.settings.file_name.is_empty() && !self.shot_mode {
            out.push(PathBuf::from(&self.settings.file_name));
        }
        out.truncate(RECENT_COUNT);
        out
    }

    pub fn open_path(&mut self, path: &Path) {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                self.info("Openen", format!("'{}' kan niet gelezen worden: {e}", path.display()));
                return;
            }
        };
        let is_bav = bytes.len() >= 4 && u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) == crate::bav::MAGIC;
        let expected = if is_bav {
            crate::bav::peek_password(&bytes).unwrap_or_default()
        } else {
            match serde_json::from_slice::<Admin>(&bytes) {
                Ok(a) => a.password.clone(),
                Err(_) => {
                    let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    self.info("Openen", format!("'{name}' is geen BankTrans bestand."));
                    return;
                }
            }
        };
        if !expected.is_empty() {
            self.password_prompt = Some(PasswordPrompt { bytes, path: path.to_path_buf(), expected, input: String::new(), bav: is_bav });
            return;
        }
        self.finish_open(&bytes, path, is_bav);
    }

    /// Keep the last 2 used administrations for the Bestand menu.
    pub fn remember_recent(&mut self, path: &Path) {
        if self.shot_mode {
            return;
        }
        let p = path.to_string_lossy().to_string();
        let r = &mut self.settings.recent_files;
        r.retain(|x| !x.eq_ignore_ascii_case(&p));
        r.insert(0, p);
        r.truncate(RECENT_COUNT);
        settings::save(&self.settings);
    }

    fn finish_open(&mut self, bytes: &[u8], path: &Path, is_bav: bool) {
        if is_bav {
            match crate::bav::load(bytes) {
                Ok(mut l) => {
                    let learned = learn_if_empty(&mut l.admin);
                    let target = path.with_extension("bt2");
                    self.set_admin(l.admin, Some(target.clone()));
                    self.remember_recent(path);
                    self.dirty = true;
                    let mut text = format!(
                        "Het bestand van BankTrans {} is ingelezen.\nBij opslaan wordt het bewaard als '{}' (het oude bestand blijft ongewijzigd).",
                        l.version,
                        target.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
                    );
                    if let Some(t) = learned {
                        text.push_str("\n\n");
                        text.push_str(&t);
                    }
                    if !l.warnings.is_empty() {
                        text.push_str("\n\nLet op:\n");
                        text.push_str(&l.warnings.join("\n"));
                    }
                    self.info("Openen", text);
                }
                Err(e) => self.info("Openen", e),
            }
        } else {
            match serde_json::from_slice::<Admin>(bytes) {
                Ok(mut a) => {
                    let is_backup = path.extension().map(|e| e.eq_ignore_ascii_case("bac")).unwrap_or(false);
                    let learned = if is_backup { learn_if_empty(&mut a) } else { None };
                    self.set_admin(a, Some(path.to_path_buf()));
                    self.remember_recent(path);
                    self.status = "Gegevens zijn ingelezen".into();
                    if let Some(t) = learned {
                        self.dirty = true;
                        self.info("Backup inlezen", t);
                    }
                }
                Err(e) => self.info("Openen", format!("Het bestand kan niet gelezen worden: {e}")),
            }
        }
    }

    pub fn set_admin(&mut self, mut a: Admin, path: Option<PathBuf>) {
        a.ensure_accounts();
        if a.next_id == 0 {
            a.alloc_id();
            a.next_id -= 1;
        }
        let f = a.last_filter.clone();
        self.admin = a;
        self.path = path;
        self.dirty = false;
        self.selected.clear();
        self.current = None;
        self.edit = EditState::default();
        self.cat_selected = None;
        self.clear_filter();
        if let Some(f) = f {
            self.set_filter(f);
        }
        if let Some(p) = &self.path {
            if !self.shot_mode {
                self.settings.file_name = p.to_string_lossy().to_string();
                settings::save(&self.settings);
            }
        }
        self.needs_refresh = true;
    }

    /// Annuleren after an import: everything back as it was before.
    pub fn undo_import(&mut self, admin: Admin, filter: Filter, dirty: bool) {
        self.admin = admin;
        self.selected.clear();
        self.current = None;
        self.edit = EditState::default();
        self.cat_selected = None;
        self.set_filter(filter);
        self.dirty = dirty;
        self.status = "De import is geannuleerd".into();
    }

    pub fn save_to(&mut self, path: &Path) -> bool {
        self.admin.last_filter = Some(self.filter.clone());
        let data = match serde_json::to_vec(&self.admin) {
            Ok(d) => d,
            Err(e) => {
                self.info("Opslaan", e.to_string());
                return false;
            }
        };
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        // write to a temporary file first, so a failure never destroys the old file
        let tmp = path.with_extension("bt2.tmp");
        if let Err(e) = std::fs::write(&tmp, &data).and_then(|_| std::fs::rename(&tmp, path)) {
            self.info("Opslaan", format!("Opslaan is mislukt: {e}"));
            return false;
        }
        self.path = Some(path.to_path_buf());
        self.dirty = false;
        self.status = "Gegevens zijn opgeslagen".into();
        self.remember_recent(path);
        if !self.shot_mode {
            self.settings.file_name = path.to_string_lossy().to_string();
            settings::save(&self.settings);
        }
        true
    }

    pub fn save(&mut self) -> bool {
        match self.path.clone() {
            Some(p) if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("bt2")) => self.save_to(&p),
            _ => self.save_as(),
        }
    }

    pub fn save_as(&mut self) -> bool {
        let mut d = rfd::FileDialog::new().add_filter("BankTrans2 administratie", &["bt2"]).set_directory(self.admin_dir());
        if let Some(p) = &self.path {
            if let Some(n) = p.file_name() {
                d = d.set_file_name(n.to_string_lossy().to_string());
            }
        }
        match d.save_file() {
            Some(mut p) => {
                if p.extension().is_none() {
                    p.set_extension("bt2");
                }
                self.save_to(&p)
            }
            None => false,
        }
    }

    pub fn backup_dir(&self) -> PathBuf {
        if self.admin.backup_dir.is_empty() {
            settings::default_backup_dir()
        } else {
            PathBuf::from(&self.admin.backup_dir)
        }
    }

    fn backup(&mut self) {
        let dir = self.backup_dir();
        let stem = self.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Naamloos".into());
        let name = format!("{}_{}.bac", stem, Local::now().format("%Y%m%d_%H%M%S"));
        let _ = std::fs::create_dir_all(&dir);
        let target = dir.join(name);
        match serde_json::to_vec(&self.admin).map_err(|e| e.to_string()).and_then(|d| std::fs::write(&target, d).map_err(|e| e.to_string())) {
            Ok(()) => {
                // a backup can only be read, never changed (help, chapter Backup)
                if let Ok(meta) = std::fs::metadata(&target) {
                    let mut perm = meta.permissions();
                    perm.set_readonly(true);
                    let _ = std::fs::set_permissions(&target, perm);
                }
                self.info("Backup", format!("De backup is gemaakt:\n{}", target.display()));
            }
            Err(e) => self.info("Backup", format!("De backup is mislukt: {e}")),
        }
    }

    /// Ask to save first when there are changes; returns true when the action may go on now.
    fn guard(&mut self, then: Act) -> bool {
        if self.dirty && !self.shot_mode {
            self.confirm = Some(Confirm { text: "De administratie is gewijzigd. Wilt u de wijzigingen opslaan?".into(), kind: ConfirmKind::SaveThen(then) });
            false
        } else {
            true
        }
    }

    // ---------------- actions ----------------

    pub fn handle(&mut self, act: Act, ctx: &egui::Context) {
        match act {
            Act::New => {
                if self.guard(Act::New) {
                    self.set_admin(Admin::new_default(), None);
                }
            }
            Act::Open => {
                if self.guard(Act::Open) {
                    if let Some(p) = rfd::FileDialog::new()
                        .add_filter("BankTrans administratie", &["bt2", "bav", "bac"])
                        .add_filter("Alle bestanden", &["*"])
                        .set_directory(self.admin_dir())
                        .pick_file()
                    {
                        self.open_path(&p);
                    }
                }
            }
            Act::OpenPath(p) => {
                if self.guard(Act::OpenPath(p.clone())) {
                    self.open_path(&p);
                }
            }
            Act::Save => self.save_note = Some(SaveNote::Busy { frames: 0, ask_name: false }),
            Act::SaveAs => self.save_note = Some(SaveNote::Busy { frames: 0, ask_name: true }),
            Act::Company(i) => {
                if let Some(t) = self.admin.transactions.get(i) {
                    let raw = if t.ref_name.trim().is_empty() { t.description.clone() } else { t.ref_name.clone() };
                    let description = t.description.clone();
                    self.dlg.company.open(&raw, &description, ctx);
                }
            }
            Act::Backup => self.backup(),
            Act::ImportBackup => {
                if self.guard(Act::ImportBackup) {
                    let dir = self.backup_dir();
                    let _ = std::fs::create_dir_all(&dir);
                    if let Some(p) = rfd::FileDialog::new()
                        .add_filter("Backup", &["bac"])
                        .add_filter("Alle bestanden", &["*"])
                        .set_directory(dir)
                        .pick_file()
                    {
                        self.open_path(&p);
                        if self.path.as_deref() == Some(p.as_path()) {
                            self.status = "Backup is ingelezen; bij opslaan wordt om een nieuwe naam gevraagd".into();
                        }
                    }
                }
            }
            Act::OpenBackupFolder => {
                let dir = self.backup_dir();
                let _ = std::fs::create_dir_all(&dir);
                open_with_system(&dir);
            }
            Act::OpenImportFolder => {
                let dir = crate::dialogs::import_dir(&self.admin);
                let _ = std::fs::create_dir_all(&dir);
                open_with_system(&dir);
            }
            Act::ToggleDark => {
                self.settings.dark_mode = !self.settings.dark_mode;
                self.style_size = 0.0;
                if !self.shot_mode {
                    settings::save(&self.settings);
                }
            }
            Act::Exit => {
                // closing always asks, also when nothing changed; an empty new administration does not
                let empty = !self.dirty && self.path.is_none() && self.admin.transactions.is_empty();
                if self.closing || empty {
                    self.closing = true;
                    self.dirty = false;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                } else {
                    let first = if self.dirty { "De administratie is gewijzigd." } else { "Het programma wordt afgesloten." };
                    let file = self.path.as_ref().map(|p| format!("\n\nBestand: {}", p.to_string_lossy())).unwrap_or_default();
                    self.confirm = Some(Confirm { text: format!("{first} Wilt u opslaan?{file}"), kind: ConfirmKind::SaveThen(Act::Exit) });
                }
            }
            Act::CatAll => {
                let all: Vec<usize> = (0..self.admin.transactions.len()).collect();
                let n = crate::matching::auto_categorise(&mut self.admin, &all);
                self.changed();
                self.info("Categoriseren", format!("Er zijn {n} transacties gewijzigd."));
            }
            Act::CatSelected => {
                let sel = self.selection_sorted();
                let n = crate::matching::auto_categorise(&mut self.admin, &sel);
                self.changed();
                self.info("Categoriseren", format!("Er zijn {n} transacties gewijzigd."));
            }
            Act::CatClearSelected => {
                for i in self.selection_sorted() {
                    self.admin.transactions[i].clear_category();
                }
                self.changed();
            }
            Act::AssignCategory(name) => {
                let rows = self.selection_sorted();
                for &i in &rows {
                    let t = &mut self.admin.transactions[i];
                    t.set_category(&name);
                    t.manual = !name.is_empty();
                }
                self.changed();
                let mut d = std::mem::take(&mut self.dlg);
                d.learn.offer(self, &rows, &name);
                self.dlg = d;
                if let Some(c) = self.current {
                    if !self.edit.active {
                        let t = self.admin.transactions[c].clone();
                        self.edit.load(&t, Some(c));
                    }
                }
            }
            Act::ResetInfo => {
                self.settings.hide_info.clear();
                settings::save(&self.settings);
                self.info("Herstel meldingen", "Alle meldingen worden weer getoond.");
            }
            Act::CheckTransfers => {
                let n = crate::matching::check_transfers(&mut self.admin, self.settings.transfer_days);
                self.changed();
                self.info("Controleer overboekingen", format!("Er zijn {n} transacties als overboeking gemarkeerd."));
            }
            Act::TitleCase => {
                for i in self.selection_sorted() {
                    let t = &mut self.admin.transactions[i];
                    t.description = title_case(&t.description);
                    t.ref_name = title_case(&t.ref_name);
                    t.remarks = title_case(&t.remarks);
                }
                self.changed();
            }
            Act::ZoomIn => {
                self.settings.font_size = (self.settings.font_size + 1.0).min(24.0);
            }
            Act::ZoomOut => {
                self.settings.font_size = (self.settings.font_size - 1.0).max(9.0);
            }
            Act::ResetLayout => {
                self.show_elements = true;
                self.show_filter = true;
                self.show_totals = true;
                self.show_details = true;
                self.show_toolbar = true;
                let d = Settings::default();
                self.settings.column_order = d.column_order;
                self.settings.hidden_columns = d.hidden_columns;
                self.settings.column_widths.clear();
            }
            Act::Find => {
                self.name_prompt = Some(NamePrompt { title: "Zoeken".into(), label: "Zoek naar:".into(), text: self.find_text.clone(), action: NameAction::Find });
            }
            Act::FindNext => self.find_next(),
            Act::Edit => {
                if let Some(c) = self.current {
                    let t = self.admin.transactions[c].clone();
                    self.edit.load(&t, Some(c));
                    self.edit.active = true;
                    self.edit.new = false;
                    self.show_details = true;
                    self.bottom_tab = 0;
                }
            }
            Act::Add => {
                let mut t = Transaction::default();
                let today = Local::now().date_naive();
                t.interest_date = today;
                t.posted_date = today;
                if let Some(c) = self.current {
                    t.account = self.admin.transactions[c].account.clone();
                } else if let Some(a) = self.admin.accounts.first() {
                    t.account = a.number.clone();
                }
                self.edit.load(&t, None);
                self.edit.active = true;
                self.edit.new = true;
                self.show_details = true;
                self.bottom_tab = 0;
            }
            Act::Copy => {
                if let Some(c) = self.current {
                    let mut t = self.admin.transactions[c].clone();
                    t.id = 0;
                    t.last_import = false;
                    self.edit.load(&t, None);
                    self.edit.active = true;
                    self.edit.new = true;
                    self.show_details = true;
                    self.bottom_tab = 0;
                }
            }
            Act::Delete => {
                let sel = self.selection_sorted();
                if !sel.is_empty() {
                    self.confirm = Some(Confirm {
                        text: if sel.len() == 1 { "Wilt u de geselecteerde transactie verwijderen?".into() } else { format!("Wilt u de {} geselecteerde transacties verwijderen?", sel.len()) },
                        kind: ConfirmKind::DeleteTransactions(sel),
                    });
                }
            }
            Act::SelectAll => {
                self.selected = self.shown.iter().copied().collect();
            }
            Act::First | Act::Prev | Act::Next | Act::Last => {
                if self.shown.is_empty() {
                    return;
                }
                let pos = self.current.and_then(|c| self.shown.iter().position(|&x| x == c));
                let last = self.shown.len() - 1;
                let np = match act {
                    Act::First => 0,
                    Act::Last => last,
                    Act::Prev => pos.map(|p| p.saturating_sub(1)).unwrap_or(0),
                    _ => pos.map(|p| (p + 1).min(last)).unwrap_or(0),
                };
                if !self.edit.active {
                    self.select_only(self.shown[np]);
                }
            }
            Act::OpenAttachment => {
                if let Some(c) = self.current {
                    let a = self.admin.transactions[c].attachment.clone();
                    if !a.is_empty() {
                        let p = crate::dialogs::attachment_path(&self.admin, &a);
                        open_with_system(&p);
                    }
                }
            }
            Act::Website => {
                if let Some(c) = self.current {
                    let acc = self.admin.transactions[c].account.clone();
                    let site = self.admin.accounts.iter().find(|a| a.number == acc).map(|a| a.website.clone()).unwrap_or_default();
                    if site.is_empty() {
                        self.info("Website", "Er is voor deze rekening geen website ingesteld (Bewerken, Rekeningen).");
                    } else {
                        open_with_system(Path::new(&site));
                    }
                }
            }
            other => {
                let mut d = std::mem::take(&mut self.dlg);
                d.handle(other, self);
                self.dlg = d;
            }
        }
    }

    fn find_next(&mut self) {
        if self.find_text.trim().is_empty() || self.shown.is_empty() {
            return;
        }
        let s = TextSearch::new(&self.find_text);
        let start = self.current.and_then(|c| self.shown.iter().position(|&x| x == c)).map(|p| p + 1).unwrap_or(0);
        let n = self.shown.len();
        for k in 0..n {
            let pos = (start + k) % n;
            let i = self.shown[pos];
            let hit = [2usize, 3, 4, 8, 9, 11, 12, 18].iter().any(|&c| s.matches(&self.cell(i, c))) || s.matches(&self.cell(i, 5));
            if hit {
                self.select_only(i);
                return;
            }
        }
        self.status = format!("'{}' is niet gevonden", self.find_text);
    }

    pub fn ask_new_account(&mut self) {
        self.name_prompt = Some(NamePrompt { title: "Nieuwe rekening".into(), label: "Rekeningnummer:".into(), text: String::new(), action: NameAction::NewAccount });
    }

    /// Asks before deleting an account; its transactions go too, else the account would come back.
    pub fn ask_delete_account(&mut self, num: &str) {
        let n = self.admin.transactions.iter().filter(|t| t.account == num).count();
        let shown = fmt_account(num, self.settings.account_format);
        let text = if n == 0 {
            format!("Wilt u rekening {shown} verwijderen?")
        } else {
            format!("Rekening {shown} heeft {n} transacties. Deze worden ook verwijderd.\n\nWilt u de rekening en de transacties verwijderen?")
        };
        self.confirm = Some(Confirm { text, kind: ConfirmKind::DeleteAccount(num.to_string()) });
    }

    pub fn delete_account(&mut self, num: &str) {
        let list: Vec<usize> = (0..self.admin.transactions.len()).filter(|&i| self.admin.transactions[i].account == num).collect();
        if !list.is_empty() {
            self.delete_transactions(list);
        }
        self.admin.accounts.retain(|a| a.number != num);
        if self.filter.account == AccFilter::One(num.to_string()) {
            self.filter.account = AccFilter::None;
        }
        self.tree_accs.remove(num);
        self.filter.tree_accounts.retain(|a| a != num);
        let mut d = std::mem::take(&mut self.dlg);
        d.accounts.select(self, 0);
        self.dlg = d;
        self.changed();
    }

    pub fn delete_transactions(&mut self, mut list: Vec<usize>) {
        list.sort_unstable();
        list.dedup();
        for i in list.into_iter().rev() {
            if i < self.admin.transactions.len() {
                self.admin.transactions.remove(i);
            }
        }
        self.selected.clear();
        self.current = None;
        self.edit = EditState::default();
        self.changed();
    }

    // ---------------- drawing ----------------

    fn apply_style(&mut self, ctx: &egui::Context) {
        if (self.style_size - self.settings.font_size).abs() < 0.01 && self.style_dark == self.settings.dark_mode {
            return;
        }
        self.style_dark = self.settings.dark_mode;
        self.style_size = self.settings.font_size;
        ctx.set_theme(if self.settings.dark_mode { egui::Theme::Dark } else { egui::Theme::Light });
        let size = self.settings.font_size;
        ctx.global_style_mut(|s| {
            use egui::{FontFamily, FontId, TextStyle};
            // hover help on buttons shows almost at once (egui waits 0.5 s by default)
            s.interaction.tooltip_delay = 0.1;
            s.interaction.show_tooltips_only_when_still = false;
            s.text_styles = [
                (TextStyle::Small, FontId::new(size - 2.0, FontFamily::Proportional)),
                (TextStyle::Body, FontId::new(size, FontFamily::Proportional)),
                (TextStyle::Button, FontId::new(size, FontFamily::Proportional)),
                (TextStyle::Heading, FontId::new(size + 4.0, FontFamily::Proportional)),
                (TextStyle::Monospace, FontId::new(size, FontFamily::Monospace)),
            ]
            .into();
            s.spacing.item_spacing = egui::vec2(6.0, 3.0);
        });
    }

    fn menus(&mut self, ui: &mut egui::Ui) {
        let mut act: Option<Act> = None;
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("Bestand", |ui| {
                if ui.add(egui::Button::new("Nieuwe administratie...").shortcut_text("Ctrl+N")).clicked() {
                    act = Some(Act::New);
                }
                if ui.add(egui::Button::new("Open administratie...").shortcut_text("Ctrl+O")).clicked() {
                    act = Some(Act::Open);
                }
                let recent = self.recent_list();
                if !recent.is_empty() {
                    for (k, p) in recent.iter().enumerate() {
                        let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                        let b = ui.add_enabled(p.exists(), egui::Button::new(format!("{}  {name}", k + 1))).on_hover_text(p.display().to_string()).on_disabled_hover_text(format!("{} bestaat niet meer", p.display()));
                        if b.clicked() {
                            act = Some(Act::OpenPath(p.clone()));
                        }
                    }
                }
                if ui.add(egui::Button::new("Administratie opslaan").shortcut_text("Ctrl+S")).clicked() {
                    act = Some(Act::Save);
                }
                if ui.button("Administratie opslaan als...").clicked() {
                    act = Some(Act::SaveAs);
                }
                ui.separator();
                if ui.add(egui::Button::new("Importeren").shortcut_text("Ctrl+I")).clicked() {
                    act = Some(Act::Import);
                }
                if ui.button("Importmap openen").on_hover_text("De map waarin u bankbestanden zet om te importeren").clicked() {
                    act = Some(Act::OpenImportFolder);
                }
                ui.separator();
                if ui.button("Gegevens overnemen...").on_hover_text("Alles overnemen van een vorige versie van BankTrans2").clicked() {
                    act = Some(Act::Migrate);
                }
                ui.separator();
                if ui.button("Backup administratie").clicked() {
                    act = Some(Act::Backup);
                }
                ui.separator();
                if ui.button("Afsluiten").clicked() {
                    act = Some(Act::Exit);
                }
            });
            ui.menu_button("Bewerken", |ui| {
                ui.menu_button("Categoriseren", |ui| {
                    if ui.button("Categorieën en criteria...").clicked() {
                        act = Some(Act::Autocat);
                    }
                    ui.separator();
                    if ui.button("Alle transacties automatisch categoriseren").clicked() {
                        act = Some(Act::CatAll);
                    }
                    if ui.button("Selectie automatisch categoriseren").clicked() {
                        act = Some(Act::CatSelected);
                    }
                    if ui.button("Categorie van selectie verwijderen").clicked() {
                        act = Some(Act::CatClearSelected);
                    }
                });
                if ui.button("Transactietypes").clicked() {
                    act = Some(Act::Types);
                }
                if ui.button("Rekeningen").clicked() {
                    act = Some(Act::Accounts);
                }
                if ui.button("Budgetteren").clicked() {
                    act = Some(Act::Budget);
                }
                ui.menu_button("Transacties", |ui| {
                    for (label, a, key) in [
                        ("Toevoegen", Act::Add, ""),
                        ("Aanpassen", Act::Edit, "F2"),
                        ("Kopiëren", Act::Copy, ""),
                        ("Verwijderen", Act::Delete, "Del"),
                        ("Alles selecteren", Act::SelectAll, "Ctrl+A"),
                        ("Overboeken...", Act::Transfer, ""),
                        ("Bijlage toevoegen...", Act::AddAttachment, ""),
                        ("Zoeken...", Act::Find, "Ctrl+F"),
                        ("Volgende zoeken", Act::FindNext, "Ctrl+G"),
                    ] {
                        if ui.add(egui::Button::new(label).shortcut_text(key)).clicked() {
                            act = Some(a);
                        }
                    }
                });
                ui.separator();
                if ui.button("Importformaten").clicked() {
                    act = Some(Act::Profiles);
                }
                if ui.button("Wijzig wachtwoord").clicked() {
                    act = Some(Act::Password);
                }
                if ui.button("Herstel meldingen").clicked() {
                    act = Some(Act::ResetInfo);
                }
                ui.separator();
                if ui.button("Instellingen").clicked() {
                    act = Some(Act::Settings);
                }
            });
            ui.menu_button("Overzichten", |ui| {
                for (k, label) in ["Transacties...", "Totalen per periode...", "Rekeningsaldo's...", "Inkomsten/Uitgaven..."].iter().enumerate() {
                    if ui.button(*label).clicked() {
                        act = Some(Act::Report(k as u8));
                    }
                }
            });
            ui.menu_button("Extra", |ui| {
                if cfg!(windows) {
                    if ui.button("Snelkoppeling op bureaublad").on_hover_text("Een snelkoppeling naar deze versie van BankTrans2 maken of bijwerken").clicked() {
                        act = Some(Act::DesktopShortcut);
                    }
                    ui.separator();
                }
                if ui.button("Controleer overboekingen").clicked() {
                    act = Some(Act::CheckTransfers);
                }
                if ui.button("Exporteren...").clicked() {
                    act = Some(Act::Export);
                }
                ui.separator();
                let has_sel = !self.selection_sorted().is_empty();
                if ui.add_enabled(has_sel, egui::Button::new("Gegevens omwisselen tussen kolommen...")).clicked() {
                    act = Some(Act::Swap);
                }
                if ui.add_enabled(has_sel, egui::Button::new("Gegevens in kolommen samenvoegen...")).clicked() {
                    act = Some(Act::Merge);
                }
                if ui.add_enabled(has_sel, egui::Button::new("Gegevens omzetten naar beginhoofdletters...")).clicked() {
                    act = Some(Act::TitleCase);
                }
                ui.separator();
                if ui.button("Controleren bijlagen...").clicked() {
                    act = Some(Act::CheckAttachments);
                }
            });
            ui.menu_button("Backup", |ui| {
                if ui.button("Backup maken").clicked() {
                    act = Some(Act::Backup);
                }
                if ui.button("Backup importeren...").clicked() {
                    act = Some(Act::ImportBackup);
                }
                if ui.button("Backupmap openen").clicked() {
                    act = Some(Act::OpenBackupFolder);
                }
            });
            ui.menu_button("Beeld", |ui| {
                let mut dark = self.settings.dark_mode;
                if ui.checkbox(&mut dark, "Donkere modus").clicked() {
                    act = Some(Act::ToggleDark);
                    ui.close();
                }
                ui.separator();
                ui.menu_button("Vensters", |ui| {
                    ui.checkbox(&mut self.show_elements, "Elementenbeheer");
                    ui.checkbox(&mut self.show_filter, "Filter");
                    ui.checkbox(&mut self.show_totals, "Totalen");
                    ui.checkbox(&mut self.show_details, "Details");
                });
                ui.menu_button("Gereedschapsbalken", |ui| {
                    ui.checkbox(&mut self.show_toolbar, "Werkbalk");
                });
                if ui.button("Herstel schermindeling").clicked() {
                    act = Some(Act::ResetLayout);
                }
                ui.separator();
                if ui.button("Inzoomen").clicked() {
                    act = Some(Act::ZoomIn);
                }
                if ui.button("Uitzoomen").clicked() {
                    act = Some(Act::ZoomOut);
                }
            });
            ui.menu_button("Help", |ui| {
                if ui.add(egui::Button::new("Help").shortcut_text("F1")).clicked() {
                    act = Some(Act::Help);
                }
                if ui.button("Over BankTrans2").clicked() {
                    act = Some(Act::About);
                }
            });
        });
        if let Some(a) = act {
            self.pending.push(a);
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let mut act: Option<Act> = None;
        ui.horizontal(|ui| {
            let mut b = |ui: &mut egui::Ui, icon: &str, tip: &str, a: Act| {
                if ui.add(egui::Button::new(RichText::new(icon).size(20.0)).frame(false).min_size(egui::vec2(30.0, 30.0))).on_hover_text(tip).clicked() {
                    act = Some(a);
                }
            };
            b(ui, "📄", "Nieuwe administratie", Act::New);
            b(ui, "📂", "Open administratie", Act::Open);
            b(ui, "💾", "Administratie opslaan", Act::Save);
            b(ui, "📥", "Importeren", Act::Import);
            ui.separator();
            b(ui, "✂", "Categorie van selectie verwijderen", Act::CatClearSelected);
            b(ui, "📑", "Transactie kopiëren", Act::Copy);
            b(ui, "📋", "Transactie toevoegen", Act::Add);
            b(ui, "🌐", "Website van de rekening", Act::Website);
            b(ui, "✨", "Selectie automatisch categoriseren", Act::CatSelected);
            b(ui, "🔧", "Categorieën en criteria", Act::Autocat);
            ui.separator();
            b(ui, "🔍", "Zoeken (Ctrl+F)", Act::Find);
            b(ui, "➕", "Inzoomen", Act::ZoomIn);
            b(ui, "➖", "Uitzoomen", Act::ZoomOut);
            b(ui, "❓", "Help", Act::Help);
            ui.separator();
            b(ui, "⏮", "Eerste transactie", Act::First);
            b(ui, "◀", "Vorige transactie", Act::Prev);
            b(ui, "▶", "Volgende transactie", Act::Next);
            b(ui, "⏭", "Laatste transactie", Act::Last);
            ui.separator();
            b(ui, "📊", "Overzicht transacties", Act::Report(0));
            b(ui, "📅", "Totalen per periode", Act::Report(1));
            b(ui, "💰", "Rekeningsaldo's", Act::Report(2));
            b(ui, "⚖", "Inkomsten/Uitgaven", Act::Report(3));
            ui.separator();
            b(ui, "🔁", "Controleer overboekingen", Act::CheckTransfers);
            b(ui, "➡", "Overboeken", Act::Transfer);
        });
        if let Some(a) = act {
            self.pending.push(a);
        }
    }

    fn dock_title(ui: &mut egui::Ui, title: &str, open: &mut bool) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new("✕").frame(false).small()).on_hover_text("Sluiten").clicked() {
                    *open = false;
                }
            });
        });
        ui.separator();
    }

    /// Right-click choices that open the category tree to a level (0 = all closed, 99 = all open).
    fn level_menu(ui: &mut egui::Ui, target: &mut Option<(u8, u8)>) {
        for (label, level) in [("Open tot 2e niveau", 2u8), ("Open tot 3e niveau", 3), ("Alles uitklappen", 99), ("Alles inklappen", 0)] {
            if ui.button(label).clicked() {
                // kept for a few frames, so groups that open now also set their subgroups
                *target = Some((level, 4));
                ui.close();
            }
        }
    }

    fn elements(&mut self, ui: &mut egui::Ui) {
        if let Some((level, frames)) = self.cat_levels {
            self.cat_levels = if frames > 1 { Some((level, frames - 1)) } else { None };
            ui.ctx().request_repaint();
        }
        let mut open = self.show_elements;
        Self::dock_title(ui, "Elementenbeheer", &mut open);
        self.show_elements = open;
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            let ctx = ui.ctx().clone();
            // categories
            let mut cats_state = egui::collapsing_header::CollapsingState::load_with_default_open(&ctx, ui.make_persistent_id("el_cats"), self.settings.expand_category);
            if self.cat_levels.is_some_and(|(level, _)| level > 0) {
                cats_state.set_open(true);
            }
            cats_state
                .show_header(ui, |ui| {
                    let r = ui.add(egui::Label::new(RichText::new("Categorieën").strong()).sense(egui::Sense::click()));
                    r.context_menu(|ui| {
                        if ui.button("Nieuwe categorie...").clicked() {
                            self.name_prompt = Some(NamePrompt { title: "Nieuwe categorie".into(), label: "Naam:".into(), text: String::new(), action: NameAction::NewCategory(None) });
                            ui.close();
                        }
                        if ui.button("Sorteren").clicked() {
                            self.admin.sort_children(None);
                            self.changed();
                            ui.close();
                        }
                        if ui.button("Categorieën en criteria...").clicked() {
                            self.pending.push(Act::Autocat);
                            ui.close();
                        }
                        ui.separator();
                        Self::level_menu(ui, &mut self.cat_levels);
                    });
                })
                .body(|ui| {
                    self.cat_tree(ui, None);
                });
            // accounts
            // open at the start when the old program's list was in the tree (now hidden), and when an account is added
            let old_list = (0..self.admin.categories.len()).any(|c| self.admin.is_old_folder(c));
            let mut accs_state = egui::collapsing_header::CollapsingState::load_with_default_open(&ctx, ui.make_persistent_id("el_accs"), self.settings.expand_account || old_list);
            let now = (self.path.clone(), self.admin.accounts.len());
            if now.0 == self.accs_seen.0 && now.1 > self.accs_seen.1 {
                accs_state.set_open(true);
            }
            self.accs_seen = now;
            accs_state
                .show_header(ui, |ui| {
                    let r = ui.add(egui::Label::new(RichText::new("Rekeningen").strong()).sense(egui::Sense::click()));
                    r.context_menu(|ui| {
                        if ui.button("Rekeningen...").clicked() {
                            self.pending.push(Act::Accounts);
                            ui.close();
                        }
                    });
                })
                .body(|ui| {
                    let accs: Vec<(String, String)> = self.admin.accounts.iter().map(|a| (a.number.clone(), a.description.clone())).collect();
                    for (num, desc) in accs {
                        let label = if desc.is_empty() { fmt_account(&num, self.settings.account_format) } else { format!("{} - {}", fmt_account(&num, self.settings.account_format), desc) };
                        let on = self.filter.account == AccFilter::One(num.clone()) || (self.filter.account == AccFilter::Tree && self.tree_accs.contains(&num));
                        let r = ui.selectable_label(on, label);
                        if r.clicked() {
                            let ctrl = ui.input(|i| i.modifiers.command);
                            if ctrl {
                                if !self.tree_accs.insert(num.clone()) {
                                    self.tree_accs.remove(&num);
                                }
                                self.filter.account = AccFilter::Tree;
                                self.filter.tree_accounts = self.tree_accs.iter().cloned().collect();
                            } else if on {
                                self.filter.account = AccFilter::None;
                                self.tree_accs.clear();
                            } else {
                                self.tree_accs.clear();
                                self.filter.account = AccFilter::One(num.clone());
                            }
                            self.needs_refresh = true;
                        }
                        r.context_menu(|ui| {
                            if ui.button("Eigenschappen...").clicked() {
                                self.pending.push(Act::Accounts);
                                ui.close();
                            }
                            if ui.button("Nieuwe rekening...").clicked() {
                                self.ask_new_account();
                                ui.close();
                            }
                            if ui.button("Verwijderen...").clicked() {
                                self.ask_delete_account(&num);
                                ui.close();
                            }
                        });
                    }
                });
            // saved filters
            egui::collapsing_header::CollapsingState::load_with_default_open(&ctx, ui.make_persistent_id("el_filters"), self.settings.expand_filter)
                .show_header(ui, |ui| {
                    ui.label(RichText::new("Filters").strong());
                })
                .body(|ui| {
                    let names: Vec<String> = self.admin.filters.iter().map(|f| f.name.clone()).collect();
                    for (k, name) in names.into_iter().enumerate() {
                        let r = ui.selectable_label(false, &name);
                        if r.clicked() {
                            let f = self.admin.filters[k].filter.clone();
                            self.set_filter(f);
                        }
                        r.context_menu(|ui| {
                            if ui.button("Toepassen").clicked() {
                                let f = self.admin.filters[k].filter.clone();
                                self.set_filter(f);
                                ui.close();
                            }
                            if ui.button("Hernoemen...").clicked() {
                                self.name_prompt = Some(NamePrompt { title: "Filter hernoemen".into(), label: "Naam:".into(), text: name.clone(), action: NameAction::RenameFilter(k) });
                                ui.close();
                            }
                            if ui.button("Verwijderen").clicked() {
                                self.confirm = Some(Confirm { text: format!("Wilt u het filter '{name}' verwijderen?"), kind: ConfirmKind::DeleteFilter(k) });
                                ui.close();
                            }
                        });
                    }
                });
        });
    }

    fn cat_tree(&mut self, ui: &mut egui::Ui, parent: Option<usize>) {
        for c in self.admin.children(parent) {
            if self.admin.is_old_folder(c) {
                continue;
            }
            let name = self.admin.categories[c].name.clone();
            let has_children = self.admin.has_children(c);
            let on = self.filter.category == CatFilter::One(name.clone()) || (self.filter.category == CatFilter::Tree && self.tree_cats.contains(&c));
            let mut header = |ui: &mut egui::Ui, app: &mut App| {
                let label = if app.admin.categories[c].criteria.is_empty() { RichText::new(&name) } else { RichText::new(&name).color(Color32::from_rgb(0, 90, 0)) };
                let r = ui.selectable_label(on || app.cat_selected == Some(c), label);
                // transactions dragged from the table get this category
                let can_drop = !has_children || app.settings.cat_allow_parents;
                if let Some(rows) = r.dnd_hover_payload::<DragRows>() {
                    let color = if can_drop { Color32::from_rgb(0, 120, 215) } else { Color32::from_rgb(200, 0, 0) };
                    ui.painter().rect_stroke(r.rect.expand(1.0), 3.0, egui::Stroke::new(2.0, color), egui::StrokeKind::Outside);
                    let n = rows.0.len();
                    let text = if !can_drop {
                        "Alleen een subcategorie kan toegekend worden".to_string()
                    } else if n == 1 {
                        format!("1 transactie → {name}")
                    } else {
                        format!("{n} transacties → {name}")
                    };
                    egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), egui::Id::new("dnd_tip"), egui::PopupAnchor::Pointer).show(|ui| {
                        ui.label(text);
                    });
                }
                if let Some(rows) = r.dnd_release_payload::<DragRows>() {
                    if can_drop {
                        app.selected = rows.0.iter().copied().collect();
                        app.pending.push(Act::AssignCategory(name.clone()));
                    }
                }
                if r.clicked() {
                    app.cat_selected = Some(c);
                    let ctrl = ui.input(|i| i.modifiers.command);
                    if ctrl {
                        if !app.tree_cats.insert(c) {
                            app.tree_cats.remove(&c);
                        }
                        app.filter.category = CatFilter::Tree;
                        app.filter.tree_categories = app.tree_cats.iter().map(|&x| app.admin.categories[x].name.clone()).collect();
                    } else if on {
                        app.filter.category = CatFilter::None;
                        app.tree_cats.clear();
                    } else {
                        app.tree_cats.clear();
                        app.filter.category = CatFilter::One(name.clone());
                    }
                    app.needs_refresh = true;
                }
                r.context_menu(|ui| {
                    if ui.button("Toekennen aan selectie").clicked() {
                        app.pending.push(Act::AssignCategory(name.clone()));
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Nieuwe categorie...").clicked() {
                        app.name_prompt = Some(NamePrompt { title: "Nieuwe categorie".into(), label: "Naam:".into(), text: String::new(), action: NameAction::NewCategory(app.admin.categories[c].parent) });
                        ui.close();
                    }
                    if ui.button("Nieuwe subcategorie...").clicked() {
                        app.name_prompt = Some(NamePrompt { title: "Nieuwe subcategorie".into(), label: "Naam:".into(), text: String::new(), action: NameAction::NewCategory(Some(c)) });
                        ui.close();
                    }
                    if ui.button("Hernoemen...").clicked() {
                        app.name_prompt = Some(NamePrompt { title: "Categorie hernoemen".into(), label: "Naam:".into(), text: name.clone(), action: NameAction::RenameCategory(c) });
                        ui.close();
                    }
                    if ui.button("Verwijderen").clicked() {
                        app.confirm = Some(Confirm {
                            text: format!("Wilt u de categorie '{name}' en de onderliggende categorieën verwijderen? Transacties met deze categorieën worden ongecategoriseerd."),
                            kind: ConfirmKind::DeleteCategory(c),
                        });
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Omhoog").clicked() {
                        app.admin.move_category(c, true);
                        app.changed();
                        ui.close();
                    }
                    if ui.button("Omlaag").clicked() {
                        app.admin.move_category(c, false);
                        app.changed();
                        ui.close();
                    }
                    if ui.button("Een niveau hoger").clicked() {
                        let p = app.admin.categories[c].parent.and_then(|p| app.admin.categories[p].parent);
                        app.admin.set_parent(c, p);
                        app.changed();
                        ui.close();
                    }
                    if ui.button("Subcategorieën sorteren").clicked() {
                        app.admin.sort_children(Some(c));
                        app.changed();
                        ui.close();
                    }
                    ui.separator();
                    Self::level_menu(ui, &mut app.cat_levels);
                    ui.separator();
                    if ui.button("Criteria...").clicked() {
                        app.cat_selected = Some(c);
                        app.pending.push(Act::Autocat);
                        ui.close();
                    }
                });
            };
            if has_children {
                let id = ui.make_persistent_id(("cat", c, name.as_str()));
                let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
                // "Open tot 2e/3e niveau", "Alles uitklappen/inklappen" from the right-click menu
                if let Some((level, _)) = self.cat_levels {
                    let open = level == 99 || crate::period_screen::cat_depth(&self.admin, c) + 1 < level as usize;
                    state.set_open(open);
                }
                state
                    .show_header(ui, |ui| header(ui, self))
                    .body(|ui| self.cat_tree(ui, Some(c)));
            } else {
                ui.horizontal(|ui| {
                    ui.add_space(18.0);
                    header(ui, self);
                });
            }
        }
    }

    /// The date and account part of the main filter, in two short rows (for the overview screens).
    /// It changes the same filter as the Filter panel.
    pub fn compact_filter(&mut self, ui: &mut egui::Ui) {
        let mut apply = false;
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.label(if self.settings.filter_posted { "Boekingsdatum" } else { "Rentedatum" });
                let mut p = self.filter.period as usize;
                egui::ComboBox::from_id_salt(ui.id().with("cf_period")).width(120.0).selected_text(PERIODS[p.min(6)]).show_ui(ui, |ui| {
                    for (k, name) in PERIODS.iter().enumerate() {
                        ui.selectable_value(&mut p, k, *name);
                    }
                });
                if p as u8 != self.filter.period {
                    self.filter.period = p as u8;
                    if p > 0 {
                        if let Some((a, b)) = crate::matching::period_range(p as u8, Local::now().date_naive()) {
                            self.ftext.date_from = fmt_date(a);
                            self.ftext.date_to = fmt_date(b);
                        }
                    }
                    self.needs_refresh = true;
                }
                let manual = self.filter.period == 0;
                let r = ui.add_enabled(manual, egui::TextEdit::singleline(&mut self.ftext.date_from).desired_width(104.0).hint_text("dd/mm/jjjj"));
                self.ftext_pending |= r.changed();
                apply |= r.lost_focus();
                ui.label("t/m");
                let r = ui.add_enabled(manual && !self.filter.dates_linked, egui::TextEdit::singleline(&mut self.ftext.date_to).desired_width(104.0).hint_text("dd/mm/jjjj"));
                self.ftext_pending |= r.changed();
                apply |= r.lost_focus();
            });
            ui.horizontal(|ui| {
                ui.label("Rekening");
                let acc_text = match &self.filter.account {
                    AccFilter::None => "- Alle rekeningen -".to_string(),
                    AccFilter::Tree => "- Selectie in Elementenbeheer -".to_string(),
                    AccFilter::One(n) => {
                        let d = self.admin.accounts.iter().find(|a| &a.number == n).map(|a| a.description.clone()).unwrap_or_default();
                        let num = fmt_account(n, self.settings.account_format);
                        if d.is_empty() { num } else { format!("{num}  {d}") }
                    }
                };
                let mut acc = self.filter.account.clone();
                egui::ComboBox::from_id_salt(ui.id().with("cf_acc")).width(320.0).selected_text(acc_text).show_ui(ui, |ui| {
                    ui.selectable_value(&mut acc, AccFilter::None, "- Alle rekeningen -");
                    for a in &self.admin.accounts {
                        let num = fmt_account(&a.number, self.settings.account_format);
                        let t = if a.description.is_empty() { num } else { format!("{num}  {}", a.description) };
                        ui.selectable_value(&mut acc, AccFilter::One(a.number.clone()), t);
                    }
                });
                if acc != self.filter.account {
                    self.filter.account = acc;
                    self.tree_accs.clear();
                    self.needs_refresh = true;
                }
            });
        });
        if apply && self.ftext_pending {
            self.apply_filter_text();
        }
    }

    fn filter_panel(&mut self, ui: &mut egui::Ui) {
        let mut open = self.show_filter;
        Self::dock_title(ui, "Filter", &mut open);
        self.show_filter = open;
        let w = ui.available_width();
        let field_w = ((w - 100.0) / 2.0 - 18.0).max(78.0);
        let (negc, posc) = (self.neg(), self.pos());
        let mut enter = false;
        egui::Grid::new("filter_grid").num_columns(2).spacing([6.0, 4.0]).show(ui, |ui| {
            ui.label(if self.settings.filter_posted { "Boekingsdatum" } else { "Rentedatum" });
            let mut p = self.filter.period as usize;
            egui::ComboBox::from_id_salt("period").width(field_w * 2.0 + 18.0).selected_text(PERIODS[p.min(6)]).show_ui(ui, |ui| {
                for (k, name) in PERIODS.iter().enumerate() {
                    ui.selectable_value(&mut p, k, *name);
                }
            });
            if p as u8 != self.filter.period {
                self.filter.period = p as u8;
                if p > 0 {
                    if let Some((a, b)) = crate::matching::period_range(p as u8, Local::now().date_naive()) {
                        self.ftext.date_from = fmt_date(a);
                        self.ftext.date_to = fmt_date(b);
                    }
                }
                self.needs_refresh = true;
            }
            ui.end_row();
            ui.label("");
            ui.horizontal(|ui| {
                let manual = self.filter.period == 0;
                let r = ui.add_enabled(manual, egui::TextEdit::singleline(&mut self.ftext.date_from).desired_width(field_w).hint_text("dd/mm/jjjj"));
                enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                self.ftext_pending |= r.changed();
                let link = if self.filter.dates_linked { "=" } else { ".." };
                if ui.small_button(link).on_hover_text("'..' = van/tot, '=' = alleen deze datum").clicked() {
                    self.filter.dates_linked = !self.filter.dates_linked;
                    self.needs_refresh = true;
                }
                let r = ui.add_enabled(manual && !self.filter.dates_linked, egui::TextEdit::singleline(&mut self.ftext.date_to).desired_width(field_w).hint_text("dd/mm/jjjj"));
                enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                self.ftext_pending |= r.changed();
            });
            ui.end_row();
            ui.label("Bedrag");
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut self.ftext.amount_from).desired_width(field_w).hint_text("-9.999.999,99").text_color(negc));
                enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                self.ftext_pending |= r.changed();
                let link = ["..", "=", "of"][self.filter.amount_link.min(2) as usize];
                if ui.small_button(link).on_hover_text("'..' = van/tot, '=' = precies dit bedrag, 'of' = dit bedrag positief of negatief").clicked() {
                    self.filter.amount_link = (self.filter.amount_link + 1) % 3;
                    self.needs_refresh = true;
                }
                let r = ui.add_enabled(self.filter.amount_link == 0, egui::TextEdit::singleline(&mut self.ftext.amount_to).desired_width(field_w).hint_text("9.999.999,99").text_color(posc));
                enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                self.ftext_pending |= r.changed();
            });
            ui.end_row();
            ui.label("Tegenrekening");
            let r = ui.add(egui::TextEdit::singleline(&mut self.ftext.ref_account).desired_width(field_w * 2.0 + 18.0));
            enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            self.ftext_pending |= r.changed();
            ui.end_row();
            ui.label("Tekstvelden");
            let r = ui.add(egui::TextEdit::singleline(&mut self.ftext.text).desired_width(field_w * 2.0 + 18.0)).on_hover_text("Zoekt in omschrijving, opmerkingen en naam. '*' en '?' zijn wildcards, '~' aan het begin maakt er een reguliere expressie van.");
            enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            self.ftext_pending |= r.changed();
            ui.end_row();
            // category
            ui.label("Categorie");
            let cat_text = match &self.filter.category {
                CatFilter::None => "- Geen filter -".to_string(),
                CatFilter::Blank => "- Geen categorie -".to_string(),
                CatFilter::Manual => "- Handmatig toegekend -".to_string(),
                CatFilter::Tree => "- Selectie in Elementenbeheer -".to_string(),
                CatFilter::One(n) => n.clone(),
            };
            let mut cat = self.filter.category.clone();
            egui::ComboBox::from_id_salt("fcat").width(field_w * 2.0 + 18.0).selected_text(cat_text).show_ui(ui, |ui| {
                ui.selectable_value(&mut cat, CatFilter::None, "- Geen filter -");
                ui.selectable_value(&mut cat, CatFilter::Blank, "- Geen categorie -");
                ui.selectable_value(&mut cat, CatFilter::Manual, "- Handmatig toegekend -");
                for (c, depth) in self.admin.tree_order() {
                    let name = self.admin.categories[c].name.clone();
                    ui.selectable_value(&mut cat, CatFilter::One(name.clone()), format!("{}{}", "    ".repeat(depth), name));
                }
            });
            if cat != self.filter.category {
                self.filter.category = cat;
                self.tree_cats.clear();
                self.needs_refresh = true;
            }
            ui.end_row();
            // account
            ui.label("Rekening");
            let acc_text = match &self.filter.account {
                AccFilter::None => "- Geen filter -".to_string(),
                AccFilter::Tree => "- Selectie in Elementenbeheer -".to_string(),
                AccFilter::One(n) => fmt_account(n, self.settings.account_format),
            };
            let mut acc = self.filter.account.clone();
            egui::ComboBox::from_id_salt("facc").width(field_w * 2.0 + 18.0).selected_text(acc_text).show_ui(ui, |ui| {
                ui.selectable_value(&mut acc, AccFilter::None, "- Geen filter -");
                for a in &self.admin.accounts {
                    ui.selectable_value(&mut acc, AccFilter::One(a.number.clone()), fmt_account(&a.number, self.settings.account_format));
                }
            });
            if acc != self.filter.account {
                self.filter.account = acc;
                self.tree_accs.clear();
                self.needs_refresh = true;
            }
            ui.end_row();
            // type
            ui.label("Type");
            let mut ty = self.filter.ttype.clone();
            egui::ComboBox::from_id_salt("ftype").width(field_w * 2.0 + 18.0).selected_text(ty.clone().unwrap_or_else(|| "- Geen filter -".into())).show_ui(ui, |ui| {
                ui.selectable_value(&mut ty, None, "- Geen filter -");
                for t in &self.admin.types {
                    ui.selectable_value(&mut ty, Some(t.name.clone()), &t.name);
                }
            });
            if ty != self.filter.ttype {
                self.filter.ttype = ty;
                self.needs_refresh = true;
            }
            ui.end_row();
            ui.label("Overboeking");
            ui.horizontal(|ui| {
                let mut on = self.filter.transfer == Tri::Only;
                let r = ui.add(egui::Checkbox::new(&mut on, "").indeterminate(self.filter.transfer == Tri::Any)).on_hover_text("Leeg = zonder overboekingen, vinkje = alleen overboekingen, streep = alles");
                if r.clicked() {
                    self.filter.transfer = match self.filter.transfer {
                        Tri::Any => Tri::Only,
                        Tri::Only => Tri::Exclude,
                        Tri::Exclude => Tri::Any,
                    };
                    self.needs_refresh = true;
                }
                ui.add_space(30.0);
                ui.label("Laatste import");
                if ui.checkbox(&mut self.filter.last_import, "").changed() {
                    self.needs_refresh = true;
                }
            });
            ui.end_row();
        });
        if enter {
            self.apply_filter_text();
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button("Opslaan").on_hover_text("Filter bewaren onder een naam").clicked() {
                self.apply_filter_text();
                self.name_prompt = Some(NamePrompt { title: "Filter opslaan".into(), label: "Naam van het filter:".into(), text: String::new(), action: NameAction::SaveFilter });
            }
            if ui.add_enabled(self.ftext_pending, egui::Button::new("Toepassen")).clicked() {
                self.apply_filter_text();
            }
            if ui.button("Wissen").clicked() {
                self.clear_filter();
            }
            ui.menu_button("▼", |ui| {
                if ui.button("Datum wissen").clicked() {
                    self.filter.period = 0;
                    self.filter.date_from = None;
                    self.filter.date_to = None;
                    self.ftext.date_from.clear();
                    self.ftext.date_to.clear();
                    self.needs_refresh = true;
                    ui.close();
                }
                if ui.button("Bedrag wissen").clicked() {
                    self.filter.amount_from = None;
                    self.filter.amount_to = None;
                    self.ftext.amount_from.clear();
                    self.ftext.amount_to.clear();
                    self.needs_refresh = true;
                    ui.close();
                }
                if ui.button("Alles wissen").clicked() {
                    self.clear_filter();
                    ui.close();
                }
                if !self.admin.filters.is_empty() {
                    ui.separator();
                    let names: Vec<String> = self.admin.filters.iter().map(|f| f.name.clone()).collect();
                    for (k, n) in names.iter().enumerate() {
                        if ui.button(n).clicked() {
                            let f = self.admin.filters[k].filter.clone();
                            self.set_filter(f);
                            ui.close();
                        }
                    }
                }
            });
        });
    }

    fn totals(&mut self, ui: &mut egui::Ui) {
        let mut open = self.show_totals;
        Self::dock_title(ui, "Totalen", &mut open);
        self.show_totals = open;
        let fsum: f64 = self.shown_amounts.iter().map(|a| a.0).sum();
        let sel: Vec<usize> = self.selected.iter().copied().collect();
        let ssum: f64 = sel.iter().map(|&i| self.admin.transactions[i].amount).sum();
        let total = self.admin.total_balance();
        let neg = self.neg();
        let pos = self.pos();
        let col = |v: f64| if v < -0.0049 { neg } else { pos };
        egui::Grid::new("totals_grid").num_columns(3).spacing([10.0, 3.0]).show(ui, |ui| {
            ui.label("");
            ui.label("Aantal");
            ui.label("Saldo");
            ui.end_row();
            let h = self.settings.font_size + 4.0;
            for (label, n, s) in [("Filter", self.shown.len(), fsum), ("Selectie", sel.len(), ssum), ("Alle rekeningen tezamen", self.admin.transactions.len(), total)] {
                ui.label(label);
                ui.allocate_ui_with_layout(egui::vec2(44.0, h), egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(n.to_string()));
                ui.allocate_ui_with_layout(egui::vec2(80.0, h), egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(RichText::new(fmt_amount(s)).color(col(s))));
                ui.end_row();
            }
        });
    }

    /// "Bezig met opslaan..." and then "Het bestand is opgeslagen in: ...", which closes by itself.
    fn save_popup(&mut self, ctx: &egui::Context) {
        const SHOWN: f32 = 8.0;
        let Some(note) = &mut self.save_note else { return };
        let window = |t: &str| egui::Window::new(t.to_string()).id(egui::Id::new("save_note")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]);
        match note {
            SaveNote::Busy { frames, ask_name } => {
                let ask_name = *ask_name;
                // a file name is asked first: then there is nothing to wait for on screen
                let asks = ask_name || !self.path.as_ref().is_some_and(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("bt2")));
                *frames += 1;
                let ready = asks || *frames > 2;
                if !asks {
                    window("Opslaan").show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Bezig met opslaan...");
                        });
                    });
                }
                ctx.request_repaint();
                if ready {
                    self.save_note = None;
                    let ok = if ask_name { self.save_as() } else { self.save() };
                    if let (true, Some(path)) = (ok, self.path.clone()) {
                        self.save_note = Some(SaveNote::Done { path, since: std::time::Instant::now() });
                    }
                }
            }
            SaveNote::Done { path, since } => {
                let mut close = since.elapsed().as_secs_f32() > SHOWN;
                window("Opgeslagen").show(ctx, |ui| {
                    ui.set_max_width(560.0);
                    ui.label("Het bestand is opgeslagen in:");
                    ui.add(egui::Label::new(RichText::new(path.to_string_lossy()).strong()).wrap());
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("OK").clicked() || ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Escape)) {
                            close = true;
                        }
                        if ui.button("Map openen").clicked() {
                            if let Some(d) = path.parent() {
                                open_with_system(d);
                            }
                            close = true;
                        }
                    });
                });
                ctx.request_repaint_after(std::time::Duration::from_millis(500));
                if close {
                    self.save_note = None;
                }
            }
        }
    }

    fn popups(&mut self, ctx: &egui::Context) {
        self.save_popup(ctx);
        // message
        if let Some((title, text)) = self.message.clone() {
            let mut close = false;
            egui::Window::new(title).id(egui::Id::new("msg")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(text);
                ui.add_space(6.0);
                if ui.button("OK").clicked() || ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Escape)) {
                    close = true;
                }
            });
            if close {
                self.message = None;
            }
        }
        // confirm
        if let Some(c) = &self.confirm {
            let text = c.text.clone();
            let kind = c.kind.clone();
            let mut answer: Option<u8> = None;
            let three = matches!(kind, ConfirmKind::SaveThen(_));
            egui::Window::new("BankTrans2").id(egui::Id::new("confirm")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(text);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Ja").clicked() {
                        answer = Some(1);
                    }
                    if ui.button("Nee").clicked() {
                        answer = Some(0);
                    }
                    if three && ui.button("Annuleren").clicked() {
                        answer = Some(2);
                    }
                });
            });
            if let Some(a) = answer {
                self.confirm = None;
                match kind {
                    ConfirmKind::SaveThen(then) => {
                        if a == 2 {
                            return;
                        }
                        if a == 1 && !self.save() {
                            return;
                        }
                        self.dirty = false;
                        self.closing = matches!(then, Act::Exit);
                        self.pending.push(then);
                    }
                    ConfirmKind::DeleteTransactions(list) if a == 1 => self.delete_transactions(list),
                    ConfirmKind::DeleteCategory(c) if a == 1 => {
                        if c < self.admin.categories.len() {
                            self.admin.delete_category(c);
                            self.cat_selected = None;
                            self.tree_cats.clear();
                            if matches!(self.filter.category, CatFilter::One(_) | CatFilter::Tree) {
                                self.filter.category = CatFilter::None;
                            }
                            self.changed();
                        }
                    }
                    ConfirmKind::DeleteAccount(num) if a == 1 => self.delete_account(&num),
                    ConfirmKind::DeleteFilter(k) if a == 1 => {
                        if k < self.admin.filters.len() {
                            self.admin.filters.remove(k);
                            self.dirty = true;
                        }
                    }
                    _ => {}
                }
            }
        }
        // name prompt
        if let Some(p) = &mut self.name_prompt {
            let mut done: Option<bool> = None;
            egui::Window::new(p.title.clone()).id(egui::Id::new("name_prompt")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.label(&p.label);
                let r = ui.add(egui::TextEdit::singleline(&mut p.text).desired_width(300.0));
                r.request_focus();
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    done = Some(true);
                }
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        done = Some(true);
                    }
                    if ui.button("Annuleren").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        done = Some(false);
                    }
                });
            });
            if let Some(ok) = done {
                let p = self.name_prompt.take().unwrap();
                if ok {
                    self.name_done(p);
                }
            }
        }
        // password
        if let Some(p) = &mut self.password_prompt {
            let mut done: Option<bool> = None;
            egui::Window::new("Wachtwoord").id(egui::Id::new("pw_prompt")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.label(format!("Geef het wachtwoord voor '{}':", p.path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()));
                let r = ui.add(egui::TextEdit::singleline(&mut p.input).password(true).desired_width(260.0));
                r.request_focus();
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    done = Some(true);
                }
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        done = Some(true);
                    }
                    if ui.button("Annuleren").clicked() {
                        done = Some(false);
                    }
                });
            });
            if let Some(ok) = done {
                let p = self.password_prompt.take().unwrap();
                if ok && p.input == p.expected {
                    self.finish_open(&p.bytes, &p.path, p.bav);
                } else {
                    if ok {
                        self.info("Wachtwoord", "Het gegeven wachtwoord is niet correct.\nDeze administratie kan niet geopend worden. In plaats hiervan wordt een lege administratie geopend.");
                    }
                    self.set_admin(Admin::new_default(), None);
                }
            }
        }
    }

    fn name_done(&mut self, p: NamePrompt) {
        let text = p.text.trim().to_string();
        match p.action {
            NameAction::NewCategory(parent) => match self.admin.add_category(parent, &text) {
                Ok(_) => self.changed(),
                Err(e) => self.info("Categorie", e),
            },
            NameAction::RenameCategory(c) => match self.admin.rename_category(c, &text) {
                Ok(()) => {
                    if let CatFilter::One(_) = self.filter.category {
                        if self.cat_selected == Some(c) {
                            self.filter.category = CatFilter::One(text.clone());
                        }
                    }
                    self.changed()
                }
                Err(e) => self.info("Categorie", e),
            },
            NameAction::SaveFilter => {
                if text.is_empty() {
                    return;
                }
                let f = self.filter.clone();
                if let Some(x) = self.admin.filters.iter_mut().find(|x| x.name.eq_ignore_ascii_case(&text)) {
                    x.filter = f;
                } else {
                    self.admin.filters.push(SavedFilter { name: text, filter: f });
                }
                self.dirty = true;
            }
            NameAction::RenameFilter(k) => {
                if !text.is_empty() && k < self.admin.filters.len() {
                    self.admin.filters[k].name = text;
                    self.dirty = true;
                }
            }
            NameAction::NewAccount => {
                let num = normalize_account(&text);
                if num.is_empty() {
                    return;
                }
                if self.admin.accounts.iter().any(|a| a.number == num) {
                    self.info("Nieuwe rekening", format!("Rekening {} bestaat al.", fmt_account(&num, self.settings.account_format)));
                    return;
                }
                self.admin.account_mut(&num);
                self.changed();
                let k = self.admin.accounts.iter().position(|a| a.number == num).unwrap_or(0);
                let mut d = std::mem::take(&mut self.dlg);
                d.accounts.select(self, k);
                self.dlg = d;
            }
            NameAction::Find => {
                self.find_text = text;
                self.find_next();
            }
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let typing = ctx.memory(|m| m.focused().is_some());
        let mut acts = Vec::new();
        ctx.input_mut(|i| {
            let sc = |m: Modifiers, k: Key| KeyboardShortcut::new(m, k);
            if i.consume_shortcut(&sc(Modifiers::COMMAND, Key::S)) {
                acts.push(Act::Save);
            }
            if i.consume_shortcut(&sc(Modifiers::COMMAND, Key::O)) {
                acts.push(Act::Open);
            }
            if i.consume_shortcut(&sc(Modifiers::COMMAND, Key::N)) {
                acts.push(Act::New);
            }
            if i.consume_shortcut(&sc(Modifiers::COMMAND, Key::I)) {
                acts.push(Act::Import);
            }
            if i.consume_shortcut(&sc(Modifiers::COMMAND, Key::F)) {
                acts.push(Act::Find);
            }
            if i.consume_shortcut(&sc(Modifiers::COMMAND, Key::G)) {
                acts.push(Act::FindNext);
            }
            if i.consume_shortcut(&sc(Modifiers::NONE, Key::F1)) {
                acts.push(Act::Help);
            }
            if !typing {
                if i.consume_shortcut(&sc(Modifiers::COMMAND, Key::A)) {
                    acts.push(Act::SelectAll);
                }
                if i.consume_shortcut(&sc(Modifiers::NONE, Key::Delete)) {
                    acts.push(Act::Delete);
                }
                if i.consume_shortcut(&sc(Modifiers::NONE, Key::F2)) {
                    acts.push(Act::Edit);
                }
                if i.consume_shortcut(&sc(Modifiers::NONE, Key::ArrowDown)) {
                    acts.push(Act::Next);
                }
                if i.consume_shortcut(&sc(Modifiers::NONE, Key::ArrowUp)) {
                    acts.push(Act::Prev);
                }
                if i.consume_shortcut(&sc(Modifiers::NONE, Key::Home)) {
                    acts.push(Act::First);
                }
                if i.consume_shortcut(&sc(Modifiers::NONE, Key::End)) {
                    acts.push(Act::Last);
                }
            }
        });
        self.pending.extend(acts);
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let t = format!("BankTrans2 - {}{}", self.file_label(), if self.dirty { " *" } else { "" });
        if t != self.title {
            self.title = t.clone();
            ctx.send_viewport_cmd(ViewportCommand::Title(t));
        }
    }

    fn screenshot_step(&mut self, ctx: &egui::Context) {
        let Some(path) = self.shot.clone() else { return };
        self.frames += 1;
        ctx.request_repaint();
        if self.frames == 3 {
            // show a selected row with its details, as in the help's picture
            if let Some(i) = self.admin.transactions.iter().position(|t| t.single_category() == Some("Brandstof")) {
                self.select_only(i);
            } else if let Some(&i) = self.shown.first() {
                self.select_only(i);
            }
        }
        if self.frames >= 120 && !self.shot_requested {
            self.shot_requested = true;
            let done = self.shot_done.clone();
            ctx.request_screenshot(move |img| {
                let [w, h] = img.size();
                let bytes: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
                if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
                    if let Some(d) = path.parent() {
                        let _ = std::fs::create_dir_all(d);
                    }
                    let _ = buf.save(&path);
                }
                done.store(true, Ordering::SeqCst);
            });
        }
        if self.shot_done.load(Ordering::SeqCst) || self.frames > 600 {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

pub fn open_with_system(p: &Path) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("cmd").args(["/C", "start", ""]).arg(p).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(p).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(p).spawn();
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.apply_style(&ctx);
        if ctx.input(|i| i.viewport().close_requested()) && !self.shot_mode {
            settings::save(&self.settings);
            if !self.closing {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.pending.push(Act::Exit);
            }
        }
        self.keys(&ctx);
        // while dragging transactions: show how many next to the pointer
        if let (Some(rows), Some(pos)) = (egui::DragAndDrop::payload::<DragRows>(&ctx), ctx.pointer_latest_pos()) {
            let n = rows.0.len();
            let text = if n == 1 { "1 transactie".to_string() } else { format!("{n} transacties") };
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("dnd_count")));
            let font = egui::FontId::proportional(13.0);
            let galley = painter.layout_no_wrap(text, font, Color32::WHITE);
            let r = egui::Rect::from_min_size(pos + egui::vec2(14.0, 14.0), galley.size() + egui::vec2(12.0, 6.0));
            painter.rect_filled(r, 4.0, Color32::from_rgb(0, 120, 215));
            painter.galley(r.min + egui::vec2(6.0, 3.0), galley, Color32::WHITE);
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        let mut acts = std::mem::take(&mut self.pending);
        // the import result waits for OK or Annuleren; only closing the program goes on (as with OK)
        if self.dlg.import.waiting() {
            acts.retain(|a| matches!(a, Act::Exit));
            if !acts.is_empty() {
                let mut d = std::mem::take(&mut self.dlg);
                d.import_accept(self);
                self.dlg = d;
            }
        }
        for a in acts {
            self.handle(a, &ctx);
        }
        if self.needs_refresh {
            self.refresh();
        }
        self.update_title(&ctx);
        set_screen_center(ctx.content_rect().center());

        egui::Panel::top("menu").show(ui, |ui| self.menus(ui));
        if self.show_toolbar {
            egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui));
        }
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(&self.status);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(concat!("v", env!("CARGO_PKG_VERSION"))).weak());
                    ui.separator();
                    ui.label(format!("{} transacties", self.admin.transactions.len()));
                });
            });
        });
        if self.show_elements || self.show_filter || self.show_totals {
            egui::Panel::left("left").resizable(true).default_size(320.0).min_size(220.0).show(ui, |ui| {
                if self.show_totals {
                    egui::Panel::bottom("totals").show(ui, |ui| self.totals(ui));
                }
                if self.show_filter {
                    egui::Panel::bottom("filter").show(ui, |ui| self.filter_panel(ui));
                }
                if self.show_elements {
                    egui::CentralPanel::default().show(ui, |ui| self.elements(ui));
                }
            });
        }
        if self.show_details {
            egui::Panel::bottom("details").resizable(true).default_size(300.0).min_size(160.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Details").strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new("✕").frame(false).small()).on_hover_text("Sluiten").clicked() {
                            self.show_details = false;
                        }
                    });
                });
                // only Details: the charts are in Overzichten (Rekeningsaldo's, Inkomsten/Uitgaven)
                egui::CentralPanel::default().show(ui, |ui| crate::details::show(ui, self));
            });
        }
        egui::CentralPanel::default().show(ui, |ui| crate::table::show(ui, self));

        self.popups(&ctx);
        let mut d = std::mem::take(&mut self.dlg);
        d.show(self, &ctx);
        self.dlg = d;
        self.screenshot_step(&ctx);
    }
}

/// Two years of made-up transactions (assets/demo.csv), sorted into categories.
/// Used for the screenshot and for the example administration (`--write-examples`).
pub fn demo_admin() -> Admin {
    let mut admin = Admin::new_default();
    let rows = crate::import::split_delimited(include_str!("../assets/demo.csv"), ',', '"');
    if let Some(p) = crate::profiles::shipped().into_iter().find(|p| p.name == "ING" && p.version == "2010-01") {
        if let Some(start) = crate::import::fits(&p, &rows) {
            let parsed = crate::import::parse(&p, &rows, start, None);
            for mut t in parsed.transactions {
                t.id = admin.alloc_id();
                admin.transactions.push(t);
            }
        }
    }
    admin.ensure_accounts();
    // sort the demo transactions into categories by a word in the description
    let rules: [(&str, &str); 26] = [
        ("VAKANTIEGELD", "Vakantiegeld"), ("WERKGEVER", "Salaris"), ("WOONSTICHTING", "Huur of hypotheek"),
        ("ENERGIEBEDRIJF", "Energie"), ("ZORGVERZEKERAAR", "Zorgverzekering"), ("INTERNETPROVIDER", "Internet en tv"),
        ("MOBIEL", "Mobiel"), ("STREAMINGDIENST", "Streaming"), ("BANKKOSTEN", "Bankkosten"), ("SPAARREKENING", "Sparen"),
        ("SUPERMARKT", "Supermarkt"), ("VERSMARKT", "Supermarkt"), ("BAKKERIJ", "Supermarkt"), ("TANKSTATION", "Brandstof"),
        ("DROGIST", "Drogist"), ("GELDAUTOMAAT", "Contant geld"), ("KAPPER", "Kapper"), ("RESTAURANT", "Uit eten"),
        ("GEMEENTE", "Gemeentelijke belastingen"), ("WATERSCHAP", "Waterschap"), ("BELASTINGDIENST", "Teruggave belasting"),
        ("AUTOGARAGE", "Onderhoud auto"), ("VAKANTIEPARK", "Vakantie"), ("VLIEGTICKETS", "Vakantie"), ("HOTEL", "Vakantie"),
        ("SPEELGOEDWINKEL", "Cadeaus"),
    ];
    for t in &mut admin.transactions {
        let d = t.description.to_uppercase();
        if let Some((_, cat)) = rules.iter().find(|(word, _)| d.contains(word)) {
            t.set_category(cat);
        }
    }
    admin
}
