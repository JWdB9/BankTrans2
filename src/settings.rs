//! Program settings (Bewerken / Instellingen). Defaults follow the original's settings.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub file_name: String,
    pub data_dir: String,
    pub auto_open: bool,
    pub edit_all_fields: bool,
    pub edit_remarks: bool,
    /// true = newest first
    pub sort_desc: bool,
    /// 0 as stored, 1 easy to read (groups of four), 2 only account number
    pub account_format: u8,
    /// 0 none, 1 change category, 2 change transaction
    pub double_click: u8,
    /// true = Boekingsdatum, false = Rentedatum
    pub filter_posted: bool,
    /// default transfer filter: 0 any, 1 only, 2 exclude
    pub transfer_filter: u8,
    pub transfer_auto: bool,
    pub transfer_days: i64,
    pub transfer_account: String,
    /// 0 Rekening,Datum,Bedrag; 1 +Tegenrekening; 2 +Omschrijving
    pub check_double_mode: u8,
    pub filter_last_import: bool,
    pub case_convert_import: bool,
    /// a bank file chosen in another folder is also copied to the import folder
    pub import_copy: bool,
    /// 0 none, 1 copy, 2 move
    pub attachment_action: u8,
    pub color_neg: [u8; 3],
    pub color_pos: [u8; 3],
    pub color_amounts: bool,
    pub color_balances: bool,
    pub unknown_cat_text: String,
    pub auto_cat_import: bool,
    pub cat_allow_parents: bool,
    pub autocat_advanced: bool,
    /// after a category is given by hand, offer to add a criterion for it
    pub learn_offer: bool,
    pub expand_category: bool,
    pub expand_account: bool,
    pub expand_filter: bool,
    pub font_size: f32,
    pub row_spacing: f32,
    /// 0 right, 1 negative right and positive left
    pub amount_alignment: u8,
    pub budget_in: [u8; 3],
    pub budget_warning: [u8; 3],
    pub budget_out: [u8; 3],
    pub hidden_columns: Vec<usize>,
    pub column_order: Vec<usize>,
    pub column_widths: Vec<f32>,
    pub graph_type: u8,
    pub graph_period: u8,
    pub graph_text: bool,
    pub graph_percentage: bool,
    pub graph_settle: bool,
    pub graph_extra: bool,
    pub hide_info: Vec<String>,
    pub dark_mode: bool,
    /// the last administrations that were opened or saved, newest first (shown in Bestand)
    pub recent_files: Vec<String>,
    /// the last choices in Overzicht transacties
    pub tx_report: crate::tx_report::TxOpts,
    /// Inkomsten/Uitgaven: 0 Dag, 1 Week, 2 Maand, 3 Kwartaal, 4 Jaar
    pub io_period: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            file_name: String::new(),
            recent_files: Vec::new(),
            data_dir: String::new(),
            auto_open: true,
            edit_all_fields: false,
            edit_remarks: false,
            sort_desc: true,
            account_format: 0,
            double_click: 0,
            filter_posted: true,
            transfer_filter: 0,
            transfer_auto: false,
            transfer_days: 7,
            transfer_account: String::new(),
            check_double_mode: 1,
            filter_last_import: true,
            case_convert_import: false,
            import_copy: false,
            attachment_action: 0,
            color_neg: [0xff, 0, 0],
            color_pos: [0, 0, 0xff],
            color_amounts: true,
            color_balances: true,
            unknown_cat_text: "Onbekend".into(),
            auto_cat_import: true,
            cat_allow_parents: true,
            autocat_advanced: false,
            learn_offer: true,
            expand_category: false,
            expand_account: false,
            expand_filter: false,
            font_size: 13.0,
            row_spacing: 2.0,
            amount_alignment: 0,
            budget_in: [0xb2, 0xff, 0x66],
            budget_warning: [0xff, 0xff, 0x66],
            budget_out: [0xff, 0xb2, 0x66],
            hidden_columns: vec![20, 21, 22],
            column_order: (0..23).collect(),
            column_widths: Vec::new(),
            graph_type: 0,
            graph_period: 3,
            graph_text: false,
            graph_percentage: false,
            graph_settle: false,
            graph_extra: false,
            hide_info: Vec::new(),
            dark_mode: false,
            tx_report: Default::default(),
            io_period: 2,
        }
    }
}

/// The portable data folder: a folder named "data" next to the program or in one of its parent
/// folders (so a build in app\build\release finds the project's own data folder), holding
/// settings.json, Profiles, Backup and the administrations. Only used when it already holds
/// settings.json or a Profiles folder; otherwise settings.json goes next to the program and the rest in Documents.
pub fn portable_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors()
        .skip(1)
        .map(|d| d.join("data"))
        .find(|d| d.join("settings.json").is_file() || d.join("Profiles").is_dir())
}

/// settings.json in AppData, where it went before; also the fallback when the program folder is read-only.
fn appdata_path() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("BankTrans2").join("settings.json")
}

/// settings.json in AppData (where the first versions kept it).
pub fn appdata_settings() -> PathBuf {
    appdata_path()
}

/// The folder of BankTrans2.exe, if the program may write there (not so under Program Files).
pub fn program_dir() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    if dir.join("settings.json").is_file() {
        return Some(dir);
    }
    let probe = dir.join(".banktrans2-write-test");
    std::fs::write(&probe, b"").ok()?;
    let _ = std::fs::remove_file(&probe);
    Some(dir)
}

/// settings.json: in the portable data folder if there is one, else next to the program,
/// else (program folder read-only) in AppData.
pub fn path() -> PathBuf {
    if let Some(d) = portable_dir() {
        return d.join("settings.json");
    }
    program_dir().map(|d| d.join("settings.json")).unwrap_or_else(appdata_path)
}

/// Reads settings.json; the first time, settings saved in AppData by an older version are taken over.
pub fn load() -> Settings {
    let read = |p: PathBuf| std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok());
    let p = path();
    if p.is_file() {
        return read(p).unwrap_or_default();
    }
    read(appdata_path()).unwrap_or_default()
}

pub fn save(s: &Settings) {
    let p = path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(t) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(p, t);
    }
}

/// Documents\BankTrans2: where files go when the program folder is read-only.
pub fn documents_dir() -> PathBuf {
    dirs::document_dir().unwrap_or_else(|| PathBuf::from(".")).join("BankTrans2")
}

/// The Backup folder when none is set: in the portable data folder if there is one, else next to
/// the program, else (program folder read-only) Documents\BankTrans2\Backup.
pub fn default_backup_dir() -> PathBuf {
    if let Some(d) = portable_dir() {
        return d.join("Backup");
    }
    program_dir().unwrap_or_else(documents_dir).join("Backup")
}

/// The Import folder when none is set: the place to save bank files before importing them.
/// In the portable data folder if there is one, else next to the program, else Documents\BankTrans2\Import.
pub fn default_import_dir() -> PathBuf {
    if let Some(d) = portable_dir() {
        return d.join("Import");
    }
    program_dir().unwrap_or_else(documents_dir).join("Import")
}

/// The Administraties folder (.bt2 files): in the portable data folder if there is one, else next
/// to the program, else (program folder read-only) Documents\BankTrans2\Administraties.
pub fn default_admin_dir() -> PathBuf {
    if let Some(d) = portable_dir() {
        return d;
    }
    program_dir().unwrap_or_else(documents_dir).join("Administraties")
}

/// The Bijlagen (attachments) folder when none is set: like the Backup folder, next to the program
/// or (program folder read-only) in Documents\BankTrans2.
pub fn default_attachment_dir() -> PathBuf {
    if let Some(d) = portable_dir() {
        return d.join("Bijlagen");
    }
    program_dir().unwrap_or_else(documents_dir).join("Bijlagen")
}

pub fn default_data_dir() -> PathBuf {
    if let Some(d) = portable_dir() {
        return d;
    }
    dirs::document_dir().unwrap_or_else(|| PathBuf::from(".")).join("BankTrans2")
}
