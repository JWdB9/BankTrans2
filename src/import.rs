//! Reading bank files with the import profiles.

use crate::model::*;
use crate::profiles::{Kind, Profile, Target};
use chrono::{Duration, NaiveDate};
use std::path::Path;

/// The rows of one file, before mapping.
pub struct Table {
    pub rows: Vec<Vec<String>>,
}

pub fn decode(bytes: &[u8]) -> String {
    let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(b).0.into_owned(),
    }
}

/// Split one text into rows; quoted fields may hold the delimiter and line breaks.
pub fn split_delimited(text: &str, delim: char, quote: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut inq = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if inq {
            if c == quote {
                if chars.peek() == Some(&quote) {
                    field.push(quote);
                    chars.next();
                } else {
                    inq = false;
                }
            } else {
                field.push(c);
            }
        } else if c == quote && field.trim().is_empty() {
            field.clear();
            inq = true;
        } else if c == delim {
            row.push(std::mem::take(&mut field));
        } else if c == '\r' {
        } else if c == '\n' {
            row.push(std::mem::take(&mut field));
            rows.push(std::mem::take(&mut row));
        } else {
            field.push(c);
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows.retain(|r| !(r.len() == 1 && r[0].trim().is_empty()));
    rows
}

fn excel_date(serial: f64) -> Option<NaiveDate> {
    let base = NaiveDate::from_ymd_opt(1899, 12, 30)?;
    Some(base + Duration::days(serial.floor() as i64))
}

pub fn read_xlsx(path: &Path) -> Result<Table, String> {
    use calamine::{open_workbook_auto, Data, Reader};
    let mut wb = open_workbook_auto(path).map_err(|e| e.to_string())?;
    let name = wb.sheet_names().first().cloned().ok_or("Geen werkblad gevonden")?;
    let range = wb.worksheet_range(&name).map_err(|e| e.to_string())?;
    let mut rows = Vec::new();
    for r in range.rows() {
        rows.push(
            r.iter()
                .map(|c| match c {
                    Data::Empty => String::new(),
                    Data::String(s) => s.clone(),
                    Data::Float(f) => {
                        if f.fract() == 0.0 { format!("{}", *f as i64) } else { format!("{f}") }
                    }
                    Data::Int(i) => i.to_string(),
                    Data::Bool(b) => b.to_string(),
                    Data::DateTime(d) => excel_date(d.as_f64()).map(|d| format!("#DATE#{}", d.format("%Y-%m-%d"))).unwrap_or_default(),
                    Data::DateTimeIso(s) => format!("#DATE#{}", &s[..10.min(s.len())]),
                    Data::DurationIso(s) => s.clone(),
                    Data::Error(_) => String::new(),
                    _ => String::new(),
                })
                .collect(),
        );
    }
    Ok(Table { rows })
}

fn clean_header(s: &str) -> String {
    s.trim().trim_matches('\u{feff}').trim_matches('"').trim().to_lowercase()
}

/// Parse a date with a Qt-style format (d, dd, M, MM, yy, yyyy; "mm" is read as month as in the shipped profiles).
pub fn parse_date(value: &str, fmt: &str) -> Option<NaiveDate> {
    let v = value.trim();
    if let Some(iso) = v.strip_prefix("#DATE#") {
        return NaiveDate::parse_from_str(iso, "%Y-%m-%d").ok();
    }
    let f: Vec<char> = fmt.chars().collect();
    let s: Vec<char> = v.chars().collect();
    let (mut fi, mut si) = (0, 0);
    let (mut d, mut m, mut y) = (None, None, None);
    while fi < f.len() {
        let c = f[fi];
        let mut n = 0;
        while fi + n < f.len() && f[fi + n] == c {
            n += 1;
        }
        if matches!(c, 'd' | 'M' | 'm' | 'y') {
            // read up to the field's width: "11-2-2010" fits dd-MM-yyyy and "20100211" fits yyyyMMdd
            let max = if c == 'y' { if n >= 4 { 4 } else { 2 } } else { 2 };
            let mut digits = String::new();
            while si < s.len() && s[si].is_ascii_digit() && digits.len() < max {
                digits.push(s[si]);
                si += 1;
            }
            let num: i32 = digits.parse().ok()?;
            match c {
                'd' => d = Some(num as u32),
                'M' | 'm' => m = Some(num as u32),
                _ => y = Some(if digits.len() <= 2 { 2000 + num } else { num }),
            }
            fi += n;
        } else {
            // literal
            if si < s.len() && s[si] == c {
                si += 1;
            } else if si < s.len() && !s[si].is_ascii_digit() {
                si += 1;
            }
            fi += 1;
        }
    }
    NaiveDate::from_ymd_opt(y?, m?, d?)
}

pub fn parse_amount(value: &str, decimal: char) -> Option<f64> {
    let mut v: String = value.trim().chars().filter(|c| !c.is_whitespace() && *c != '€' && *c != '\'').collect();
    v = v.replace('\u{2212}', "-");
    if v.is_empty() {
        return None;
    }
    let neg_paren = v.starts_with('(') && v.ends_with(')');
    if neg_paren {
        v = v[1..v.len() - 1].to_string();
    }
    let trailing_minus = v.ends_with('-');
    if trailing_minus {
        v.pop();
    }
    let v = if decimal == ',' {
        v.replace('.', "").replace(',', ".")
    } else if v.contains(',') && v.contains('.') {
        v.replace(',', "")
    } else if decimal == '.' {
        v.replace(',', "")
    } else {
        v
    };
    let mut n: f64 = v.trim_start_matches('+').parse().ok()?;
    if neg_paren || trailing_minus {
        n = -n.abs();
    }
    Some(n)
}

/// Does this profile fit the rows? Returns the index of the first data row.
pub fn fits(p: &Profile, rows: &[Vec<String>]) -> Option<usize> {
    let skip = p.skip_lines;
    if p.has_header() {
        // the header may be after the skip lines; try a few rows from there
        for h in skip..(skip + 3).min(rows.len()) {
            let header = &rows[h];
            let names: Vec<String> = header.iter().map(|s| clean_header(s)).collect();
            let mut names = names;
            while names.last().is_some_and(|s| s.is_empty()) {
                names.pop();
            }
            let want: Vec<String> = p.columns.iter().map(|c| clean_header(&c.name)).collect();
            if names == want {
                return Some(h + 1);
            }
        }
        None
    } else {
        let first = skip;
        let row = rows.get(first)?;
        let mut n = row.len();
        while n > p.columns.len() && row[n - 1].trim().is_empty() {
            n -= 1;
        }
        if n != p.columns.len() {
            return None;
        }
        let date_ok = p.columns.iter().enumerate().filter(|(_, c)| c.target == Target::PostedDate || c.target == Target::InterestDate).all(|(i, _)| parse_date(&row[i], &p.date_format).is_some());
        let amount_ok = p.columns.iter().enumerate().filter(|(_, c)| c.target == Target::Amount).all(|(i, _)| parse_amount(&row[i], p.decimal).is_some());
        let has_date = p.columns.iter().any(|c| c.target == Target::PostedDate || c.target == Target::InterestDate);
        (date_ok && amount_ok && has_date).then_some(first)
    }
}

pub struct Parsed {
    pub profile: Profile,
    pub transactions: Vec<Transaction>,
    pub categories: Vec<String>,
    pub errors: Vec<String>,
}

pub fn load_rows(path: &Path, p: &Profile) -> Result<Vec<Vec<String>>, String> {
    match p.kind {
        Kind::Xlsx => read_xlsx(path).map(|t| t.rows),
        Kind::Delimited => {
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            Ok(split_delimited(&decode(&bytes), p.delimiter, p.quote))
        }
    }
}

/// Like detect; when no format in the list fits, the formats shipped with the program are tried too,
/// so a file can still be read when its shipped format was deleted from the list.
pub fn detect_any(path: &Path, profiles: &[Profile]) -> Option<(Profile, Vec<Vec<String>>, usize)> {
    detect(path, profiles).or_else(|| detect(path, &crate::profiles::shipped()))
}

/// Find the profile for a file: the newest version that fits, preferring one that knows income from expenses.
pub fn detect(path: &Path, profiles: &[Profile]) -> Option<(Profile, Vec<Vec<String>>, usize)> {
    let is_xlsx = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xlsx") || e.eq_ignore_ascii_case("xls"));
    let mut best: Option<(Profile, Vec<Vec<String>>, usize)> = None;
    let mut cache: Vec<(char, Vec<Vec<String>>)> = Vec::new();
    let mut xlsx_rows: Option<Vec<Vec<String>>> = None;
    for p in profiles {
        let rows = match p.kind {
            Kind::Xlsx => {
                if !is_xlsx {
                    continue;
                }
                if xlsx_rows.is_none() {
                    xlsx_rows = Some(read_xlsx(path).map(|t| t.rows).unwrap_or_default());
                }
                xlsx_rows.clone().unwrap()
            }
            Kind::Delimited => {
                if is_xlsx {
                    continue;
                }
                if let Some((_, r)) = cache.iter().find(|(d, _)| *d == p.delimiter) {
                    r.clone()
                } else {
                    let r = std::fs::read(path).map(|b| split_delimited(&decode(&b), p.delimiter, p.quote)).unwrap_or_default();
                    cache.push((p.delimiter, r.clone()));
                    r
                }
            }
        };
        if let Some(start) = fits(p, &rows) {
            let better = match &best {
                None => true,
                Some((b, _, _)) => {
                    let rank = |x: &Profile| (x.has_header(), !x.ignores_sign());
                    rank(p) > rank(b) || (rank(p) == rank(b) && p.version > b.version)
                }
            };
            if better {
                best = Some((p.clone(), rows, start));
            }
        }
    }
    best
}

pub fn parse(p: &Profile, rows: &[Vec<String>], start: usize, account_override: Option<&str>) -> Parsed {
    let mut out = Parsed { profile: p.clone(), transactions: Vec::new(), categories: Vec::new(), errors: Vec::new() };
    for (ri, row) in rows.iter().enumerate().skip(start) {
        if row.iter().all(|s| s.trim().is_empty()) {
            continue;
        }
        let mut t = Transaction::default();
        let mut have_posted = false;
        let mut have_interest = false;
        let mut amount: Option<f64> = None;
        let mut debit: Option<bool> = None;
        let mut category = String::new();
        let mut err = None;
        let mut joined = |dst: &mut String, v: &str| {
            if v.is_empty() {
                return;
            }
            if dst.is_empty() {
                dst.push_str(v);
            } else {
                dst.push(' ');
                dst.push_str(v);
            }
        };
        for (ci, col) in p.columns.iter().enumerate() {
            let raw = row.get(ci).map(|s| s.trim()).unwrap_or("");
            let val = if !col.prefix.is_empty() && !raw.is_empty() { format!("{}{}", col.prefix, raw) } else { raw.to_string() };
            match col.target {
                Target::None => {}
                Target::Account => t.account = normalize_account(raw),
                Target::PostedDate => match parse_date(raw, &p.date_format) {
                    Some(d) => {
                        t.posted_date = d;
                        have_posted = true;
                    }
                    None if !raw.is_empty() => err = Some(format!("regel {}: datum '{}' niet herkend", ri + 1, raw)),
                    None => {}
                },
                Target::InterestDate => {
                    if let Some(d) = parse_date(raw, &p.date_format) {
                        t.interest_date = d;
                        have_interest = true;
                    }
                }
                Target::Description => joined(&mut t.description, &val),
                Target::Amount => match parse_amount(raw, p.decimal) {
                    Some(a) => amount = Some(amount.unwrap_or(0.0) + a),
                    None if !raw.is_empty() => err = Some(format!("regel {}: bedrag '{}' niet herkend", ri + 1, raw)),
                    None => {}
                },
                Target::Currency => t.currency = raw.to_string(),
                Target::RefAccount => t.ref_account = normalize_account(raw),
                Target::RefAccountName => joined(&mut t.ref_name, &val),
                Target::RefAccountBic => t.ref_bic = raw.to_string(),
                Target::BankType => joined(&mut t.bank_type, &val),
                Target::BankCode => joined(&mut t.bank_code, &val),
                Target::Remarks => joined(&mut t.remarks, &val),
                Target::CreditDebit => {
                    if !p.debit.is_empty() {
                        debit = Some(raw.to_lowercase().starts_with(&p.debit.to_lowercase()));
                    }
                }
                Target::Category => category = raw.to_string(),
                Target::Attachment => t.attachment = raw.to_string(),
            }
        }
        if let Some(e) = err {
            out.errors.push(e);
            continue;
        }
        let Some(mut a) = amount else {
            out.errors.push(format!("regel {}: geen bedrag", ri + 1));
            continue;
        };
        if let Some(d) = debit {
            a = if d { -a.abs() } else { a.abs() };
        }
        t.amount = round2(a);
        if !have_posted && !have_interest {
            out.errors.push(format!("regel {}: geen datum", ri + 1));
            continue;
        }
        if !have_posted {
            t.posted_date = t.interest_date;
        }
        if !have_interest {
            t.interest_date = t.posted_date;
        }
        if let Some(acc) = account_override {
            t.account = normalize_account(acc);
        }
        if t.currency.is_empty() {
            t.currency = "EUR".into();
        }
        if !category.is_empty() {
            t.set_category(&category);
            t.manual = true;
        }
        out.categories.push(category);
        out.transactions.push(t);
    }
    out
}

/// Key used for the double check; mode 0 = account, date, amount; 1 = + counter account; 2 = + description.
pub fn double_key(t: &Transaction, mode: u8) -> String {
    let mut k = format!("{}|{}|{:.2}", t.account, t.posted_date, t.amount);
    if mode >= 1 {
        k.push('|');
        // older data sometimes lost the zeros in front of a number
        k.push_str(t.ref_account.trim_start_matches('0'));
    }
    if mode >= 2 {
        k.push('|');
        k.push_str(&t.description.trim().to_lowercase());
    }
    k
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates() {
        assert_eq!(parse_date("20100211", "yyyyMMdd"), NaiveDate::from_ymd_opt(2010, 2, 11));
        assert_eq!(parse_date("11-2-2010", "dd-MM-yyyy"), NaiveDate::from_ymd_opt(2010, 2, 11));
        assert_eq!(parse_date("2022-03-01 10:00:00", "yyyy-MM-dd"), NaiveDate::from_ymd_opt(2022, 3, 1));
        assert_eq!(parse_date("03/01/22", "MM/dd/yy"), NaiveDate::from_ymd_opt(2022, 3, 1));
    }
    #[test]
    fn amounts() {
        assert_eq!(parse_amount("1.234,56", ','), Some(1234.56));
        assert_eq!(parse_amount("-22,50", ','), Some(-22.5));
        assert_eq!(parse_amount("1,234.56", '.'), Some(1234.56));
    }
    #[test]
    fn doubles_ignore_zeros_in_front() {
        let a = Transaction { ref_account: "0012345".into(), ..Default::default() };
        let b = Transaction { ref_account: "12345".into(), ..Default::default() };
        let c = Transaction { ref_account: "123450".into(), ..Default::default() };
        assert_eq!(double_key(&a, 1), double_key(&b, 1));
        assert_ne!(double_key(&b, 1), double_key(&c, 1));
    }
    #[test]
    fn demo() {
        let ps = crate::profiles::shipped();
        let rows = split_delimited(include_str!("../assets/demo.csv"), ',', '"');
        let ing = ps.iter().find(|p| p.name == "ING" && p.version == "2010-01").unwrap();
        let start = fits(ing, &rows).unwrap();
        let r = parse(ing, &rows, start, None);
        assert_eq!(r.transactions.len(), 541);
        let sum: f64 = r.transactions.iter().map(|t| t.amount).sum();
        assert!((sum - 4626.31).abs() < 0.001);
    }
}
