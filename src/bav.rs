//! Reading the old BankTrans administration file (.bav, data layout 12).
//! The .bav file of BankTrans: a Qt data stream, big-endian.

use crate::model::*;
use chrono::NaiveDate;

pub const MAGIC: u32 = 0xABAB_DF01;

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

type R<T> = Result<T, String>;

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> R<&'a [u8]> {
        if self.pos + n > self.b.len() {
            return Err(format!("onverwacht einde van het bestand (positie {})", self.pos));
        }
        let s = &self.b[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn u32(&mut self) -> R<u32> {
        let s = self.take(4)?;
        Ok(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn i32(&mut self) -> R<i32> {
        Ok(self.u32()? as i32)
    }
    fn i64(&mut self) -> R<i64> {
        let s = self.take(8)?;
        Ok(i64::from_be_bytes(s.try_into().unwrap()))
    }
    fn f64(&mut self) -> R<f64> {
        let s = self.take(8)?;
        Ok(f64::from_be_bytes(s.try_into().unwrap()))
    }
    fn bool(&mut self) -> R<bool> {
        Ok(self.take(1)?[0] != 0)
    }
    fn string(&mut self) -> R<String> {
        let n = self.u32()?;
        if n == 0xFFFF_FFFF {
            return Ok(String::new());
        }
        if n % 2 != 0 || n as usize > self.b.len() - self.pos.min(self.b.len()) || n > 16 * 1024 * 1024 {
            return Err(format!("ongeldige tekst op positie {}", self.pos - 4));
        }
        let s = self.take(n as usize)?;
        let units: Vec<u16> = s.chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        Ok(String::from_utf16_lossy(&units))
    }
    fn count(&mut self, what: &str) -> R<usize> {
        let n = self.i32()?;
        if !(0..=5_000_000).contains(&n) {
            return Err(format!("ongeldig aantal {what} ({n}) op positie {}", self.pos - 4));
        }
        Ok(n as usize)
    }
    /// The stream uses Qt data stream version 12 (Qt 4.6–4.8 layout),
    /// where a QDate is a 32-bit Julian day number (0 = no date).
    fn date(&mut self) -> R<NaiveDate> {
        let jd = self.u32()? as i64;
        // Julian day 2440588 is 1-1-1970
        if !(1_000_000..=5_000_000).contains(&jd) {
            return Ok(base_date());
        }
        Ok(NaiveDate::from_ymd_opt(1970, 1, 1).unwrap() + chrono::Duration::days(jd - 2_440_588))
    }
}

pub struct Loaded {
    pub admin: Admin,
    pub version: String,
    pub warnings: Vec<String>,
}

/// The password stored in the file (checked before showing the data).
pub fn peek_password(bytes: &[u8]) -> Result<String, String> {
    let mut r = Reader { b: bytes, pos: 0 };
    if r.u32()? != MAGIC {
        return Err("geen BankTrans bestand".into());
    }
    let _v = r.string()?;
    let _fmt = r.i32()?;
    r.string()
}

pub fn load(bytes: &[u8]) -> Result<Loaded, String> {
    let mut r = Reader { b: bytes, pos: 0 };
    if r.u32()? != MAGIC {
        return Err("Dit is geen BankTrans bestand.".into());
    }
    let version = r.string()?.replace('_', ".");
    let fmt = r.i32()?;
    if !(1..=12).contains(&fmt) {
        return Err(format!(
            "Dit bestand heeft indeling {fmt} (BankTrans {version}). BankTrans2 leest indeling 1 t/m 12. Open het bestand in de laatste BankTrans, sla het op en probeer opnieuw."
        ));
    }
    let mut a = Admin { format: "BankTrans2 1".into(), ..Default::default() };
    a.password = r.string()?;
    let mut warnings = Vec::new();

    // transactions (fields after the remarks depend on the file's layout number)
    let n = r.count("transacties")?;
    a.transactions.reserve(n);
    let mut tx_error: Option<String> = None;
    for k in 0..n {
        match read_transaction(&mut r, fmt) {
            Ok(t) => a.transactions.push(t),
            Err(e) => {
                tx_error = Some(format!("Transactie {} van {} kon niet gelezen worden ({e}). De {} transacties daarvoor zijn wel ingelezen.", k + 1, n, k));
                break;
            }
        }
    }
    if let Some(e) = tx_error {
        if a.transactions.is_empty() {
            return Err(e);
        }
        warnings.push(e);
        fix_ids(&mut a);
        rebuild_categories_from_transactions(&mut a);
        a.ensure_accounts();
        return Ok(Loaded { admin: a, version, warnings });
    }
    // transaction types: name + list of codes
    let types: R<Vec<TransType>> = (|| {
        let nt = r.count("transactietypes")?;
        let mut out = Vec::new();
        for _ in 0..nt {
            let name = r.string()?;
            let nc = r.count("codes")?;
            let mut codes = Vec::new();
            for _ in 0..nc {
                codes.push(r.string()?);
            }
            out.push(TransType { name, codes });
        }
        Ok(out)
    })();
    match types {
        Ok(t) => a.types = t,
        Err(e) => {
            warnings.push(format!("Transactietypes konden niet worden gelezen ({e}); de standaardtypes worden gebruikt."));
            a.types = parse_transtypes(include_str!("../assets/types.txt"));
            fix_ids(&mut a);
            rebuild_categories_from_transactions(&mut a);
            a.ensure_accounts();
            return Ok(Loaded { admin: a, version, warnings });
        }
    }
    fix_ids(&mut a);

    // categories: a tree under an invisible root
    fn node(r: &mut Reader, a: &mut Admin, parent: Option<usize>, root: bool) -> R<()> {
        let name = r.string()?;
        let _i8 = r.i32()?;
        let _i14 = r.i32()?;
        let _crit_version = r.i32()?;
        let nc = r.count("zoekcriteria")?;
        let mut criteria = Vec::new();
        for _ in 0..nc {
            let term = r.string()?;
            let x = r.i32()?;
            let y = r.i32()?;
            let z = r.i32()?;
            let _extra = r.string()?;
            criteria.push(Criterion {
                term,
                op: if x == 1 { Op::En } else { Op::Of },
                field: Field::ALL.get(y.max(0) as usize).copied().unwrap_or_default(),
                cond: Cond::ALL.get(z.max(0) as usize).copied().unwrap_or_default(),
                group: 0,
            });
        }
        let _i10 = r.i32()?;
        let _ic = r.i32()?;
        let me = if root {
            parent
        } else {
            a.categories.push(Category { name, parent, criteria });
            Some(a.categories.len() - 1)
        };
        let kids = r.count("subcategorieën")?;
        for _ in 0..kids {
            node(r, a, me, false)?;
        }
        Ok(())
    }
    if let Err(e) = node(&mut r, &mut a, None, true) {
        warnings.push(format!("Categorieën konden niet volledig worden gelezen: {e}"));
        rebuild_categories_from_transactions(&mut a);
        a.ensure_accounts();
        return Ok(Loaded { admin: a, version, warnings });
    }

    // accounts
    let res: R<()> = (|| {
        let na = r.count("rekeningen")?;
        for _ in 0..na {
            let number = r.string()?;
            let description = r.string()?;
            let start_balance = r.f64()?;
            let _second = r.f64()?;
            let kind = r.i32()?;
            let nl = r.count("rekeninggegevens")?;
            for _ in 0..nl {
                r.string()?;
                r.string()?;
                r.string()?;
            }
            let s1 = r.string()?;
            let s2 = r.string()?;
            let b1 = r.bool()?;
            let b2 = r.bool()?;
            let s3 = r.string()?;
            let _s4 = r.string()?;
            let mut acc = Account::new(&number);
            acc.description = description;
            acc.start_balance = start_balance;
            acc.kind = if kind == 1 { 1 } else { 0 };
            // estimated meaning of the remaining fields
            if s1.starts_with("http") || s1.contains("www") {
                acc.website = s1;
            } else if !s1.is_empty() {
                acc.archive_dir = s1;
            }
            if s2.starts_with("http") || s2.contains("www") {
                acc.website = s2;
            } else if !s2.is_empty() && acc.archive_dir.is_empty() {
                acc.archive_dir = s2;
            }
            if s3.starts_with("http") || s3.contains("www") {
                acc.website = s3;
            }
            acc.archive_datetime = b1;
            acc.archive_move = b2;
            a.accounts.push(acc);
        }
        Ok(())
    })();
    if let Err(e) = res {
        warnings.push(format!("Rekeninggegevens (beginsaldo's) konden niet volledig worden gelezen: {e}"));
    }
    a.ensure_accounts();
    // the rest (filters, budgets, invoices) is not read: BankTrans2 keeps its own
    Ok(Loaded { admin: a, version, warnings })
}

/// One transaction, for each layout number.
fn read_transaction(r: &mut Reader, fmt: i32) -> R<Transaction> {
    let mut t = Transaction { account: r.string()?, ..Default::default() };
    t.interest_date = r.date()?;
    t.description = r.string()?;
    t.ref_account = r.string()?;
    t.ref_name = r.string()?;
    t.amount = r.f64()?;
    t.currency = r.string()?;
    t.bank_type = r.string()?;
    t.bank_code = r.string()?;
    t.remarks = r.string()?;
    t.posted_date = r.date()?;
    if fmt < 8 {
        // old layout: one category text, then the transfer flag
        let cat = r.string()?;
        t.transfer = r.bool()?;
        if !cat.is_empty() {
            t.splits.push(Split { category: cat, remarks: String::new(), amount: t.amount, extra: false });
        }
    } else {
        // split list: the list's own version decides the fields of each line
        let split_version = r.i32()?;
        let ns = r.count("splitsingen")?;
        for _ in 0..ns {
            let category = r.string()?;
            let remarks = if split_version == 1 { String::new() } else { r.string()? };
            let amount = r.f64()?;
            let extra = if split_version == 1 || split_version == 2 { false } else { r.bool()? };
            t.splits.push(Split { category, remarks, amount, extra });
        }
        t.transfer = r.bool()?;
    }
    if fmt > 0 {
        t.manual = r.bool()?;
    }
    if fmt > 4 {
        t.ref_bic = r.string()?;
        t.attachment = r.string()?;
    }
    if fmt > 6 {
        t.last_import = r.bool()?;
    }
    if fmt > 9 {
        t.id = r.i32()?.max(0) as u32;
    }
    Ok(t)
}

/// Give transactions without a number (or with a double one) a new number.
fn fix_ids(a: &mut Admin) {
    let mut seen = std::collections::HashSet::new();
    let mut max = a.transactions.iter().map(|t| t.id).max().unwrap_or(0);
    for t in &mut a.transactions {
        if t.id == 0 || !seen.insert(t.id) {
            max += 1;
            t.id = max;
            seen.insert(t.id);
        }
    }
    a.next_id = max + 1;
}

fn rebuild_categories_from_transactions(a: &mut Admin) {
    let mut names: Vec<String> = a.transactions.iter().flat_map(|t| t.splits.iter().map(|s| s.category.clone())).filter(|s| !s.is_empty()).collect();
    names.sort();
    names.dedup();
    for n in names {
        if a.cat_index(&n).is_none() {
            a.categories.push(Category { name: n, parent: None, criteria: Vec::new() });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(out: &mut Vec<u8>, v: &str) {
        let u: Vec<u16> = v.encode_utf16().collect();
        out.extend(((u.len() * 2) as u32).to_be_bytes());
        for x in u {
            out.extend(x.to_be_bytes());
        }
    }

    #[test]
    fn small_file() {
        let mut b = Vec::new();
        b.extend(MAGIC.to_be_bytes());
        s(&mut b, "2_50");
        b.extend(12i32.to_be_bytes());
        s(&mut b, "");
        b.extend(1i32.to_be_bytes());
        s(&mut b, "0012345678");
        b.extend((2_440_588u32 + 14_000).to_be_bytes());
        s(&mut b, "HEMA");
        s(&mut b, "");
        s(&mut b, "");
        b.extend((-22.5f64).to_be_bytes());
        s(&mut b, "EUR");
        s(&mut b, "Betaalautomaat");
        s(&mut b, "BA");
        s(&mut b, "");
        b.extend((2_440_588u32 + 14_000).to_be_bytes());
        b.extend(3i32.to_be_bytes());
        b.extend(1i32.to_be_bytes());
        s(&mut b, "Supermarkt");
        s(&mut b, "");
        b.extend((-22.5f64).to_be_bytes());
        b.push(0);
        b.extend([0u8, 1u8]);
        s(&mut b, "");
        s(&mut b, "");
        b.push(0);
        b.extend(7i32.to_be_bytes());
        b.extend(0i32.to_be_bytes()); // types
        // root category with one child
        s(&mut b, "Categorieën");
        b.extend([0u8; 8]);
        b.extend(1i32.to_be_bytes());
        b.extend(0i32.to_be_bytes());
        b.extend([0u8; 8]);
        b.extend(1i32.to_be_bytes());
        s(&mut b, "Supermarkt");
        b.extend([0u8; 8]);
        b.extend(1i32.to_be_bytes());
        b.extend(0i32.to_be_bytes());
        b.extend([0u8; 8]);
        b.extend(0i32.to_be_bytes());
        b.extend(0i32.to_be_bytes()); // accounts
        let l = load(&b).unwrap();
        assert!(l.warnings.is_empty(), "{:?}", l.warnings);
        assert_eq!(l.admin.transactions.len(), 1);
        assert_eq!(l.admin.transactions[0].single_category(), Some("Supermarkt"));
        assert_eq!(l.admin.categories.len(), 1);
        assert_eq!(l.admin.transactions[0].id, 7);
        assert_eq!(l.admin.transactions[0].posted_date, NaiveDate::from_ymd_opt(1970, 1, 1).unwrap() + chrono::Duration::days(14_000));
    }

    /// Reads a real file given in BT_BAV and prints only counts and totals (run with --ignored).
    #[test]
    #[ignore]
    fn real_file() {
        let Ok(p) = std::env::var("BT_BAV") else { return };
        let b = std::fs::read(p).unwrap();
        let mut r = Reader { b: &b, pos: 0 };
        let _ = r.u32();
        let v = r.string().unwrap();
        let f = r.i32().unwrap();
        println!("version {v} format {f} size {}", b.len());
        match load(&b) {
            Ok(l) => {
                let a = &l.admin;
                let first = a.transactions.iter().map(|t| t.posted_date).min();
                let last = a.transactions.iter().map(|t| t.posted_date).max();
                println!("transactions {} categories {} accounts {} types {}", a.transactions.len(), a.categories.len(), a.accounts.len(), a.types.len());
                println!("dates {:?} .. {:?}", first, last);
                println!("total balance {:.2}", a.total_balance());
                println!("with splits {}  manual {}  transfers {}", a.transactions.iter().filter(|t| !t.splits.is_empty()).count(), a.transactions.iter().filter(|t| t.manual).count(), a.transactions.iter().filter(|t| t.transfer).count());
                println!("criteria {}", a.categories.iter().map(|c| c.criteria.len()).sum::<usize>());
                for w in &l.warnings {
                    println!("WARNING {w}");
                }
            }
            Err(e) => println!("ERROR {e}"),
        }
    }

    /// Split lines written with list version 2 have no "extra" flag.
    #[test]
    fn split_version_2() {
        let mut b = Vec::new();
        b.extend(MAGIC.to_be_bytes());
        s(&mut b, "2_40");
        b.extend(12i32.to_be_bytes());
        s(&mut b, "");
        b.extend(2i32.to_be_bytes());
        for id in [1i32, 2] {
            s(&mut b, "NL00DEMO0000000001");
            b.extend((2_440_588u32 + 20_000).to_be_bytes());
            s(&mut b, "Supermarkt");
            s(&mut b, "");
            s(&mut b, "Supermarkt Voorbeeld");
            b.extend((-9.12f64).to_be_bytes());
            s(&mut b, "EUR");
            s(&mut b, "bc");
            s(&mut b, "");
            s(&mut b, "");
            b.extend((2_440_588u32 + 20_000).to_be_bytes());
            b.extend(2i32.to_be_bytes());
            b.extend(1i32.to_be_bytes());
            s(&mut b, "Eten");
            s(&mut b, "");
            b.extend((-9.12f64).to_be_bytes());
            b.extend([0u8, 1u8]);
            s(&mut b, "");
            s(&mut b, "");
            b.push(0);
            b.extend(id.to_be_bytes());
        }
        b.extend(0i32.to_be_bytes()); // types
        s(&mut b, "Categorieën");
        b.extend([0u8; 8]);
        b.extend(1i32.to_be_bytes());
        b.extend(0i32.to_be_bytes());
        b.extend([0u8; 8]);
        b.extend(0i32.to_be_bytes());
        b.extend(0i32.to_be_bytes()); // accounts
        let l = load(&b).unwrap();
        assert!(l.warnings.is_empty(), "{:?}", l.warnings);
        assert_eq!(l.admin.transactions.len(), 2);
        assert_eq!(l.admin.transactions[1].single_category(), Some("Eten"));
        assert!(l.admin.transactions[1].manual);
    }
}
