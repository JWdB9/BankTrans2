//! The administration: transactions, categories, accounts, transaction types, budgets.
//! Field list and order match the transactions in BankTrans files.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const SPLIT_REST: &str = "Nog toe te wijzen";

pub fn base_date() -> NaiveDate {
    NaiveDate::from_ymd_opt(1900, 1, 1).unwrap()
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Split {
    pub category: String,
    pub remarks: String,
    pub amount: f64,
    /// An "extra" category: always the full amount, on top of the split.
    pub extra: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Transaction {
    pub id: u32,
    pub account: String,
    pub interest_date: NaiveDate,
    pub posted_date: NaiveDate,
    pub description: String,
    pub ref_account: String,
    pub ref_name: String,
    #[serde(default)]
    pub ref_bic: String,
    pub amount: f64,
    pub currency: String,
    pub bank_type: String,
    pub bank_code: String,
    pub remarks: String,
    #[serde(default)]
    pub attachment: String,
    #[serde(default)]
    pub splits: Vec<Split>,
    #[serde(default)]
    pub transfer: bool,
    #[serde(default)]
    pub manual: bool,
    #[serde(default)]
    pub last_import: bool,
}

impl Default for Transaction {
    fn default() -> Self {
        Transaction {
            id: 0,
            account: String::new(),
            interest_date: base_date(),
            posted_date: base_date(),
            description: String::new(),
            ref_account: String::new(),
            ref_name: String::new(),
            ref_bic: String::new(),
            amount: 0.0,
            currency: "EUR".into(),
            bank_type: String::new(),
            bank_code: String::new(),
            remarks: String::new(),
            attachment: String::new(),
            splits: Vec::new(),
            transfer: false,
            manual: false,
            last_import: false,
        }
    }
}

impl Transaction {
    pub fn main_splits(&self) -> impl Iterator<Item = &Split> {
        self.splits.iter().filter(|s| !s.extra)
    }
    pub fn extra_splits(&self) -> impl Iterator<Item = &Split> {
        self.splits.iter().filter(|s| s.extra)
    }
    /// Text in the Categorie column (rules from the help, chapter "Splitsen transactie").
    pub fn category_text(&self) -> String {
        let mains: Vec<&Split> = self.main_splits().collect();
        let extra = self.extra_splits().next().is_some();
        let base = match mains.len() {
            0 => String::new(),
            1 => mains[0].category.clone(),
            _ => "Gesplitst".to_string(),
        };
        if extra && !base.is_empty() {
            format!("{base} en extra")
        } else {
            base
        }
    }
    pub fn single_category(&self) -> Option<&str> {
        let mains: Vec<&Split> = self.main_splits().collect();
        if mains.len() == 1 {
            Some(mains[0].category.as_str())
        } else {
            None
        }
    }
    pub fn set_category(&mut self, cat: &str) {
        let extras: Vec<Split> = self.splits.iter().filter(|s| s.extra).cloned().collect();
        self.splits.clear();
        if !cat.is_empty() {
            self.splits.push(Split { category: cat.to_string(), remarks: String::new(), amount: self.amount, extra: false });
            self.splits.extend(extras);
        }
    }
    pub fn clear_category(&mut self) {
        self.splits.clear();
        self.manual = false;
    }
    /// The field used for the date filter.
    pub fn filter_date(&self, posted: bool) -> NaiveDate {
        if posted { self.posted_date } else { self.interest_date }
    }
    /// Make the split amounts add up to the total: the rest goes to a "Nog toe te wijzen" line.
    pub fn normalize_splits(&mut self) {
        let mut mains: Vec<Split> = Vec::new();
        let extras: Vec<Split> = self.splits.iter().filter(|s| s.extra && !(s.category.is_empty() && s.remarks.is_empty())).cloned().collect();
        for s in self.splits.iter().filter(|s| !s.extra) {
            if s.remarks == SPLIT_REST {
                continue;
            }
            if s.category.is_empty() && s.remarks.is_empty() && (s.amount == 0.0 || (s.amount - self.amount).abs() < 0.005) {
                continue;
            }
            mains.push(s.clone());
        }
        if mains.len() == 1 && mains[0].remarks.is_empty() {
            mains[0].amount = self.amount;
        }
        if !mains.is_empty() {
            let sum: f64 = mains.iter().map(|s| s.amount).sum();
            let rest = round2(self.amount - sum);
            if rest.abs() >= 0.005 {
                mains.push(Split { category: String::new(), remarks: SPLIT_REST.into(), amount: rest, extra: false });
            }
        }
        self.splits = mains;
        if !self.splits.is_empty() {
            self.splits.extend(extras);
        }
    }
}

pub fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Op {
    #[default]
    Of,
    En,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Field {
    #[default]
    Standard,
    AllText,
    Description,
    Remarks,
    RefAccount,
    RefName,
    BankType,
    BankCode,
    Account,
    Amount,
    InterestDate,
    PostedDate,
}

impl Field {
    pub const ALL: [Field; 12] = [
        Field::Standard,
        Field::AllText,
        Field::Description,
        Field::Remarks,
        Field::RefAccount,
        Field::RefName,
        Field::BankType,
        Field::BankCode,
        Field::Account,
        Field::Amount,
        Field::InterestDate,
        Field::PostedDate,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Field::Standard => "Standaard velden",
            Field::AllText => "Alle tekstvelden",
            Field::Description => "Omschrijving",
            Field::Remarks => "Opmerkingen",
            Field::RefAccount => "Tegenrekening",
            Field::RefName => "Ten name van",
            Field::BankType => "Banktype",
            Field::BankCode => "Bankcode",
            Field::Account => "Rekening",
            Field::Amount => "Bedrag",
            Field::InterestDate => "Rentedatum",
            Field::PostedDate => "Boekingsdatum",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Cond {
    #[default]
    Contains,
    NotContains,
    Equal,
    NotEqual,
    Regex,
    NotRegex,
    Wildcard,
    NotWildcard,
    Less,
    LessEq,
    Greater,
    GreaterEq,
}

impl Cond {
    pub const ALL: [Cond; 12] = [
        Cond::Contains,
        Cond::NotContains,
        Cond::Equal,
        Cond::NotEqual,
        Cond::Regex,
        Cond::NotRegex,
        Cond::Wildcard,
        Cond::NotWildcard,
        Cond::Less,
        Cond::LessEq,
        Cond::Greater,
        Cond::GreaterEq,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Cond::Contains => "Bevat",
            Cond::NotContains => "Bevat niet",
            Cond::Equal => "Gelijk",
            Cond::NotEqual => "Niet gelijk",
            Cond::Regex => "Gelijk met RegExp",
            Cond::NotRegex => "Niet gelijk met RegExp",
            Cond::Wildcard => "Gelijk met wildcards",
            Cond::NotWildcard => "Niet gelijk met wildcards",
            Cond::Less => "Kleiner dan",
            Cond::LessEq => "Kleiner of gelijk aan",
            Cond::Greater => "Groter dan",
            Cond::GreaterEq => "Groter of gelijk aan",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Criterion {
    pub term: String,
    #[serde(default)]
    pub op: Op,
    #[serde(default)]
    pub field: Field,
    #[serde(default)]
    pub cond: Cond,
    /// Rows with the same non-zero group number are evaluated together first.
    #[serde(default)]
    pub group: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Category {
    pub name: String,
    pub parent: Option<usize>,
    #[serde(default)]
    pub criteria: Vec<Criterion>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Account {
    pub number: String,
    pub description: String,
    pub start_balance: f64,
    /// 0 = Betaalrekening, 1 = Spaarrekening
    pub kind: u8,
    #[serde(default)]
    pub website: String,
    #[serde(default)]
    pub archive_dir: String,
    #[serde(default)]
    pub archive_datetime: bool,
    /// false = copy, true = move
    #[serde(default)]
    pub archive_move: bool,
    /// Columns shown in "Specificatie", in order: 0 Omschrijving, 1 Opmerkingen, 2 Ten name van
    #[serde(default = "default_spec")]
    pub spec: Vec<u8>,
    /// Official balance on 31 December per year (from the bank's year-end statement), see year_end.rs
    #[serde(default)]
    pub year_ends: std::collections::BTreeMap<i32, f64>,
}

fn default_spec() -> Vec<u8> {
    vec![0, 2, 1]
}

impl Account {
    pub fn new(number: &str) -> Account {
        Account {
            number: number.to_string(),
            description: String::new(),
            start_balance: 0.0,
            kind: 0,
            website: String::new(),
            archive_dir: String::new(),
            archive_datetime: false,
            archive_move: false,
            spec: default_spec(),
            year_ends: Default::default(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct TransType {
    pub name: String,
    pub codes: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BudgetKind {
    #[default]
    Unknown,
    Af,
    Bij,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct BudgetLine {
    pub kind: BudgetKind,
    pub months: [f64; 12],
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Budget {
    pub year: i32,
    pub description: String,
    pub warning_pct: f64,
    #[serde(default)]
    pub accounts: Vec<String>,
    pub lines: HashMap<String, BudgetLine>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub enum CatFilter {
    #[default]
    None,
    Blank,
    Manual,
    One(String),
    Tree,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub enum AccFilter {
    #[default]
    None,
    One(String),
    Tree,
}

/// Three-state filter on the transfer mark.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tri {
    #[default]
    Any,
    Only,
    Exclude,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Filter {
    /// 0 Handmatig, 1 Huidige week, 2 Huidige maand, 3 Huidige jaar, 4 Vorige week, 5 Vorige maand, 6 Vorig jaar
    pub period: u8,
    pub date_from: Option<NaiveDate>,
    pub date_to: Option<NaiveDate>,
    pub dates_linked: bool,
    pub amount_from: Option<f64>,
    pub amount_to: Option<f64>,
    /// 0 "..", 1 "=", 2 "of"
    pub amount_link: u8,
    pub ref_account: String,
    pub text: String,
    pub category: CatFilter,
    #[serde(default)]
    pub tree_categories: Vec<String>,
    pub account: AccFilter,
    #[serde(default)]
    pub tree_accounts: Vec<String>,
    pub ttype: Option<String>,
    pub transfer: Tri,
    pub last_import: bool,
    /// Only transactions with these ids (used by the attachment check), not saved.
    #[serde(skip)]
    pub only_ids: Option<HashSet<u32>>,
}

impl Default for Filter {
    fn default() -> Self {
        Filter {
            period: 0,
            date_from: None,
            date_to: None,
            dates_linked: false,
            amount_from: None,
            amount_to: None,
            amount_link: 0,
            ref_account: String::new(),
            text: String::new(),
            category: CatFilter::None,
            tree_categories: Vec::new(),
            account: AccFilter::None,
            tree_accounts: Vec::new(),
            ttype: None,
            transfer: Tri::Any,
            last_import: false,
            only_ids: None,
        }
    }
}

impl Filter {
    pub fn is_active(&self) -> bool {
        let mut d = Filter::default();
        d.transfer = self.transfer;
        let mut me = self.clone();
        me.only_ids = None;
        me.transfer = self.transfer;
        me != d || self.transfer != Tri::Any || self.only_ids.is_some()
    }
    /// Only date and/or account set (needed for the balance graphs).
    pub fn only_date_account(&self) -> bool {
        self.amount_from.is_none()
            && self.amount_to.is_none()
            && self.ref_account.is_empty()
            && self.text.is_empty()
            && self.category == CatFilter::None
            && self.ttype.is_none()
            && self.transfer == Tri::Any
            && !self.last_import
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SavedFilter {
    pub name: String,
    pub filter: Filter,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Admin {
    pub format: String,
    pub transactions: Vec<Transaction>,
    pub categories: Vec<Category>,
    pub accounts: Vec<Account>,
    pub types: Vec<TransType>,
    #[serde(default)]
    pub filters: Vec<SavedFilter>,
    #[serde(default)]
    pub budgets: Vec<Budget>,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub import_dir: String,
    #[serde(default)]
    pub backup_dir: String,
    #[serde(default)]
    pub attachment_dir: String,
    #[serde(default)]
    pub join_descriptions: bool,
    #[serde(default)]
    pub last_filter: Option<Filter>,
    #[serde(default)]
    pub next_id: u32,
}

impl Admin {
    pub fn new_default() -> Admin {
        let mut a = Admin { format: "BankTrans2 1".into(), next_id: 1, ..Default::default() };
        a.categories = parse_defcat(include_str!("../assets/categories.txt"));
        a.types = parse_transtypes(include_str!("../assets/types.txt"));
        a
    }

    pub fn alloc_id(&mut self) -> u32 {
        if self.next_id == 0 {
            self.next_id = self.transactions.iter().map(|t| t.id).max().unwrap_or(0) + 1;
        }
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn account_mut(&mut self, number: &str) -> &mut Account {
        if let Some(i) = self.accounts.iter().position(|a| a.number == number) {
            &mut self.accounts[i]
        } else {
            self.accounts.push(Account::new(number));
            self.accounts.sort_by(|a, b| a.number.cmp(&b.number));
            let i = self.accounts.iter().position(|a| a.number == number).unwrap();
            &mut self.accounts[i]
        }
    }

    pub fn ensure_accounts(&mut self) {
        let nums: Vec<String> = self.transactions.iter().map(|t| t.account.clone()).collect();
        for n in nums {
            if !n.is_empty() && !self.accounts.iter().any(|a| a.number == n) {
                self.accounts.push(Account::new(&n));
            }
        }
        self.accounts.sort_by(|a, b| a.number.cmp(&b.number));
    }

    // ---- categories ----
    pub fn children(&self, parent: Option<usize>) -> Vec<usize> {
        (0..self.categories.len()).filter(|&i| self.categories[i].parent == parent).collect()
    }
    /// "Rekeningen" and "Filters" at the top of the categories: folders of the old program's tree that
    /// came along with the import. They are not categories; the real lists are kept separately.
    pub fn is_old_folder(&self, c: usize) -> bool {
        let x = &self.categories[c];
        x.parent.is_none() && matches!(x.name.to_lowercase().as_str(), "rekeningen" | "filters")
    }
    pub fn cat_index(&self, name: &str) -> Option<usize> {
        self.categories.iter().position(|c| c.name.eq_ignore_ascii_case(name))
    }
    pub fn has_children(&self, i: usize) -> bool {
        self.categories.iter().any(|c| c.parent == Some(i))
    }
    pub fn depth(&self, i: usize) -> usize {
        let mut d = 0;
        let mut p = self.categories[i].parent;
        while let Some(x) = p {
            d += 1;
            p = self.categories[x].parent;
        }
        d
    }
    /// The category and everything under it, by name.
    pub fn descendants(&self, name: &str) -> HashSet<String> {
        let mut out = HashSet::new();
        if let Some(i) = self.cat_index(name) {
            let mut stack = vec![i];
            while let Some(x) = stack.pop() {
                out.insert(self.categories[x].name.to_lowercase());
                stack.extend(self.children(Some(x)));
            }
        } else {
            out.insert(name.to_lowercase());
        }
        out
    }
    /// Tree order (depth first) of all categories with their depth.
    pub fn tree_order(&self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        fn walk(a: &Admin, parent: Option<usize>, depth: usize, out: &mut Vec<(usize, usize)>) {
            for c in a.children(parent) {
                out.push((c, depth));
                walk(a, Some(c), depth + 1, out);
            }
        }
        walk(self, None, 0, &mut out);
        out
    }
    /// Ancestor of a category at a given level (0 = top).
    pub fn ancestor_at(&self, name: &str, level: usize) -> Option<String> {
        let i = self.cat_index(name)?;
        let mut chain = vec![i];
        let mut p = self.categories[i].parent;
        while let Some(x) = p {
            chain.push(x);
            p = self.categories[x].parent;
        }
        chain.reverse();
        let x = chain.get(level).or(chain.last())?;
        Some(self.categories[*x].name.clone())
    }
    /// Adds the categories of another administration that are missing here, at the same place in the tree,
    /// with their criteria. A category that exists here stays as it is; only when it has no criteria it gets
    /// the other one's. Returns (added, given criteria).
    pub fn merge_categories(&mut self, from: &Admin) -> (usize, usize) {
        let (mut added, mut filled) = (0, 0);
        let mut skip: HashSet<usize> = HashSet::new();
        // tree_order gives a parent before its children
        for (c, _) in from.tree_order() {
            let other = &from.categories[c];
            if from.is_old_folder(c) || other.parent.is_some_and(|p| skip.contains(&p)) {
                skip.insert(c);
                continue;
            }
            if let Some(i) = self.cat_index(&other.name) {
                if self.categories[i].criteria.is_empty() && !other.criteria.is_empty() {
                    self.categories[i].criteria = other.criteria.clone();
                    filled += 1;
                }
                continue;
            }
            let parent = other.parent.and_then(|p| self.cat_index(&from.categories[p].name));
            if let Ok(i) = self.add_category(parent, &other.name) {
                self.categories[i].criteria = other.criteria.clone();
                added += 1;
            }
        }
        (added, filled)
    }
    pub fn add_category(&mut self, parent: Option<usize>, name: &str) -> Result<usize, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Er is geen naam ingegeven.".into());
        }
        if self.cat_index(name).is_some() {
            return Err(format!("De categorie '{name}' bestaat al."));
        }
        self.categories.push(Category { name: name.to_string(), parent, criteria: Vec::new() });
        Ok(self.categories.len() - 1)
    }
    pub fn rename_category(&mut self, i: usize, name: &str) -> Result<(), String> {
        let name = name.trim().to_string();
        if name.is_empty() {
            return Err("Er is geen naam ingegeven.".into());
        }
        if let Some(j) = self.cat_index(&name) {
            if j != i {
                return Err(format!("De categorie '{name}' bestaat al."));
            }
        }
        let old = self.categories[i].name.clone();
        self.categories[i].name = name.clone();
        for t in &mut self.transactions {
            for s in &mut t.splits {
                if s.category == old {
                    s.category = name.clone();
                }
            }
        }
        for b in &mut self.budgets {
            if let Some(l) = b.lines.remove(&old) {
                b.lines.insert(name.clone(), l);
            }
        }
        Ok(())
    }
    pub fn delete_category(&mut self, i: usize) {
        let names = self.descendants(&self.categories[i].name.clone());
        for t in &mut self.transactions {
            let before = t.splits.len();
            t.splits.retain(|s| !names.contains(&s.category.to_lowercase()));
            if t.splits.len() != before {
                t.normalize_splits();
                if t.splits.is_empty() {
                    t.manual = false;
                }
            }
        }
        // remove indices, fix parents
        let mut remove: Vec<usize> = (0..self.categories.len()).filter(|&x| names.contains(&self.categories[x].name.to_lowercase())).collect();
        remove.sort_unstable();
        let map: Vec<Option<usize>> = {
            let mut m = Vec::with_capacity(self.categories.len());
            let mut shift = 0;
            for x in 0..self.categories.len() {
                if remove.binary_search(&x).is_ok() {
                    shift += 1;
                    m.push(None);
                } else {
                    m.push(Some(x - shift));
                }
            }
            m
        };
        let old = std::mem::take(&mut self.categories);
        for (x, mut c) in old.into_iter().enumerate() {
            if map[x].is_some() {
                c.parent = c.parent.and_then(|p| map[p]);
                self.categories.push(c);
            }
        }
    }
    pub fn move_category(&mut self, i: usize, up: bool) {
        let sib = self.children(self.categories[i].parent);
        let pos = sib.iter().position(|&x| x == i).unwrap_or(0);
        let other = if up {
            if pos == 0 { return; }
            sib[pos - 1]
        } else {
            if pos + 1 >= sib.len() { return; }
            sib[pos + 1]
        };
        self.swap_categories(i, other);
    }
    fn swap_categories(&mut self, a: usize, b: usize) {
        self.categories.swap(a, b);
        for c in &mut self.categories {
            c.parent = c.parent.map(|p| if p == a { b } else if p == b { a } else { p });
        }
    }
    pub fn set_parent(&mut self, i: usize, parent: Option<usize>) {
        // no cycles
        let mut p = parent;
        while let Some(x) = p {
            if x == i {
                return;
            }
            p = self.categories[x].parent;
        }
        self.categories[i].parent = parent;
    }
    pub fn sort_children(&mut self, parent: Option<usize>) {
        let mut sib = self.children(parent);
        // selection sort by swapping positions
        for k in 0..sib.len() {
            let mut best = k;
            for j in k + 1..sib.len() {
                if self.categories[sib[j]].name.to_lowercase() < self.categories[sib[best]].name.to_lowercase() {
                    best = j;
                }
            }
            if best != k {
                let (a, b) = (sib[k], sib[best]);
                self.swap_categories(a, b);
                sib = self.children(parent);
            }
        }
    }

    // ---- types ----
    pub fn type_of(&self, t: &Transaction) -> String {
        let bt = t.bank_type.trim();
        let bc = t.bank_code.trim();
        for ty in &self.types {
            for c in &ty.codes {
                let c = c.trim();
                if c.is_empty() {
                    continue;
                }
                if c.eq_ignore_ascii_case(bt) || c.eq_ignore_ascii_case(bc) {
                    return ty.name.clone();
                }
            }
            if !bt.is_empty() && ty.name.eq_ignore_ascii_case(bt) {
                return ty.name.clone();
            }
        }
        String::new()
    }

    /// Balance per account and the total balance (without transfers) after each transaction, by interest date.
    pub fn balances(&self) -> HashMap<u32, (f64, f64)> {
        let mut order: Vec<usize> = (0..self.transactions.len()).collect();
        order.sort_by(|&a, &b| {
            let (x, y) = (&self.transactions[a], &self.transactions[b]);
            x.interest_date.cmp(&y.interest_date).then(x.id.cmp(&y.id))
        });
        let mut acc: HashMap<&str, f64> = self.accounts.iter().map(|a| (a.number.as_str(), a.start_balance)).collect();
        let mut total: f64 = self.accounts.iter().map(|a| a.start_balance).sum();
        let mut out = HashMap::new();
        for i in order {
            let t = &self.transactions[i];
            let e = acc.entry(t.account.as_str()).or_insert(0.0);
            *e += t.amount;
            if !t.transfer {
                total += t.amount;
            }
            out.insert(t.id, (round2(*e), round2(total)));
        }
        out
    }

    pub fn account_balance(&self, number: &str, until: Option<NaiveDate>, posted: bool) -> f64 {
        let start = self.accounts.iter().find(|a| a.number == number).map(|a| a.start_balance).unwrap_or(0.0);
        start
            + self
                .transactions
                .iter()
                .filter(|t| t.account == number && until.is_none_or(|d| t.filter_date(posted) <= d))
                .map(|t| t.amount)
                .sum::<f64>()
    }

    pub fn total_balance(&self) -> f64 {
        round2(self.accounts.iter().map(|a| a.start_balance).sum::<f64>() + self.transactions.iter().filter(|t| !t.transfer).map(|t| t.amount).sum::<f64>())
    }
}

/// `defcat.txt`: "level;name" lines, level 1 = top.
pub fn parse_defcat(text: &str) -> Vec<Category> {
    let mut out: Vec<Category> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for line in text.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        let Some((lvl, name)) = line.split_once(';') else { continue };
        let Ok(lvl) = lvl.trim().parse::<usize>() else { continue };
        if lvl == 0 || name.trim().is_empty() {
            continue;
        }
        stack.truncate(lvl - 1);
        let parent = stack.last().copied();
        out.push(Category { name: name.trim().to_string(), parent, criteria: Vec::new() });
        stack.push(out.len() - 1);
    }
    out
}

/// `transtype.txt`: "type;code;code..." lines.
pub fn parse_transtypes(text: &str) -> Vec<TransType> {
    text.lines()
        .filter_map(|l| {
            let mut parts = l.trim().split(';');
            let name = parts.next()?.trim().to_string();
            if name.is_empty() {
                return None;
            }
            Some(TransType { name, codes: parts.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect() })
        })
        .collect()
}

// ---- formatting ----

pub fn fmt_amount(v: f64) -> String {
    let neg = v < -0.0049;
    let cents = (v.abs() * 100.0).round() as i64;
    let int = cents / 100;
    let frac = cents % 100;
    let s = int.to_string();
    let mut grouped = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(ch);
    }
    format!("{}{},{:02}", if neg { "-" } else { "" }, grouped, frac)
}

pub fn parse_amount_nl(s: &str) -> Option<f64> {
    let s = s.trim().replace(' ', "");
    if s.is_empty() {
        return None;
    }
    let s = if s.contains(',') { s.replace('.', "").replace(',', ".") } else { s };
    s.parse::<f64>().ok()
}

/// dd/MM/yyyy, as BankTrans shows dates.
pub fn fmt_date(d: NaiveDate) -> String {
    format!("{:02}/{:02}/{}", d.day(), d.month(), d.year())
}

pub fn parse_date_nl(s: &str) -> Option<NaiveDate> {
    let s = s.trim();
    let parts: Vec<&str> = s.split(['-', '/', '.']).collect();
    if parts.len() == 3 {
        let (a, b, c) = (parts[0].parse::<i32>().ok()?, parts[1].parse::<u32>().ok()?, parts[2].parse::<i32>().ok()?);
        if a > 31 {
            return NaiveDate::from_ymd_opt(a, b, c as u32);
        }
        let y = if c < 100 { 2000 + c } else { c };
        return NaiveDate::from_ymd_opt(y, b, a as u32);
    }
    None
}

/// Account numbers: only letters and digits; numbers that are only digits get leading zeros to 10 positions.
pub fn normalize_account(s: &str) -> String {
    let clean: String = s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_uppercase();
    if !clean.is_empty() && clean.len() < 10 && clean.chars().all(|c| c.is_ascii_digit()) {
        format!("{clean:0>10}")
    } else {
        clean
    }
}

/// 0 = as stored (the original's default), 1 = easy to read (groups of four), 2 = only account number (IBAN)
pub fn fmt_account(s: &str, mode: u8) -> String {
    if s.is_empty() {
        return String::new();
    }
    let is_iban = s.len() > 12 && s.is_char_boundary(4) && s[..2].chars().all(|c| c.is_ascii_alphabetic()) && s[2..4].chars().all(|c| c.is_ascii_digit());
    match mode {
        2 if is_iban => {
            let rest = &s[8.min(s.len())..];
            rest.trim_start_matches('0').to_string()
        }
        0 | 2 => s.to_string(),
        _ => {
            let mut out = String::new();
            for (i, ch) in s.chars().enumerate() {
                if i > 0 && i % 4 == 0 {
                    out.push(' ');
                }
                out.push(ch);
            }
            out
        }
    }
}

pub fn title_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut start = true;
    for ch in s.chars() {
        if ch.is_alphabetic() {
            if start {
                out.extend(ch.to_uppercase());
            } else {
                out.extend(ch.to_lowercase());
            }
            start = false;
        } else {
            out.push(ch);
            start = ch.is_whitespace() || ch == '-' || ch == '(' || ch == '/';
        }
    }
    out
}

pub fn month_name(m: u32) -> &'static str {
    ["jan", "feb", "mrt", "apr", "mei", "jun", "jul", "aug", "sep", "okt", "nov", "dec"][(m as usize + 11) % 12]
}
