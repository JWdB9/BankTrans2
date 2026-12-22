//! Import profiles ("importformaten"): one XML file per bank format in the Profiles folder.
//! The XML layout is the one of the original's ImportFormatDef.xml, so old files can be dropped in.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    None,
    Account,
    PostedDate,
    InterestDate,
    Description,
    Amount,
    Currency,
    RefAccount,
    RefAccountName,
    RefAccountBic,
    BankType,
    BankCode,
    Remarks,
    CreditDebit,
    Category,
    Attachment,
}

impl Target {
    pub const ALL: [Target; 16] = [
        Target::Account,
        Target::InterestDate,
        Target::Description,
        Target::RefAccount,
        Target::RefAccountBic,
        Target::RefAccountName,
        Target::Amount,
        Target::Currency,
        Target::Category,
        Target::Remarks,
        Target::PostedDate,
        Target::BankType,
        Target::BankCode,
        Target::Attachment,
        Target::CreditDebit,
        Target::None,
    ];
    pub fn xml(self) -> &'static str {
        match self {
            Target::None => "",
            Target::Account => "Account",
            Target::PostedDate => "PostedDate",
            Target::InterestDate => "InterestDate",
            Target::Description => "Description",
            Target::Amount => "Amount",
            Target::Currency => "Currency",
            Target::RefAccount => "RefAccount",
            Target::RefAccountName => "RefAccountName",
            Target::RefAccountBic => "RefAccountBIC",
            Target::BankType => "Type",
            Target::BankCode => "Code",
            Target::Remarks => "Remarks",
            Target::CreditDebit => "CreditDebit",
            Target::Category => "Category",
            Target::Attachment => "Attachment",
        }
    }
    /// The Dutch label shown in the profile window (same list as the original's mapping box).
    pub fn label(self) -> &'static str {
        match self {
            Target::None => "-Niet toegewezen-",
            Target::Account => "Rekening",
            Target::PostedDate => "Boekingsdatum",
            Target::InterestDate => "Rentedatum",
            Target::Description => "Omschrijving",
            Target::Amount => "Bedrag",
            Target::Currency => "Valuta",
            Target::RefAccount => "Tegenrekening",
            Target::RefAccountName => "Ten name van",
            Target::RefAccountBic => "Tegenrekening BIC",
            Target::BankType => "Banktype",
            Target::BankCode => "Bankcode",
            Target::Remarks => "Opmerkingen",
            Target::CreditDebit => "Af/Bij",
            Target::Category => "Categorie",
            Target::Attachment => "Bijlage",
        }
    }
    pub fn from_xml(s: &str) -> Target {
        match s.trim().to_lowercase().as_str() {
            "account" => Target::Account,
            "posteddate" => Target::PostedDate,
            "interestdate" => Target::InterestDate,
            "description" => Target::Description,
            "amount" => Target::Amount,
            "currency" => Target::Currency,
            "refaccount" => Target::RefAccount,
            "refaccountname" => Target::RefAccountName,
            "refaccountbic" => Target::RefAccountBic,
            "type" => Target::BankType,
            "code" => Target::BankCode,
            "remarks" => Target::Remarks,
            "creditdebit" => Target::CreditDebit,
            "category" => Target::Category,
            "attachment" => Target::Attachment,
            _ => Target::None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Column {
    pub name: String,
    pub target: Target,
    pub prefix: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Delimited,
    Xlsx,
}

#[derive(Clone, Debug)]
pub struct Profile {
    pub name: String,
    pub version: String,
    pub kind: Kind,
    pub date_format: String,
    pub delimiter: char,
    pub decimal: char,
    pub quote: char,
    pub debit: String,
    pub skip_lines: usize,
    pub select_account: bool,
    pub columns: Vec<Column>,
    /// The file it was read from.
    pub file: Option<PathBuf>,
    /// Shipped with the program (shown normal); own profiles are shown bold.
    pub builtin: bool,
}

impl Default for Profile {
    fn default() -> Self {
        Profile {
            name: String::new(),
            version: String::new(),
            kind: Kind::Delimited,
            date_format: "dd-MM-yyyy".into(),
            delimiter: ';',
            decimal: ',',
            quote: '"',
            debit: String::new(),
            skip_lines: 0,
            select_account: false,
            columns: Vec::new(),
            file: None,
            builtin: false,
        }
    }
}

impl Profile {
    pub fn has_header(&self) -> bool {
        self.columns.iter().any(|c| !c.name.trim().is_empty())
    }
    /// The file has an Af/Bij column, but this format does nothing with it: expenses would be read as income.
    pub fn ignores_sign(&self) -> bool {
        self.columns.iter().any(|c| crate::dialogs::guess_target(&c.name.trim().to_lowercase()) == Target::CreditDebit && (c.target == Target::None || (c.target == Target::CreditDebit && self.debit.is_empty())))
    }
    pub fn needs_account(&self) -> bool {
        self.select_account || !self.columns.iter().any(|c| c.target == Target::Account)
    }
    pub fn title(&self) -> String {
        if self.version.is_empty() { self.name.clone() } else { format!("{} ({})", self.name, self.version) }
    }
    pub fn file_name(&self) -> String {
        let base: String = format!("{} {}", self.name, self.version)
            .trim()
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' })
            .collect();
        format!("{}.xml", base.trim().replace(' ', "_"))
    }
}

fn text_of(node: roxmltree::Node, tag: &str) -> Option<String> {
    node.children().find(|n| n.has_tag_name(tag)).map(|n| n.text().unwrap_or("").to_string())
}

fn delim_from(s: &str) -> char {
    match s {
        "\\t" | "\t" | "tab" => '\t',
        "" => ';',
        s => s.chars().next().unwrap_or(';'),
    }
}

/// Read every <importformat> in an XML text.
pub fn parse_xml(text: &str, file: Option<&Path>, builtin: bool) -> Result<Vec<Profile>, String> {
    let text = text.trim_start_matches('\u{feff}');
    let doc = roxmltree::Document::parse(text).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for f in doc.descendants().filter(|n| n.has_tag_name("importformat")) {
        let kind = match text_of(f, "type").unwrap_or_default().to_lowercase().as_str() {
            "xlsx" | "excel" => Kind::Xlsx,
            _ => Kind::Delimited,
        };
        let mut columns = Vec::new();
        if let Some(cols) = f.children().find(|n| n.has_tag_name("columns")) {
            for c in cols.children().filter(|n| n.has_tag_name("column")) {
                columns.push(Column {
                    name: text_of(c, "name").unwrap_or_default(),
                    target: Target::from_xml(&text_of(c, "mapping").unwrap_or_default()),
                    prefix: text_of(c, "prefix").unwrap_or_default(),
                });
            }
        }
        let decimal = text_of(f, "decimal").unwrap_or_default();
        let quote = text_of(f, "quote").unwrap_or_default();
        out.push(Profile {
            name: text_of(f, "name").unwrap_or_default().trim().to_string(),
            version: text_of(f, "version").unwrap_or_default().trim().to_string(),
            kind,
            date_format: text_of(f, "dateformat").unwrap_or_else(|| "dd-MM-yyyy".into()).trim().to_string(),
            delimiter: delim_from(&text_of(f, "delimiter").unwrap_or_default()),
            decimal: decimal.chars().next().unwrap_or(','),
            quote: quote.chars().next().unwrap_or('"'),
            debit: text_of(f, "debitchar").unwrap_or_default().trim().to_string(),
            skip_lines: text_of(f, "skiplines").and_then(|s| s.trim().parse().ok()).unwrap_or(0),
            select_account: text_of(f, "selectaccount").is_some_and(|s| s.trim() == "1"),
            columns,
            file: file.map(|p| p.to_path_buf()),
            builtin,
        });
    }
    Ok(out)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn to_xml(p: &Profile) -> String {
    to_xml_all(std::slice::from_ref(p))
}

/// Several profiles in one file (same layout as the original's ImportFormatDef.xml); used for backups.
pub fn to_xml_all(list: &[Profile]) -> String {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<importformats>\n");
    for p in list {
        s.push_str(&format_one(p));
    }
    s.push_str("</importformats>\n");
    s
}

fn format_one(p: &Profile) -> String {
    let mut s = String::new();
    s.push_str("    <importformat>\n");
    s.push_str(&format!("        <name>{}</name>\n", esc(&p.name)));
    s.push_str(&format!("        <version>{}</version>\n", esc(&p.version)));
    s.push_str(&format!("        <type>{}</type>\n", if p.kind == Kind::Xlsx { "XLSX" } else { "delimited" }));
    s.push_str(&format!("        <dateformat>{}</dateformat>\n", esc(&p.date_format)));
    if p.kind == Kind::Delimited {
        let d = if p.delimiter == '\t' { "\\t".to_string() } else { p.delimiter.to_string() };
        s.push_str(&format!("        <delimiter>{}</delimiter>\n", esc(&d)));
        s.push_str(&format!("        <decimal>{}</decimal>\n", esc(&p.decimal.to_string())));
        if p.quote != '"' {
            s.push_str(&format!("        <quote>{}</quote>\n", esc(&p.quote.to_string())));
        }
    }
    if p.select_account {
        s.push_str("        <selectaccount>1</selectaccount>\n");
    }
    if p.skip_lines > 0 {
        s.push_str(&format!("        <skiplines>{}</skiplines>\n", p.skip_lines));
    }
    if !p.debit.is_empty() {
        s.push_str(&format!("        <debitchar>{}</debitchar>\n", esc(&p.debit)));
    }
    s.push_str("        <columns>\n");
    for c in &p.columns {
        s.push_str("            <column>\n");
        if !c.name.is_empty() {
            s.push_str(&format!("                <name>{}</name>\n", esc(&c.name)));
        }
        if c.target != Target::None {
            s.push_str(&format!("                <mapping>{}</mapping>\n", c.target.xml()));
        }
        if !c.prefix.is_empty() {
            s.push_str(&format!("                <prefix>{}</prefix>\n", esc(&c.prefix)));
        }
        s.push_str("            </column>\n");
    }
    s.push_str("        </columns>\n    </importformat>\n");
    s
}

pub fn shipped() -> Vec<Profile> {
    let mut v = parse_xml(include_str!("../assets/BankFormats.xml"), None, true).unwrap_or_default();
    v.extend(parse_xml(include_str!("../assets/BuiltinFormats.xml"), None, true).unwrap_or_default());
    v
}

/// The Profiles folder: an existing "Profiles" next to the program, then "Profiles" in the portable
/// data folder (see settings::portable_dir), then a new "Profiles" next to the program when that
/// folder can be written, otherwise Documents/BankTrans2/Profiles.
pub fn folder() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("Profiles");
            if p.is_dir() {
                return p;
            }
        }
    }
    if let Some(d) = crate::settings::portable_dir() {
        return d.join("Profiles");
    }
    let documents = crate::settings::documents_dir().join("Profiles");
    let Some(dir) = crate::settings::program_dir() else { return documents };
    let p = dir.join("Profiles");
    // first start next to the program: take over the profiles an older version kept in Documents
    if !p.exists() && documents.is_dir() && std::fs::create_dir_all(&p).is_ok() {
        if let Ok(entries) = std::fs::read_dir(&documents) {
            for e in entries.flatten() {
                if e.path().is_file() {
                    let _ = std::fs::copy(e.path(), p.join(e.file_name()));
                }
            }
        }
    }
    p
}

/// Shipped profiles are written into the folder once (marked in "shipped.txt"), so they can be seen and changed there.
pub fn load_all(dir: &Path, write_defaults: bool) -> (Vec<Profile>, Vec<String>) {
    let mut errors = Vec::new();
    let shipped_list = shipped();
    if write_defaults && std::fs::create_dir_all(dir).is_ok() {
        let marker = dir.join("shipped.txt");
        let done = std::fs::read_to_string(&marker).unwrap_or_default();
        let mut names: Vec<String> = done.lines().map(|s| s.to_string()).collect();
        for p in &shipped_list {
            let f = p.file_name();
            if !names.contains(&f) {
                let _ = std::fs::write(dir.join(&f), to_xml(p));
                names.push(f);
            }
        }
        let _ = std::fs::write(&marker, names.join("\n"));
    }
    let shipped_files: Vec<String> = shipped_list.iter().map(|p| p.file_name()).collect();
    let mut out: Vec<Profile> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        let mut files: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("xml"))).collect();
        files.sort();
        for f in files {
            match std::fs::read_to_string(&f) {
                Ok(t) => match parse_xml(&t, Some(&f), false) {
                    Ok(mut ps) => {
                        let fname = f.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                        for p in &mut ps {
                            p.builtin = shipped_files.contains(&fname) && ps_len_one(&fname);
                        }
                        out.extend(ps);
                    }
                    Err(e) => errors.push(format!("{}: {}", f.display(), e)),
                },
                Err(e) => errors.push(format!("{}: {}", f.display(), e)),
            }
        }
    }
    if out.is_empty() {
        out = shipped_list;
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.version.cmp(&b.version)));
    (out, errors)
}

fn ps_len_one(_f: &str) -> bool {
    true
}

pub fn save(dir: &Path, p: &mut Profile) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = match &p.file {
        Some(f) => f.clone(),
        None => dir.join(p.file_name()),
    };
    std::fs::write(&path, to_xml(p)).map_err(|e| e.to_string())?;
    p.file = Some(path);
    Ok(())
}
