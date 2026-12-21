//! Overzichten / Rekeningsaldo's: a dashboard over the period of the filter: income and expenses per
//! category (two rings), the accounts (balance at the end, in, out, net), the balance of each account
//! over time, and income, expenses and cumulative net per month. The same page is drawn on screen,
//! saved as PDF (A4 or A3) and printed.

use crate::app::App;
use crate::io_report::{axis_text, nice_step, short_label, GREEN, LINE, MONTHS_LONG, RED};
use crate::model::*;
use crate::pdf::{fit, text_width, Align, Doc, Op, Page, Paper};
use chrono::{Datelike, Duration, NaiveDate};
use eframe::egui::{self, Color32, Context, RichText};
use std::collections::{BTreeMap, HashMap};

pub const TITLE: &str = "Dashboard";
type Rgb = [u8; 3];

const ACCOUNT_COLORS: [Rgb; 10] = [[130, 170, 210], [210, 100, 220], [130, 180, 110], [225, 70, 70], [240, 170, 60], [90, 200, 200], [160, 130, 220], [200, 200, 90], [240, 130, 170], [150, 150, 150]];
const INCOME_COLORS: [Rgb; 8] = [[46, 160, 90], [20, 120, 40], [110, 200, 140], [150, 150, 150], [90, 110, 100], [60, 200, 70], [170, 220, 180], [40, 90, 60]];
const EXPENSE_COLORS: [Rgb; 14] = [
    [60, 210, 220],
    [20, 30, 230],
    [255, 150, 0],
    [230, 90, 90],
    [210, 160, 240],
    [160, 50, 90],
    [110, 110, 170],
    [255, 110, 20],
    [60, 230, 230],
    [200, 60, 20],
    [40, 40, 140],
    [200, 20, 110],
    [120, 100, 220],
    [70, 200, 70],
];

pub struct AccLine {
    pub name: String,
    pub color: Rgb,
    pub end: f64,
    pub bij: f64,
    pub af: f64,
    /// (date, balance after that day), starting with the balance before the period
    pub series: Vec<(NaiveDate, f64)>,
}

pub struct Dash {
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub income: Vec<(String, f64)>,
    pub expense: Vec<(String, f64)>,
    pub accounts: Vec<AccLine>,
    pub months: Vec<crate::io_report::Line>,
}

/// The slices of the two rings from the net amount per category: a group that comes out positive is
/// income, otherwise expense (like Inkomsten/Uitgaven). The groups are the main categories; when the
/// whole tree hangs under one main category, the groups below it. A ring with a single group shows
/// the groups inside that one. With `within`, only that category, split into the groups below it.
pub fn ring_groups(admin: &Admin, net: &HashMap<String, f64>, unknown: &str, within: Option<&str>) -> (Vec<(String, f64)>, Vec<(String, f64)>) {
    // the names from the main category down to the category itself
    let path = |name: &str| -> Vec<String> {
        if name.is_empty() {
            return vec![unknown.to_string()];
        }
        let Some(mut c) = admin.cat_index(name) else { return vec![name.to_string()] };
        let mut v = vec![admin.categories[c].name.clone()];
        while let Some(p) = admin.categories[c].parent {
            if v.len() > 50 {
                break;
            }
            v.push(admin.categories[p].name.clone());
            c = p;
        }
        v.reverse();
        v
    };
    let mut items: Vec<(Vec<String>, f64)> = net.iter().map(|(c, v)| (path(c), *v)).collect();
    let mut below = None;
    if let Some(w) = within {
        let place = |p: &[String]| p.iter().position(|n| n.eq_ignore_ascii_case(w));
        items.retain(|(p, _)| place(p).is_some());
        below = items.iter().find_map(|(p, _)| place(p)).map(|k| k + 1);
    }
    let at = |p: &[String], level: usize| p[level.min(p.len() - 1)].clone();
    let sum = |items: &[&(Vec<String>, f64)], level: usize| {
        let mut m: BTreeMap<String, f64> = BTreeMap::new();
        for (p, v) in items {
            *m.entry(at(p, level)).or_insert(0.0) += v;
        }
        m.retain(|_, v| v.abs() > 0.005);
        m
    };
    // the main categories that have amounts in categories below them; loose ones (Correctie) do not count
    let mut roots: Vec<&String> = items.iter().filter(|(p, v)| p.len() > 1 && v.abs() > 0.005).map(|(p, _)| &p[0]).collect();
    roots.sort();
    roots.dedup();
    let base = below.unwrap_or(if roots.len() == 1 { 1 } else { 0 });
    let deepest = items.iter().map(|x| x.0.len()).max().unwrap_or(1);
    let all: Vec<&(Vec<String>, f64)> = items.iter().collect();
    let mut groups = sum(&all, base);
    for sign in [1.0, -1.0] {
        let same: Vec<String> = groups.iter().filter(|(_, a)| **a * sign > 0.0).map(|(n, _)| n.clone()).collect();
        let [only] = same.as_slice() else { continue };
        let inside: Vec<&(Vec<String>, f64)> = items.iter().filter(|(p, _)| &at(p, base) == only).collect();
        if let Some(parts) = (base + 1..deepest).map(|level| sum(&inside, level)).find(|m| m.len() > 1) {
            // a part with the other sign goes to the other ring
            groups.remove(only);
            for (n, a) in parts {
                *groups.entry(n).or_insert(0.0) += a;
            }
        }
    }
    let ring = |sign: f64| {
        let mut v: Vec<(String, f64)> = groups.iter().filter(|(_, a)| **a * sign > 0.0).map(|(n, a)| (n.clone(), a.abs())).collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        v
    };
    (ring(1.0), ring(-1.0))
}

/// Net amount per category of the transactions in the filter (transfers left out).
pub fn net_per_category(app: &App) -> HashMap<String, f64> {
    let admin = &app.admin;
    let mut net: HashMap<String, f64> = HashMap::new();
    for &i in &app.shown {
        let t = &admin.transactions[i];
        if t.transfer {
            continue;
        }
        let parts: Vec<(String, f64)> = {
            let m: Vec<&Split> = t.main_splits().collect();
            if m.is_empty() { vec![(String::new(), t.amount)] } else { m.iter().map(|s| (s.category.clone(), s.amount)).collect() }
        };
        for (c, a) in parts {
            *net.entry(c).or_insert(0.0) += a;
        }
    }
    net
}

pub fn build(app: &App) -> Option<Dash> {
    let posted = app.settings.filter_posted;
    let admin = &app.admin;
    let dates: Vec<NaiveDate> = app.shown.iter().map(|&i| admin.transactions[i].filter_date(posted)).collect();
    let start = *dates.iter().min()?;
    let end = *dates.iter().max()?;
    // income and expenses per main category (transfers left out)
    let net = net_per_category(app);
    let (income, expense) = ring_groups(admin, &net, &app.settings.unknown_cat_text, None);
    // the accounts in the filter: all their transactions in the period
    let mut numbers: Vec<String> = app.shown.iter().map(|&i| admin.transactions[i].account.clone()).collect();
    numbers.sort();
    numbers.dedup();
    let mut accounts = Vec::new();
    for (k, num) in numbers.iter().enumerate() {
        let acc = admin.accounts.iter().find(|a| &a.number == num);
        let name = acc.map(|a| a.description.clone()).filter(|d| !d.is_empty()).unwrap_or_else(|| fmt_account(num, app.settings.account_format));
        let before = round2(admin.account_balance(num, Some(start - Duration::days(1)), posted));
        let mut per_day: BTreeMap<NaiveDate, f64> = BTreeMap::new();
        let (mut bij, mut af) = (0.0, 0.0);
        for t in admin.transactions.iter().filter(|t| &t.account == num) {
            let d = t.filter_date(posted);
            if d < start || d > end {
                continue;
            }
            *per_day.entry(d).or_insert(0.0) += t.amount;
            if t.amount >= 0.0 {
                bij += t.amount;
            } else {
                af += t.amount;
            }
        }
        let mut bal = before;
        let mut series = vec![(start, before)];
        for (d, v) in per_day {
            bal += v;
            series.push((d, round2(bal)));
        }
        accounts.push(AccLine { name, color: ACCOUNT_COLORS[k % ACCOUNT_COLORS.len()], end: round2(bal), bij: round2(bij), af: round2(af), series });
    }
    Some(Dash { start, end, income, expense, accounts, months: crate::io_report::build(app, 2) })
}

fn long_date(d: NaiveDate) -> String {
    format!("{} {} {}", d.day(), MONTHS_LONG[d.month0() as usize], d.year())
}

/// Colours of the page: on screen they follow the light or dark look, on paper they are light.
#[derive(Clone, Copy)]
pub struct Theme {
    pub panel: Rgb,
    pub plot: Rgb,
    pub text: Rgb,
    pub weak: Rgb,
    pub grid: Rgb,
    pub neg: Rgb,
}

impl Theme {
    pub fn paper(neg: Rgb) -> Theme {
        Theme { panel: [244, 244, 244], plot: [255, 255, 255], text: [0, 0, 0], weak: [90, 90, 90], grid: [205, 205, 205], neg }
    }
    pub fn screen(v: &egui::Visuals, neg: Rgb) -> Theme {
        if v.dark_mode {
            Theme { panel: [52, 54, 58], plot: [62, 64, 68], text: [230, 230, 230], weak: [170, 170, 170], grid: [90, 92, 96], neg }
        } else {
            Theme { panel: [236, 237, 240], plot: [255, 255, 255], text: [20, 20, 20], weak: [90, 90, 90], grid: [215, 215, 215], neg }
        }
    }
}

struct Ops<'a> {
    ops: &'a mut Vec<Op>,
    th: Theme,
}

impl Ops<'_> {
    fn text(&mut self, x: f32, y: f32, size: f32, bold: bool, color: Rgb, align: Align, t: impl Into<String>) {
        self.ops.push(Op::Text { x, y, size, bold, color, align, text: t.into() });
    }
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgb) {
        self.ops.push(Op::Rgb { x, y, w, h, color });
    }
    fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, color: Rgb) {
        self.ops.push(Op::Line { x1, y1, x2, y2, width, color });
    }
    /// A panel with its title; returns the inner area (x, y, w, h).
    fn panel(&mut self, x: f32, y: f32, w: f32, h: f32, title: &str) -> (f32, f32, f32, f32) {
        self.rect(x, y, w, h, self.th.panel);
        self.text(x + 9.0, y + 12.0, 11.0, true, self.th.text, Align::Left, title);
        (x + 9.0, y + 24.0, w - 18.0, h - 30.0)
    }

    /// Axes with grid lines and amounts on the left; returns (left, top, right, bottom, low, high).
    fn axes(&mut self, r: (f32, f32, f32, f32), lo: f64, hi: f64) -> (f32, f32, f32, f32, f64, f64) {
        let (mut lo, mut hi) = (lo.min(0.0), hi.max(0.0));
        if hi - lo < 1.0 {
            hi = lo + 1.0;
        }
        let step = nice_step(hi - lo, 5.0);
        hi = (hi / step).ceil() * step;
        lo = (lo / step).floor() * step;
        let label_w = text_width(&axis_text(hi.max(-lo) * if lo < 0.0 { -1.0 } else { 1.0 }), 7.0, false).max(text_width(&axis_text(hi), 7.0, false)) + 8.0;
        let (pl, pt, pr, pb) = (r.0 + label_w, r.1 + 2.0, r.0 + r.2, r.1 + r.3 - 12.0);
        self.rect(pl, pt, pr - pl, pb - pt, self.th.plot);
        let mut g = lo;
        while g <= hi + step * 0.01 {
            let y = pb - ((g - lo) / (hi - lo)) as f32 * (pb - pt);
            self.line(pl, y, pr, y, if g.abs() < step * 0.01 { 0.8 } else { 0.3 }, self.th.grid);
            self.text(pl - 4.0, y, 7.0, false, self.th.text, Align::Right, axis_text(g));
            g += step;
        }
        (pl, pt, pr, pb, lo, hi)
    }

    fn donut(&mut self, cx: f32, cy: f32, ro: f32, ri: f32, parts: &[(String, f64)], colors: &[Rgb]) {
        let total: f64 = parts.iter().map(|p| p.1).sum();
        if total <= 0.0 {
            self.ring(cx, cy, ro, ri, -90.0, 270.0, self.th.grid);
            return;
        }
        let mut a = -90.0f32;
        for (k, (_, v)) in parts.iter().enumerate() {
            let sweep = (*v / total) as f32 * 360.0;
            self.ring(cx, cy, ro, ri, a, a + sweep, colors[k % colors.len()]);
            a += sweep;
        }
    }

    /// A piece of a ring from angle a0 to a1 (degrees): one thick arc, so no seams show.
    fn ring(&mut self, cx: f32, cy: f32, ro: f32, ri: f32, a0: f32, a1: f32, color: Rgb) {
        let steps = (((a1 - a0) / 3.0).ceil() as usize).max(1);
        let r = (ro + ri) / 2.0;
        let pts = (0..=steps)
            .map(|s| {
                let a = (a0 + (a1 - a0) * s as f32 / steps as f32).to_radians();
                (cx + r * a.cos(), cy + r * a.sin())
            })
            .collect();
        self.ops.push(Op::Path { pts, width: ro - ri, color });
    }
}

/// The parts as shown with at most `max` names: the smallest ones together as "Overige".
fn at_most(parts: &[(String, f64)], max: usize) -> Vec<(String, f64)> {
    if parts.len() <= max.max(1) {
        return parts.to_vec();
    }
    let keep = max.max(1) - 1;
    let mut v = parts[..keep].to_vec();
    v.push((format!("Overige ({})", parts.len() - keep), parts[keep..].iter().map(|p| p.1).sum()));
    v
}

fn percent(v: f64, total: f64) -> String {
    let p = v / total * 100.0;
    if p < 1.0 { "<1%".into() } else { format!("{p:.0}%") }
}

/// The income ring above the expense ring, each with its title and under it the names with their
/// share, filling (w, h).
pub fn rings(income: &[(String, f64)], expense: &[(String, f64)], w: f32, h: f32, th: Theme) -> Vec<Op> {
    const TITLE_H: f32 = 38.0;
    const ROW: f32 = 18.0;
    const GAP: f32 = 10.0;
    const SMALLEST: f32 = 90.0;
    let mut ops = Vec::new();
    let mut o = Ops { ops: &mut ops, th };
    // the rings get what the names leave; with too many names the smallest groups go together
    let fixed = 2.0 * (TITLE_H + 2.0 * GAP);
    let rows = (((h - fixed - 2.0 * SMALLEST) / ROW).max(2.0) as usize).min(20);
    let income = at_most(income, (rows / 2).max(rows.saturating_sub(expense.len())).min(INCOME_COLORS.len()));
    let expense = at_most(expense, rows.saturating_sub(income.len()).min(EXPENSE_COLORS.len()));
    let size = ((h - fixed - ROW * (income.len().max(1) + expense.len().max(1)) as f32) / 2.0).min(w - 30.0).max(40.0);
    let mut y = 0.0;
    for (title, parts, colors) in [("Inkomsten", &income, &INCOME_COLORS[..]), ("Uitgaven", &expense, &EXPENSE_COLORS[..])] {
        o.text(w / 2.0, y + 18.0, 20.0, true, th.text, Align::Center, title);
        y += TITLE_H;
        o.donut(w / 2.0, y + size / 2.0, size / 2.0, size / 2.0 * 0.45, parts, colors);
        y += size + GAP;
        let total: f64 = parts.iter().map(|p| p.1).sum();
        let (left, right) = (12.0, w - 12.0);
        if parts.is_empty() {
            o.text(w / 2.0, y + ROW / 2.0, 13.0, false, th.text, Align::Center, "Geen bedragen");
            y += ROW;
        }
        for (k, (name, v)) in parts.iter().enumerate() {
            let mid = y + ROW / 2.0;
            o.rect(left, mid - 5.5, 11.0, 11.0, colors[k % colors.len()]);
            o.text(left + 18.0, mid, 13.0, false, th.text, Align::Left, fit(name, 13.0, false, (right - left - 62.0).max(20.0)));
            o.text(right, mid, 13.0, false, th.text, Align::Right, percent(*v, total));
            y += ROW;
        }
        y += GAP;
    }
    ops
}

/// Lays out the whole dashboard in the area (x0, y0, w, h), in points.
pub fn compose(d: &Dash, x0: f32, y0: f32, w: f32, h: f32, th: Theme) -> Vec<Op> {
    let mut ops = Vec::new();
    let mut o = Ops { ops: &mut ops, th };
    let gap = 10.0;
    o.text(x0 + w / 2.0, y0 + 10.0, 15.0, true, th.text, Align::Center, format!("{TITLE}  —  {} t/m {}", long_date(d.start), long_date(d.end)));
    let mut y = y0 + 26.0;
    let n = d.accounts.len();
    // row 1: Posten and Rekeningen
    let row1 = (24.0 + 17.0 * (n as f32 + 1.0) + 30.0).clamp(150.0, h * 0.42);
    let pw = (w - gap) * 0.34;
    posten(&mut o, d, x0, y, pw, row1);
    rekeningen(&mut o, d, x0 + pw + gap, y, w - pw - gap, row1);
    y += row1 + gap;
    // row 2: one chart per account; row 3: income, expenses, cumulative net
    let cols = if n <= 2 { n.max(1) } else if n <= 6 { 3 } else { 4 };
    let rows2 = n.div_ceil(cols);
    let rest = (y0 + h - y - gap * rows2 as f32).max(100.0);
    let unit = rest / (rows2 as f32 + 1.0);
    let cw = (w - gap * (cols as f32 - 1.0)) / cols as f32;
    for (k, a) in d.accounts.iter().enumerate() {
        let (r, c) = (k / cols, k % cols);
        balance_chart(&mut o, d, a, x0 + c as f32 * (cw + gap), y + r as f32 * (unit + gap), cw, unit);
    }
    y += rows2 as f32 * (unit + gap);
    let tw = (w - 2.0 * gap) / 3.0;
    let labels: Vec<String> = d.months.iter().map(|l| short_label(l.start, 2)).collect();
    bars(&mut o, "Inkomsten", &labels, &d.months.iter().map(|l| l.income).collect::<Vec<_>>(), GREEN, x0, y, tw, unit);
    bars(&mut o, "Uitgaven", &labels, &d.months.iter().map(|l| -l.expense).collect::<Vec<_>>(), RED, x0 + tw + gap, y, tw, unit);
    cum_line(&mut o, &labels, &d.months.iter().map(|l| l.cumulative).collect::<Vec<_>>(), x0 + 2.0 * (tw + gap), y, tw, unit);
    ops
}

fn c3(c: Color32) -> Rgb {
    [c.r(), c.g(), c.b()]
}

fn posten(o: &mut Ops, d: &Dash, x: f32, y: f32, w: f32, h: f32) {
    let (ix, iy, iw, ih) = o.panel(x, y, w, h, "Posten");
    let legend_rows = 4usize;
    let legend_h = 9.0 * legend_rows as f32 + 4.0;
    let r = ((iw / 2.0 - 10.0) / 2.0).min((ih - legend_h - 12.0) / 2.0).max(14.0);
    for (k, (title, parts, colors)) in [("Inkomsten", &d.income, &INCOME_COLORS[..]), ("Uitgaven", &d.expense, &EXPENSE_COLORS[..])].into_iter().enumerate() {
        let cx = ix + iw * (0.25 + 0.5 * k as f32);
        let cy = iy + 6.0 + r;
        o.donut(cx, cy, r, r * 0.42, parts, colors);
        o.text(cx, cy + r + 8.0, 8.0, true, o.th.text, Align::Center, title);
        // the biggest parts as a small legend
        let total: f64 = parts.iter().map(|p| p.1).sum();
        let lx = cx - iw * 0.23;
        let mut ly = cy + r + 19.0;
        for (j, (name, v)) in parts.iter().take(legend_rows).enumerate() {
            if ly > iy + ih {
                break;
            }
            o.rect(lx, ly - 3.0, 6.0, 6.0, colors[j % colors.len()]);
            let pct = if total > 0.0 { v / total * 100.0 } else { 0.0 };
            let t = format!("{} {:.0}%", fit(name, 7.0, false, iw * 0.46 - 30.0), pct);
            o.text(lx + 9.0, ly, 7.0, false, o.th.weak, Align::Left, t);
            ly += 9.0;
        }
    }
}

fn rekeningen(o: &mut Ops, d: &Dash, x: f32, y: f32, w: f32, h: f32) {
    let (ix, iy, iw, ih) = o.panel(x, y, w, h, "Rekeningen");
    let weights = [0.55, 2.0, 1.15, 1.05, 1.05, 1.05];
    let sum: f32 = weights.iter().sum();
    let cw: Vec<f32> = weights.iter().map(|k| iw * k / sum).collect();
    let n = d.accounts.len();
    let row = ((ih - 22.0) / (n as f32 + 1.0)).min(17.0);
    let heads = ["kleur", "rekening", "saldo eind", "bij", "af", "netto"];
    let mut cx = ix;
    for (k, t) in heads.iter().enumerate() {
        if k < 2 {
            o.text(cx + 3.0, iy + row / 2.0, 8.5, true, o.th.text, Align::Left, *t);
        } else {
            o.text(cx + cw[k] - 3.0, iy + row / 2.0, 8.5, true, o.th.text, Align::Right, *t);
        }
        cx += cw[k];
    }
    o.line(ix, iy + row, ix + iw, iy + row, 0.6, o.th.grid);
    let (mut te, mut tb, mut ta) = (0.0, 0.0, 0.0);
    for (r, a) in d.accounts.iter().enumerate() {
        let ry = iy + row * (r as f32 + 1.0);
        let my = ry + row / 2.0;
        o.ops.push(Op::Rgb { x: ix + 4.0, y: my - 4.5, w: (cw[0] - 10.0).min(22.0), h: 9.0, color: a.color });
        let net = a.bij + a.af;
        let col = |v: f64| if v < -0.0049 { o.th.neg } else { o.th.text };
        let vals = [(fmt_amount(a.end), col(a.end)), (fmt_amount(a.bij), o.th.text), (fmt_amount(a.af), col(a.af)), (fmt_amount(net), col(net))];
        o.text(ix + cw[0] + 3.0, my, 8.5, false, o.th.text, Align::Left, fit(&a.name, 8.5, false, cw[1] - 6.0));
        let mut cx = ix + cw[0] + cw[1];
        for (k, (t, c)) in vals.into_iter().enumerate() {
            o.text(cx + cw[k + 2] - 3.0, my, 8.5, false, c, Align::Right, t);
            cx += cw[k + 2];
        }
        o.line(ix, ry + row, ix + iw, ry + row, 0.3, o.th.grid);
        te += a.end;
        tb += a.bij;
        ta += a.af;
    }
    let total = format!("saldo eind: {}    bij: {}    af: {}    netto: {}", fmt_amount(te), fmt_amount(tb), fmt_amount(ta), fmt_amount(tb + ta));
    o.text(ix + iw, iy + ih - 4.0, 8.0, true, o.th.text, Align::Right, total);
}

/// Month labels along a date axis: the first of each month, thinned out when they do not fit.
fn month_ticks(start: NaiveDate, end: NaiveDate, width: f32) -> Vec<NaiveDate> {
    let mut out = Vec::new();
    let mut m = NaiveDate::from_ymd_opt(start.year(), start.month(), 1).unwrap();
    while m <= end {
        if m >= start || out.is_empty() {
            out.push(m.max(start));
        }
        m = crate::io_report::next_start(m, 2);
    }
    let every = ((out.len() as f32 * 42.0 / width.max(1.0)).ceil() as usize).max(1);
    out.into_iter().enumerate().filter(|(k, _)| k % every == 0).map(|(_, d)| d).collect()
}

fn balance_chart(o: &mut Ops, d: &Dash, a: &AccLine, x: f32, y: f32, w: f32, h: f32) {
    let inner = o.panel(x, y, w, h, &a.name);
    let lo = a.series.iter().map(|p| p.1).fold(f64::MAX, f64::min);
    let hi = a.series.iter().map(|p| p.1).fold(f64::MIN, f64::max);
    let (pl, pt, pr, pb, lo, hi) = o.axes(inner, lo, hi);
    let span = ((d.end - d.start).num_days().max(1) + 1) as f32;
    let x_of = |day: NaiveDate| pl + (day - d.start).num_days() as f32 / span * (pr - pl);
    let y_of = |v: f64| pb - ((v - lo) / (hi - lo)) as f32 * (pb - pt);
    for m in month_ticks(d.start, d.end, pr - pl) {
        let xx = x_of(m);
        o.line(xx, pt, xx, pb, 0.3, o.th.grid);
        o.text(xx, pb + 6.0, 7.0, false, o.th.text, Align::Center, short_label(m, 2));
    }
    // a step line: the balance stays level until the next day with transactions
    let mut prev: Option<(f32, f32)> = None;
    for &(day, v) in &a.series {
        let (xx, yy) = (x_of(day), y_of(v));
        if let Some((px, py)) = prev {
            o.line(px, py, xx, py, 1.2, a.color);
            o.line(xx, py, xx, yy, 1.2, a.color);
        }
        prev = Some((xx, yy));
    }
    if let Some((px, py)) = prev {
        o.line(px, py, pr, py, 1.2, a.color);
    }
}

fn bars(o: &mut Ops, title: &str, labels: &[String], vals: &[f64], color: Color32, x: f32, y: f32, w: f32, h: f32) {
    let inner = o.panel(x, y, w, h, title);
    let hi = vals.iter().copied().fold(0.0, f64::max);
    let lo = vals.iter().copied().fold(0.0, f64::min);
    let (pl, pt, pr, pb, lo, hi) = o.axes(inner, lo, hi);
    let n = vals.len().max(1);
    let gw = (pr - pl) / n as f32;
    let y_of = |v: f64| pb - ((v - lo) / (hi - lo)) as f32 * (pb - pt);
    let zero = y_of(0.0);
    let every = ((n as f32 * 34.0 / (pr - pl)).ceil() as usize).max(1);
    for (k, v) in vals.iter().enumerate() {
        let bx = pl + k as f32 * gw + gw * 0.12;
        let yy = y_of(*v);
        o.rect(bx, yy.min(zero), gw * 0.76, (yy - zero).abs(), c3(color));
        if k % every == 0 {
            o.text(bx + gw * 0.38, pb + 6.0, 7.0, false, o.th.text, Align::Center, labels[k].clone());
        }
    }
}

fn cum_line(o: &mut Ops, labels: &[String], vals: &[f64], x: f32, y: f32, w: f32, h: f32) {
    let inner = o.panel(x, y, w, h, "Cum. netto");
    let hi = vals.iter().copied().fold(0.0, f64::max);
    let lo = vals.iter().copied().fold(0.0, f64::min);
    let (pl, pt, pr, pb, lo, hi) = o.axes(inner, lo, hi);
    let n = vals.len().max(1);
    let gw = (pr - pl) / n as f32;
    let y_of = |v: f64| pb - ((v - lo) / (hi - lo)) as f32 * (pb - pt);
    let every = ((n as f32 * 34.0 / (pr - pl)).ceil() as usize).max(1);
    let pts: Vec<(f32, f32)> = vals.iter().enumerate().map(|(k, v)| (pl + (k as f32 + 0.5) * gw, y_of(*v))).collect();
    for p in pts.windows(2) {
        o.line(p[0].0, p[0].1, p[1].0, p[1].1, 1.5, c3(LINE));
    }
    for (k, (px, py)) in pts.iter().enumerate() {
        o.rect(px - 1.8, py - 1.8, 3.6, 3.6, c3(LINE));
        if k % every == 0 {
            o.text(*px, pb + 6.0, 7.0, false, o.th.text, Align::Center, labels[k].clone());
        }
    }
}

/// The dashboard as one printed page.
pub fn page_doc(d: &Dash, paper: Paper, landscape: bool, neg: Rgb) -> Doc {
    let (mut w, mut h) = paper.size();
    if landscape {
        std::mem::swap(&mut w, &mut h);
    }
    let m = 24.0;
    let page = Page { ops: compose(d, m, m, w - 2.0 * m, h - 2.0 * m, Theme::paper(neg)) };
    Doc { width: w, height: h, pages: vec![page] }
}

pub struct DashDlg {
    pub open: bool,
    paper: Paper,
    landscape: bool,
}

impl Default for DashDlg {
    fn default() -> Self {
        DashDlg { open: false, paper: Paper::A4, landscape: true }
    }
}

impl DashDlg {
    pub fn show(&mut self, app: &mut App, ctx: &Context) {
        if !self.open {
            return;
        }
        let mut open = true;
        let mut action: Option<u8> = None;
        let screen = ctx.content_rect();
        let size = [(screen.width() - 30.0).min(1400.0), (screen.height() - 50.0).min(950.0)];
        let dash = build(app);
        crate::app::popup(concat!(file!(), line!()), egui::Window::new("Rekeningsaldo's").id(egui::Id::new("dashboard")).open(&mut open).default_size(size).max_size(size)).show(ctx, |ui| {
            ui.horizontal(|ui| {
                // the same date and account filter as in the main window
                app.compact_filter(ui);
                ui.separator();
                if ui.add_enabled(dash.is_some(), egui::Button::new(RichText::new("🖨 Afdrukken..."))).on_hover_text("Kies een printer en druk het dashboard af op het gekozen papier").clicked() {
                    action = Some(1);
                }
                if ui.add_enabled(dash.is_some(), egui::Button::new("Opslaan als PDF...")).clicked() {
                    action = Some(2);
                }
                ui.separator();
                ui.label("Papier");
                egui::ComboBox::from_id_salt("dash_paper").width(60.0).selected_text(self.paper.name()).show_ui(ui, |ui| {
                    for p in [Paper::A4, Paper::A3] {
                        ui.selectable_value(&mut self.paper, p, p.name());
                    }
                });
                egui::ComboBox::from_id_salt("dash_orient").width(100.0).selected_text(if self.landscape { "Landschap" } else { "Portret" }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.landscape, true, "Landschap");
                    ui.selectable_value(&mut self.landscape, false, "Portret");
                });
            });
            ui.weak(format!("Over de {} transacties in het filter.", app.shown.len()));
            ui.separator();
            let Some(d) = &dash else {
                ui.weak("Er zijn geen transacties in het filter.");
                return;
            };
            let avail = ui.available_size();
            let (rect, _) = ui.allocate_exact_size(egui::vec2(avail.x, avail.y.max(520.0)), egui::Sense::hover());
            let th = Theme::screen(ui.visuals(), app.settings.color_neg);
            // laid out in points and drawn a little larger, so the text reads like the rest of the program
            let z = (app.settings.font_size / 10.0).clamp(1.1, 1.8);
            let ops = compose(d, 0.0, 0.0, rect.width() / z, rect.height() / z, th);
            crate::pdf::draw_ops(&ui.painter_at(rect), &ops, rect.min, z);
        });
        if let (Some(a), Some(d)) = (action, &dash) {
            let doc = page_doc(d, self.paper, self.landscape, app.settings.color_neg);
            if a == 1 {
                crate::print::print_or_tell(app, &doc, self.paper, self.landscape, TITLE);
            } else if let Some(mut path) = rfd::FileDialog::new().add_filter("pdf", &["pdf"]).set_file_name(format!("{TITLE}.pdf")).save_file() {
                if path.extension().is_none() {
                    path.set_extension("pdf");
                }
                match std::fs::write(&path, crate::pdf::write(&doc, TITLE)) {
                    Ok(()) => crate::app::open_with_system(&path),
                    Err(e) => app.info("Rekeningsaldo's", format!("Opslaan mislukt: {e}")),
                }
            }
        }
        self.open = open;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rings_split_below_a_single_main_category() {
        let mut a = Admin::default();
        for (name, parent) in [("Alles", None), ("In", Some(0)), ("Uit", Some(0)), ("Salaris", Some(1)), ("Rente", Some(1)), ("Huur", Some(2)), ("Vrij", Some(0)), ("Correctie", None), ("Werkkosten", Some(1))] {
            a.add_category(parent, name);
        }
        let net: HashMap<String, f64> = [("Salaris", 3000.0), ("Rente", 20.0), ("Huur", -900.0), ("Vrij", -300.0), ("", -10.0), ("Correctie", -5.0), ("Werkkosten", -40.0)].into_iter().map(|(n, v)| (n.to_string(), v)).collect();
        let (inc, exp) = ring_groups(&a, &net, "Onbekend", None);
        assert_eq!(inc, vec![("Salaris".to_string(), 3000.0), ("Rente".to_string(), 20.0)]);
        assert_eq!(exp, vec![("Uit".to_string(), 900.0), ("Vrij".to_string(), 300.0), ("Werkkosten".to_string(), 40.0), ("Onbekend".to_string(), 10.0), ("Correctie".to_string(), 5.0)]);
        // only the selected category: a group, a single category, one without amounts
        let names = |w: &str| {
            let (i, e) = ring_groups(&a, &net, "Onbekend", Some(w));
            let n = |v: Vec<(String, f64)>| v.into_iter().map(|x| x.0).collect::<Vec<_>>().join(",");
            (n(i), n(e))
        };
        assert_eq!(names("In"), ("Salaris,Rente".into(), "Werkkosten".into()));
        assert_eq!(names("Huur"), ("".into(), "Huur".into()));
        assert_eq!(names("Onbekend"), ("".into(), "Onbekend".into()));
        assert_eq!(names("Iets"), ("".into(), "".into()));
    }

    /// The groups in the rings for a real file, read only: set BT2_FILE, then
    /// cargo test -- --ignored rings_of_a_file --nocapture. Prints shares, no amounts.
    #[test]
    #[ignore]
    fn rings_of_a_file() {
        let Ok(file) = std::env::var("BT2_FILE") else { return };
        let a: Admin = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        let last = a.transactions.iter().map(|t| t.posted_date.year()).max().unwrap();
        let mut net: HashMap<String, f64> = HashMap::new();
        for t in a.transactions.iter().filter(|t| !t.transfer && t.posted_date.year() == last) {
            for s in t.main_splits() {
                *net.entry(s.category.clone()).or_insert(0.0) += s.amount;
            }
        }
        let within = std::env::var("BT2_CATEGORY").ok();
        let (inc, exp) = ring_groups(&a, &net, "Onbekend", within.as_deref());
        for (name, ring) in [("Inkomsten", inc), ("Uitgaven", exp)] {
            let total: f64 = ring.iter().map(|x| x.1).sum();
            println!("{name}: {}", ring.iter().map(|(n, v)| format!("{n} {:.0}%", v / total * 100.0)).collect::<Vec<_>>().join(", "));
        }
    }

    #[test]
    fn ring_names_fit() {
        let many: Vec<(String, f64)> = (0..25).map(|k| (format!("Groep {k}"), 100.0 - k as f64)).collect();
        let shown = at_most(&many, 5);
        assert_eq!((shown.len(), shown[4].0.as_str()), (5, "Overige (21)"));
        assert!((shown.iter().map(|p| p.1).sum::<f64>() - many.iter().map(|p| p.1).sum::<f64>()).abs() < 1e-6);
        assert_eq!((percent(0.2, 100.0).as_str(), percent(44.4, 100.0).as_str()), ("<1%", "44%"));
        for h in [420.0, 520.0, 900.0] {
            for (a, b) in [(1, 25), (25, 25), (0, 3), (1, 7)] {
                for op in rings(&many[..a], &many[..b], 300.0, h, Theme::paper([200, 0, 0])) {
                    if let Op::Text { y, .. } = op {
                        assert!(y <= h, "{y} > {h} with {a} and {b}");
                    }
                }
            }
        }
    }

    #[test]
    fn page_fits_and_writes() {
        let d0 = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let months: Vec<crate::io_report::Line> = (0..5)
            .map(|k| crate::io_report::Line { start: crate::io_report::next_start(d0, 2).with_month(k + 1).unwrap().with_year(2026).unwrap(), income: 4000.0, expense: -2900.0, budget: None, cumulative: 1100.0 * (k + 1) as f64 })
            .collect();
        let acc = |n: &str, c| AccLine { name: n.into(), color: c, end: 1000.0, bij: 500.0, af: -200.0, series: vec![(d0, 700.0), (d0 + Duration::days(40), 1200.0), (d0 + Duration::days(120), 1000.0)] };
        let d = Dash {
            start: d0,
            end: d0 + Duration::days(150),
            income: vec![("Inkomen".into(), 20000.0), ("Overig".into(), 1500.0)],
            expense: vec![("Wonen".into(), 6000.0), ("Boodschappen".into(), 4000.0), ("Auto".into(), 1500.0)],
            accounts: vec![acc("Betaalrekening", ACCOUNT_COLORS[0]), acc("Spaarrekening", ACCOUNT_COLORS[2]), acc("Kas", ACCOUNT_COLORS[1])],
            months,
        };
        for (paper, landscape) in [(Paper::A4, true), (Paper::A4, false), (Paper::A3, true)] {
            let doc = page_doc(&d, paper, landscape, [200, 0, 0]);
            assert_eq!(doc.pages.len(), 1);
            // everything stays on the page
            for op in &doc.pages[0].ops {
                if let Op::Rgb { x, y, w, h, .. } = op {
                    assert!(*x >= 0.0 && *y >= 0.0 && x + w <= doc.width + 0.5 && y + h <= doc.height + 0.5, "{op:?}");
                }
            }
        }
        let doc = page_doc(&d, Paper::A4, true, [200, 0, 0]);
        let pdf = crate::pdf::write(&doc, TITLE);
        assert!(pdf.starts_with(b"%PDF") && pdf.len() > 2000);
        std::fs::write(std::env::temp_dir().join("bt2_dashboard_test.pdf"), pdf).unwrap();
    }
}
