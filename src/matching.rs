//! Searching: wildcards, regular expressions, the filter and automatic categorising.

use crate::model::*;
use chrono::{Datelike, Duration, NaiveDate};
use regex::Regex;
use std::collections::HashSet;

/// '*' = zero or more characters, '?' = one character, whole value, case-insensitive.
pub fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            pi += 1;
            mark = ti;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// The filter's way to search a text: '~' starts a regular expression, '*' or '?' a wildcard search,
/// otherwise "contains" (help, chapter Wildcards).
pub struct TextSearch {
    kind: u8,
    term: String,
    re: Option<Regex>,
}

impl TextSearch {
    pub fn new(term: &str) -> TextSearch {
        let term = term.trim();
        if let Some(r) = term.strip_prefix('~') {
            let re = Regex::new(&format!("(?i){r}")).ok();
            TextSearch { kind: 2, term: r.to_string(), re }
        } else if term.contains('*') || term.contains('?') {
            TextSearch { kind: 1, term: term.to_string(), re: None }
        } else {
            TextSearch { kind: 0, term: term.to_lowercase(), re: None }
        }
    }
    pub fn matches(&self, text: &str) -> bool {
        match self.kind {
            0 => text.to_lowercase().contains(&self.term),
            1 => wildcard_match(&self.term, text),
            _ => self.re.as_ref().is_some_and(|r| r.is_match(text)),
        }
    }
}

pub fn period_range(period: u8, today: NaiveDate) -> Option<(NaiveDate, NaiveDate)> {
    let week_start = today - Duration::days(today.weekday().num_days_from_monday() as i64);
    let month_start = NaiveDate::from_ymd_opt(today.year(), today.month(), 1)?;
    let next_month = if today.month() == 12 { NaiveDate::from_ymd_opt(today.year() + 1, 1, 1)? } else { NaiveDate::from_ymd_opt(today.year(), today.month() + 1, 1)? };
    let prev_month_start = if today.month() == 1 { NaiveDate::from_ymd_opt(today.year() - 1, 12, 1)? } else { NaiveDate::from_ymd_opt(today.year(), today.month() - 1, 1)? };
    Some(match period {
        1 => (week_start, week_start + Duration::days(6)),
        2 => (month_start, next_month - Duration::days(1)),
        3 => (NaiveDate::from_ymd_opt(today.year(), 1, 1)?, NaiveDate::from_ymd_opt(today.year(), 12, 31)?),
        4 => (week_start - Duration::days(7), week_start - Duration::days(1)),
        5 => (prev_month_start, month_start - Duration::days(1)),
        6 => (NaiveDate::from_ymd_opt(today.year() - 1, 1, 1)?, NaiveDate::from_ymd_opt(today.year() - 1, 12, 31)?),
        _ => return None,
    })
}

pub const PERIODS: [&str; 7] = ["Handmatig", "Huidige week", "Huidige maand", "Huidige jaar", "Vorige week", "Vorige maand", "Vorig jaar"];

/// A prepared filter.
pub struct Prepared<'a> {
    f: &'a Filter,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    amin: Option<f64>,
    amax: Option<f64>,
    or_amount: bool,
    text: Option<TextSearch>,
    refacc: Option<TextSearch>,
    cats: Option<HashSet<String>>,
    accs: Option<HashSet<String>>,
    posted: bool,
}

impl<'a> Prepared<'a> {
    pub fn new(f: &'a Filter, admin: &Admin, posted: bool, today: NaiveDate) -> Prepared<'a> {
        let (from, to) = match period_range(f.period, today) {
            Some((a, b)) => (Some(a), Some(b)),
            None => (f.date_from, if f.dates_linked { f.date_from } else { f.date_to }),
        };
        let (amin, amax, or_amount) = match f.amount_link {
            1 => (f.amount_from, f.amount_from, false),
            2 => (f.amount_from, f.amount_from.map(|v| -v), true),
            _ => (f.amount_from, f.amount_to, false),
        };
        let cats = match &f.category {
            CatFilter::One(name) => Some(admin.descendants(name)),
            CatFilter::Tree => {
                let mut s = HashSet::new();
                for n in &f.tree_categories {
                    s.extend(admin.descendants(n));
                }
                Some(s)
            }
            _ => None,
        };
        let accs = match &f.account {
            AccFilter::One(n) => Some([n.clone()].into_iter().collect()),
            AccFilter::Tree => Some(f.tree_accounts.iter().cloned().collect()),
            AccFilter::None => None,
        };
        Prepared {
            f,
            from,
            to,
            amin,
            amax,
            or_amount,
            text: (!f.text.trim().is_empty()).then(|| TextSearch::new(&f.text)),
            refacc: (!f.ref_account.trim().is_empty()).then(|| TextSearch::new(&f.ref_account.replace(' ', ""))),
            cats,
            accs,
            posted,
        }
    }

    pub fn cat_set(&self) -> Option<&HashSet<String>> {
        self.cats.as_ref()
    }

    fn amount_ok(&self, v: f64) -> bool {
        if self.or_amount {
            let a = self.amin.unwrap_or(0.0);
            return (v - a).abs() < 0.005 || (v + a).abs() < 0.005;
        }
        if let (Some(a), Some(b)) = (self.amin, self.amax) {
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            return v >= lo - 0.0049 && v <= hi + 0.0049;
        }
        if let Some(a) = self.amin {
            if v < a - 0.0049 {
                return false;
            }
        }
        if let Some(b) = self.amax {
            if v > b + 0.0049 {
                return false;
            }
        }
        true
    }

    pub fn matches(&self, t: &Transaction, admin: &Admin, type_name: &str) -> bool {
        let f = self.f;
        if let Some(ids) = &f.only_ids {
            if !ids.contains(&t.id) {
                return false;
            }
        }
        let d = t.filter_date(self.posted);
        if self.from.is_some_and(|x| d < x) || self.to.is_some_and(|x| d > x) {
            return false;
        }
        // amount: the total, or one of the split parts
        if self.amin.is_some() || self.amax.is_some() {
            let parts_ok = t.main_splits().any(|s| self.amount_ok(s.amount));
            if !self.amount_ok(t.amount) && !parts_ok {
                return false;
            }
        }
        if let Some(r) = &self.refacc {
            if !r.matches(&t.ref_account) {
                return false;
            }
        }
        if let Some(s) = &self.text {
            let split_hit = t.splits.iter().any(|x| s.matches(&x.remarks));
            if !(s.matches(&t.description) || s.matches(&t.remarks) || s.matches(&t.ref_name) || split_hit) {
                return false;
            }
        }
        match &f.category {
            CatFilter::Blank => {
                if t.main_splits().any(|s| !s.category.is_empty()) {
                    return false;
                }
            }
            CatFilter::Manual => {
                if !t.manual || t.splits.is_empty() {
                    return false;
                }
            }
            _ => {}
        }
        if let Some(c) = &self.cats {
            if !t.splits.iter().any(|s| c.contains(&s.category.to_lowercase())) {
                return false;
            }
        }
        if let Some(a) = &self.accs {
            if !a.contains(&t.account) {
                return false;
            }
        }
        if let Some(ty) = &f.ttype {
            if !type_name.eq_ignore_ascii_case(ty) {
                return false;
            }
        }
        match f.transfer {
            Tri::Only if !t.transfer => return false,
            Tri::Exclude if t.transfer => return false,
            _ => {}
        }
        if f.last_import && !t.last_import {
            return false;
        }
        let _ = admin;
        true
    }

    /// Amount shown when filtering on categories: only the parts in the chosen categories.
    pub fn shown_amount(&self, t: &Transaction) -> (f64, bool) {
        if let Some(c) = &self.cats {
            if t.splits.len() > 1 {
                let v: f64 = t.main_splits().filter(|s| c.contains(&s.category.to_lowercase())).map(|s| s.amount).sum();
                let extra = t.extra_splits().any(|s| c.contains(&s.category.to_lowercase()));
                let v = if v == 0.0 && extra { t.amount } else { v };
                return (round2(v), (v - t.amount).abs() > 0.005);
            }
        }
        (t.amount, false)
    }
}

// ---- automatic categorising ----

fn field_values<'a>(t: &'a Transaction, f: Field) -> Vec<std::borrow::Cow<'a, str>> {
    use std::borrow::Cow::*;
    match f {
        Field::Standard => vec![Borrowed(&t.description), Borrowed(&t.remarks), Borrowed(&t.ref_account), Borrowed(&t.ref_name), Borrowed(&t.bank_type)],
        Field::AllText => vec![
            Borrowed(&t.description),
            Borrowed(&t.remarks),
            Borrowed(&t.ref_account),
            Borrowed(&t.ref_name),
            Borrowed(&t.bank_type),
            Borrowed(&t.account),
            Borrowed(&t.bank_code),
        ],
        Field::Description => vec![Borrowed(&t.description)],
        Field::Remarks => vec![Borrowed(&t.remarks)],
        Field::RefAccount => vec![Borrowed(&t.ref_account)],
        Field::RefName => vec![Borrowed(&t.ref_name)],
        Field::BankType => vec![Borrowed(&t.bank_type)],
        Field::BankCode => vec![Borrowed(&t.bank_code)],
        Field::Account => vec![Borrowed(&t.account)],
        Field::Amount => vec![Owned(fmt_amount(t.amount))],
        Field::InterestDate => vec![Owned(fmt_date(t.interest_date))],
        Field::PostedDate => vec![Owned(fmt_date(t.posted_date))],
    }
}

fn compare_num(t: &Transaction, c: &Criterion) -> Option<std::cmp::Ordering> {
    match c.field {
        Field::Amount => {
            let v = parse_amount_nl(&c.term)?;
            t.amount.partial_cmp(&v)
        }
        Field::InterestDate => Some(t.interest_date.cmp(&parse_date_nl(&c.term)?)),
        Field::PostedDate => Some(t.posted_date.cmp(&parse_date_nl(&c.term)?)),
        _ => None,
    }
}

pub fn criterion_matches(t: &Transaction, c: &Criterion) -> bool {
    use std::cmp::Ordering::*;
    let term = c.term.trim();
    if term.is_empty() {
        return false;
    }
    let vals = field_values(t, c.field);
    let any = |f: &dyn Fn(&str) -> bool| vals.iter().any(|v| f(v));
    let lower = term.to_lowercase();
    match c.cond {
        Cond::Contains => {
            if term.contains('*') || term.contains('?') {
                let p = format!("*{}*", term.trim_matches('*'));
                any(&|v| wildcard_match(&p, v))
            } else {
                any(&|v| v.to_lowercase().contains(&lower))
            }
        }
        Cond::NotContains => !any(&|v| v.to_lowercase().contains(&lower)),
        Cond::Equal => any(&|v| v.trim().eq_ignore_ascii_case(term)),
        Cond::NotEqual => !any(&|v| v.trim().eq_ignore_ascii_case(term)),
        Cond::Regex | Cond::NotRegex => {
            let Ok(re) = Regex::new(&format!("(?i){term}")) else { return false };
            let hit = any(&|v| re.is_match(v));
            if c.cond == Cond::Regex { hit } else { !hit }
        }
        Cond::Wildcard => any(&|v| wildcard_match(term, v)),
        Cond::NotWildcard => !any(&|v| wildcard_match(term, v)),
        Cond::Less => compare_num(t, c) == Some(Less),
        Cond::LessEq => matches!(compare_num(t, c), Some(Less | Equal)),
        Cond::Greater => compare_num(t, c) == Some(Greater),
        Cond::GreaterEq => matches!(compare_num(t, c), Some(Greater | Equal)),
    }
}

/// All rows of one category: groups are evaluated first, then the operators from top to bottom.
pub fn criteria_match(t: &Transaction, crit: &[Criterion]) -> bool {
    if crit.is_empty() {
        return false;
    }
    // collapse groups into (op, value)
    let mut items: Vec<(Op, bool)> = Vec::new();
    let mut i = 0;
    while i < crit.len() {
        let g = crit[i].group;
        if g != 0 {
            let start = i;
            let mut v = criterion_matches(t, &crit[i]);
            i += 1;
            while i < crit.len() && crit[i].group == g {
                let r = criterion_matches(t, &crit[i]);
                v = match crit[i].op { Op::En => v && r, Op::Of => v || r };
                i += 1;
            }
            items.push((crit[start].op, v));
        } else {
            items.push((crit[i].op, criterion_matches(t, &crit[i])));
            i += 1;
        }
    }
    let mut v = items[0].1;
    for (op, r) in &items[1..] {
        v = match op { Op::En => v && *r, Op::Of => v || *r };
    }
    v
}

/// Categories whose criteria match this transaction.
pub fn find_categories(admin: &Admin, t: &Transaction) -> Vec<String> {
    admin.categories.iter().filter(|c| criteria_match(t, &c.criteria)).map(|c| c.name.clone()).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Analysis {
    /// Already has a manually given category.
    Manual,
    /// One new category found, none yet.
    New,
    /// Nothing found.
    NotFound,
    /// Has an automatic category that differs from the one found.
    Changed,
    /// More than one category found.
    Multiple,
    /// Same as now.
    Same,
}

pub fn analyse(admin: &Admin, t: &Transaction) -> (Analysis, Vec<String>) {
    let found = find_categories(admin, t);
    if t.manual && !t.splits.is_empty() {
        return (Analysis::Manual, found);
    }
    let a = match found.len() {
        0 => Analysis::NotFound,
        1 => {
            let cur = t.single_category().unwrap_or("");
            if cur.is_empty() && t.splits.is_empty() {
                Analysis::New
            } else if cur.eq_ignore_ascii_case(&found[0]) {
                Analysis::Same
            } else {
                Analysis::Changed
            }
        }
        _ => Analysis::Multiple,
    };
    (a, found)
}

/// Categorise the given transactions; manual ones stay. Returns how many changed.
pub fn auto_categorise(admin: &mut Admin, which: &[usize]) -> usize {
    let mut changed = 0;
    for &i in which {
        let t = &admin.transactions[i];
        if t.manual && !t.splits.is_empty() {
            continue;
        }
        let found = find_categories(admin, t);
        let t = &mut admin.transactions[i];
        if found.len() == 1 {
            if t.single_category() != Some(found[0].as_str()) || t.splits.len() != 1 {
                t.set_category(&found[0]);
                t.manual = false;
                changed += 1;
            }
        } else if found.is_empty() && !t.splits.is_empty() {
            t.splits.clear();
            changed += 1;
        }
    }
    changed
}

/// Mark transfers between own accounts (help, "Controle overboekingen").
pub fn check_transfers(admin: &mut Admin, days: i64) -> usize {
    let own: HashSet<String> = admin.accounts.iter().map(|a| a.number.clone()).collect();
    let n = admin.transactions.len();
    let mut marks = vec![false; n];
    for i in 0..n {
        let t = &admin.transactions[i];
        if t.ref_account.is_empty() || !own.contains(&t.ref_account) {
            continue;
        }
        for j in 0..n {
            if i == j {
                continue;
            }
            let u = &admin.transactions[j];
            if u.account == t.ref_account && u.ref_account == t.account && (u.amount + t.amount).abs() < 0.005 && (u.posted_date - t.posted_date).num_days().abs() <= days {
                marks[i] = true;
                marks[j] = true;
                break;
            }
        }
    }
    let mut count = 0;
    for (i, m) in marks.into_iter().enumerate() {
        if m && !admin.transactions[i].transfer {
            admin.transactions[i].transfer = true;
            count += 1;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wildcards() {
        assert!(wildcard_match("Sport*", "Sportschool"));
        assert!(!wildcard_match("Sport*", "De sportschool"));
        assert!(wildcard_match("*Sport*l*", "de sportschool"));
        assert!(wildcard_match("Sport?al", "Sportzal"));
        assert!(TextSearch::new("sport").matches("De SPORTschool"));
    }
}
