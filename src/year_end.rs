//! Year-end balances (Jaarsaldi): per account the official balance on 31 December of each year, from
//! the bank's year-end statement. When the balance in BankTrans2 differs, one correction transaction
//! is booked on 31 December of that year for the difference (category "Correctie"), to catch missing
//! entries. Changing the official value updates that same correction; no difference removes it.
//! Years are handled oldest first, because a correction carries on into the later balances.

use crate::model::*;
use chrono::NaiveDate;

/// Bank code that marks a year-end correction (so it can be found and updated).
pub const MARK: &str = "BT2-JAARSALDO";
pub const CATEGORY: &str = "Correctie";

pub fn is_correction(t: &Transaction) -> bool {
    t.bank_code == MARK
}

fn year_end(year: i32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, 12, 31).unwrap()
}

/// The correction booked for this account and year, if any (index in transactions).
pub fn correction_index(admin: &Admin, number: &str, year: i32) -> Option<usize> {
    admin.transactions.iter().position(|t| is_correction(t) && t.account == number && t.posted_date == year_end(year))
}

/// The balance on 31 December without the correction of that year (with those of earlier years).
pub fn balance_without_correction(admin: &Admin, number: &str, year: i32) -> f64 {
    let with = admin.account_balance(number, Some(year_end(year)), true);
    let own = correction_index(admin, number, year).map(|i| admin.transactions[i].amount).unwrap_or(0.0);
    round2(with - own)
}

pub struct Row {
    pub year: i32,
    /// the official balance, when filled in
    pub official: Option<f64>,
    /// the balance in BankTrans2 on 31 December, without this year's correction
    pub computed: f64,
    /// the correction booked for this year
    pub correction: Option<f64>,
}

impl Row {
    /// Official minus computed (what the correction should be).
    pub fn difference(&self) -> Option<f64> {
        self.official.map(|o| round2(o - self.computed))
    }
}

/// One row per year: from the first to the last year with transactions, plus any year with a value.
pub fn rows(admin: &Admin, number: &str) -> Vec<Row> {
    let Some(acc) = admin.accounts.iter().find(|a| a.number == number) else { return Vec::new() };
    let years: Vec<i32> = admin.transactions.iter().filter(|t| t.account == number).map(|t| t.posted_date.year_ce().1 as i32).collect();
    let (mut lo, mut hi) = (years.iter().min().copied(), years.iter().max().copied());
    for y in acc.year_ends.keys() {
        lo = Some(lo.map_or(*y, |l| l.min(*y)));
        hi = Some(hi.map_or(*y, |h| h.max(*y)));
    }
    let (Some(lo), Some(hi)) = (lo, hi) else { return Vec::new() };
    (lo..=hi)
        .map(|year| Row {
            year,
            official: acc.year_ends.get(&year).copied(),
            computed: balance_without_correction(admin, number, year),
            correction: correction_index(admin, number, year).map(|i| admin.transactions[i].amount),
        })
        .collect()
}

/// Books, updates or removes the corrections of this account so that every year with an official
/// value ends on that value. Returns how many corrections changed.
pub fn apply(admin: &mut Admin, number: &str) -> usize {
    let Some(acc) = admin.accounts.iter().find(|a| a.number == number) else { return 0 };
    let values: Vec<(i32, f64)> = acc.year_ends.iter().map(|(y, v)| (*y, *v)).collect();
    let mut changed = 0;
    // corrections of years without a value (any more) go
    let years: Vec<i32> = values.iter().map(|v| v.0).collect();
    let before = admin.transactions.len();
    admin.transactions.retain(|t| !(is_correction(t) && t.account == number && !years.contains(&(t.posted_date.year_ce().1 as i32))));
    changed += before - admin.transactions.len();
    for (year, official) in values {
        let diff = round2(official - balance_without_correction(admin, number, year));
        match (correction_index(admin, number, year), diff.abs() < 0.005) {
            (Some(i), true) => {
                admin.transactions.remove(i);
                changed += 1;
            }
            (Some(i), false) => {
                if (admin.transactions[i].amount - diff).abs() >= 0.005 {
                    let t = &mut admin.transactions[i];
                    t.amount = diff;
                    if let Some(s) = t.splits.first_mut() {
                        s.amount = diff;
                    }
                    changed += 1;
                }
            }
            (None, true) => {}
            (None, false) => {
                if admin.cat_index(CATEGORY).is_none() {
                    let _ = admin.add_category(None, CATEGORY);
                }
                let d = year_end(year);
                let t = Transaction {
                    id: admin.alloc_id(),
                    account: number.to_string(),
                    interest_date: d,
                    posted_date: d,
                    description: format!("Correctie jaarsaldo {year}"),
                    ref_name: "Jaarafsluiting".into(),
                    amount: diff,
                    bank_type: "Correctie".into(),
                    bank_code: MARK.into(),
                    remarks: format!("Officieel saldo 31-12-{year}: {}", fmt_amount(official)),
                    splits: vec![Split { category: CATEGORY.into(), remarks: String::new(), amount: diff, extra: false }],
                    manual: true,
                    ..Default::default()
                };
                admin.transactions.push(t);
                changed += 1;
            }
        }
        // keep the remark in step with the official value
        if let Some(i) = correction_index(admin, number, year) {
            admin.transactions[i].remarks = format!("Officieel saldo 31-12-{year}: {}", fmt_amount(official));
        }
    }
    changed
}

use chrono::Datelike;

#[cfg(test)]
mod tests {
    use super::*;

    fn tx(admin: &mut Admin, d: (i32, u32, u32), amount: f64) {
        let date = NaiveDate::from_ymd_opt(d.0, d.1, d.2).unwrap();
        let id = admin.alloc_id();
        admin.transactions.push(Transaction { id, account: "NL00DEMO1".into(), interest_date: date, posted_date: date, amount, ..Default::default() });
    }

    #[test]
    fn books_updates_and_removes() {
        let mut a = Admin::default();
        let mut acc = Account::new("NL00DEMO1");
        acc.start_balance = 100.0;
        a.accounts.push(acc);
        tx(&mut a, (2020, 3, 1), 50.0);
        tx(&mut a, (2021, 5, 1), -20.0);
        // official 2020: 160 (BankTrans2 has 150), official 2021: 135 (BankTrans2: 150 + 10 correction - 20 = 140)
        a.accounts[0].year_ends.insert(2020, 160.0);
        a.accounts[0].year_ends.insert(2021, 135.0);
        assert_eq!(apply(&mut a, "NL00DEMO1"), 2);
        let r = rows(&a, "NL00DEMO1");
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].correction, Some(10.0));
        assert_eq!(r[1].computed, 140.0);
        assert_eq!(r[1].correction, Some(-5.0));
        assert!((a.account_balance("NL00DEMO1", Some(year_end(2021)), true) - 135.0).abs() < 0.001);
        // running again changes nothing
        assert_eq!(apply(&mut a, "NL00DEMO1"), 0);
        // changing 2020 updates its correction; 2021 follows
        a.accounts[0].year_ends.insert(2020, 150.0);
        apply(&mut a, "NL00DEMO1");
        let r = rows(&a, "NL00DEMO1");
        assert_eq!(r[0].correction, None);
        assert_eq!(r[1].correction, Some(5.0));
        // removing the value removes the correction
        a.accounts[0].year_ends.remove(&2021);
        apply(&mut a, "NL00DEMO1");
        assert!(a.transactions.iter().all(|t| !is_correction(t)));
        assert!(a.cat_index(CATEGORY).is_some());
    }
}
