//! Right-click on a transaction, "Zoek ... op internet": web search results for the company in "Ten
//! name van" in a small window (DuckDuckGo's page without scripts). Only the cleaned name and the town
//! are sent, never an account number, amount or date, and only after the user asks for it.

use crate::app::App;
use eframe::egui::{self, Context, RichText};
use regex::Regex;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver};
use std::sync::OnceLock;
use std::time::Duration;

const AGENT: &str = "bank-transaction-viewer/1.0";
const MAX_HITS: usize = 8;

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).unwrap())
}

/// The company name without what the bank and payment services add to it.
pub fn clean_name(raw: &str) -> String {
    static PREFIX: OnceLock<Regex> = OnceLock::new();
    static VIA: OnceLock<Regex> = OnceLock::new();
    static LEGAL: OnceLock<Regex> = OnceLock::new();
    let s = re(&PREFIX, r"^\s*[A-Za-z][A-Za-z. ]{0,11}\*\s*").replace(raw, "");
    let s = re(&VIA, r"(?i)\s+(via|by|door)\s+(stg\s+)?(stichting\s+)?(mollie|buckaroo|adyen|pay\.nl|pay|multisafepay|stripe|klarna|worldline|ccv|sumup|icepay|sisow|paypal|tikkie|derdengelden).*$").replace(&s, "");
    let s = re(&LEGAL, r"(?i)(^|\s)(b\.?v\.?|n\.?v\.?|v\.?o\.?f\.?|gmbh|ltd\.?|inc\.?|s\.a\.|uab|ag)(\s|$)").replace_all(&s, " ");
    // shop and terminal numbers, IBANs
    s.split_whitespace().filter(|w| w.chars().filter(|c| c.is_ascii_digit()).count() < 2).collect::<Vec<_>>().join(" ")
}

/// The town from a card payment's description ("TOWN, 1234AB, NLD, 12:45").
pub fn town(description: &str) -> String {
    static TOWN: OnceLock<Regex> = OnceLock::new();
    re(&TOWN, r"^\s*([\p{L}][\p{L}' .\-]{1,40}),\s*[0-9A-Z ]{4,8},\s*[A-Z]{3}\b").captures(description).map(|c| c[1].trim().to_string()).unwrap_or_default()
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Hit {
    title: String,
    url: String,
    text: String,
}

#[derive(Clone, Default, Debug)]
pub struct Found {
    hits: Vec<Hit>,
    error: Option<String>,
}

/// Text of a piece of HTML: without tags, entities decoded, spaces joined.
fn plain(html: &str) -> String {
    static TAG: OnceLock<Regex> = OnceLock::new();
    static ENTITY: OnceLock<Regex> = OnceLock::new();
    let s = re(&TAG, r"<[^>]*>").replace_all(html, "");
    let s = re(&ENTITY, r"&(#x[0-9A-Fa-f]+|#[0-9]+|[A-Za-z]+);").replace_all(&s, |c: &regex::Captures| {
        let e = &c[1];
        let code = if let Some(h) = e.strip_prefix("#x") { u32::from_str_radix(h, 16).ok() } else { e.strip_prefix('#').and_then(|d| d.parse().ok()) };
        match (code.and_then(char::from_u32), e) {
            (Some(ch), _) => ch.to_string(),
            (_, "amp") => "&".into(),
            (_, "quot") => "\"".into(),
            (_, "lt") => "<".into(),
            (_, "gt") => ">".into(),
            (_, "nbsp") => " ".into(),
            _ => c[0].to_string(),
        }
    });
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The results on the page; advertisements (which link through y.js) are left out.
fn hits(page: &str) -> Vec<Hit> {
    static TITLE: OnceLock<Regex> = OnceLock::new();
    static TEXT: OnceLock<Regex> = OnceLock::new();
    let title = re(&TITLE, r#"(?s)^[^>]*?href="([^"]+)"[^>]*>(.*?)</a>"#);
    let text = re(&TEXT, r#"(?s)class="result__snippet"[^>]*>(.*?)</a>"#);
    let mut out: Vec<Hit> = Vec::new();
    for part in page.split(r#"class="result__a""#).skip(1) {
        let Some(c) = title.captures(part) else { continue };
        let href = c[1].replace("&amp;", "&");
        let url = match href.split_once("uddg=") {
            Some((_, u)) => decode(u.split('&').next().unwrap_or("")),
            None => href,
        };
        if web(&url).is_none() || url.contains("duckduckgo.com/y.js") || out.iter().any(|h| h.url == url) {
            continue;
        }
        out.push(Hit { title: plain(&c[2]), url, text: text.captures(part).map(|c| plain(&c[1])).unwrap_or_default() });
        if out.len() == MAX_HITS {
            break;
        }
    }
    out
}

/// Runs on its own thread.
fn search(name: &str, town: &str) -> Found {
    let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(15))).user_agent(AGENT).tls_config(tls).build().into();
    let q = if town.is_empty() || name.to_lowercase().contains(&town.to_lowercase()) { name.to_string() } else { format!("{name} {town}") };
    let page = agent.get("https://html.duckduckgo.com/html/").query("q", &q).query("kl", "nl-nl").call().and_then(|mut r| r.body_mut().read_to_string());
    match page {
        Ok(p) => {
            let hits = hits(&p);
            // the engine sometimes asks whether a person is searching: that is for the browser
            let asks = hits.is_empty() && (p.contains("anomaly") || p.contains("captcha"));
            Found { hits, error: asks.then(|| "de zoekmachine laat nu geen zoekopdracht vanuit het programma toe. Gebruik 'Zoek in browser'.".to_string()) }
        }
        Err(e) => Found { hits: Vec::new(), error: Some(e.to_string()) },
    }
}

/// The site of a web address, as shown under a result.
fn site(url: &str) -> String {
    let s = url.split_once("://").map_or(url, |x| x.1);
    s.split(['/', '?', '#']).next().unwrap_or(s).trim_start_matches("www.").to_string()
}

/// A web address from outside: only http(s) is opened.
fn web(url: &str) -> Option<String> {
    let u = url.trim();
    let l = u.to_lowercase();
    if l.starts_with("https://") || l.starts_with("http://") {
        Some(u.to_string())
    } else if !u.is_empty() && !u.contains(':') && !u.contains(char::is_whitespace) && u.contains('.') {
        Some(format!("https://{u}"))
    } else {
        None
    }
}

fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[derive(Default)]
pub struct CompanyDlg {
    open: bool,
    raw: String,
    name: String,
    town: String,
    wait: Option<Receiver<Found>>,
    found: Option<Found>,
    /// searched before in this session
    cache: HashMap<(String, String), Found>,
}

impl CompanyDlg {
    pub fn open(&mut self, raw: &str, description: &str, ctx: &Context) {
        self.open = true;
        self.raw = raw.trim().to_string();
        self.name = clean_name(raw);
        self.town = town(description);
        self.start(ctx);
    }

    fn start(&mut self, ctx: &Context) {
        self.name = self.name.trim().to_string();
        self.town = self.town.trim().to_string();
        self.wait = None;
        self.found = None;
        if self.name.is_empty() {
            return;
        }
        if let Some(f) = self.cache.get(&(self.name.clone(), self.town.clone())) {
            self.found = Some(f.clone());
            return;
        }
        let (tx, rx) = channel();
        let (name, town, ctx) = (self.name.clone(), self.town.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(search(&name, &town));
            ctx.request_repaint();
        });
        self.wait = Some(rx);
    }

    /// Made-up result for a screenshot: nothing is sent.
    pub fn demo(&mut self) {
        self.open = true;
        self.raw = "BCK*Versmarkt Voorbeeld 1234".into();
        self.name = clean_name(&self.raw);
        self.town = "Utrecht".into();
        let h = |a: &str, u: &str, t: &str| Hit { title: a.into(), url: u.into(), text: t.into() };
        self.found = Some(Found {
            hits: vec![
                h("Versmarkt Voorbeeld | Homepage", "https://www.example.com/", "Versmarkt Voorbeeld is een verzonnen supermarktketen voor deze schermafdruk. Bekijk de openingstijden en de aanbiedingen."),
                h("Contact - Versmarkt Voorbeeld", "https://www.example.com/contact", "Voorbeeldstraat 1, 1234 AB Utrecht. Bel de klantenservice: 030 000 0000."),
                h("Versmarkt Voorbeeld - Bedrijvengids", "https://www.example.org/versmarkt", "Adres, telefoonnummer en openingstijden van Versmarkt Voorbeeld in Utrecht."),
            ],
            error: None,
        });
    }

    pub fn show(&mut self, _app: &mut App, ctx: &Context) {
        if !self.open {
            return;
        }
        if let Some(rx) = &self.wait {
            match rx.try_recv() {
                Ok(f) => {
                    if f.error.is_none() {
                        self.cache.insert((self.name.clone(), self.town.clone()), f.clone());
                    }
                    self.found = Some(f);
                    self.wait = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.found = Some(Found { error: Some("het zoeken is afgebroken".into()), ..Default::default() });
                    self.wait = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(200)),
            }
        }
        let mut open = true;
        let mut again = false;
        crate::app::popup("company_dlg", egui::Window::new("Bedrijfsgegevens").open(&mut open).collapsible(false).resizable(false)).show(ctx, |ui| {
            ui.set_width(560.0);
            ui.weak(format!("Ten name van: {}", self.raw));
            let busy = self.wait.is_some();
            ui.horizontal(|ui| {
                ui.label("Naam");
                let a = ui.add_enabled(!busy, egui::TextEdit::singleline(&mut self.name).desired_width(240.0));
                ui.label("Plaats");
                let b = ui.add_enabled(!busy, egui::TextEdit::singleline(&mut self.town).desired_width(110.0));
                let enter = (a.lost_focus() || b.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Enter));
                again = ui.add_enabled(!busy, egui::Button::new("Zoeken")).clicked() || enter;
            });
            ui.separator();
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Zoeken op internet...");
                });
            }
            if self.name.trim().is_empty() && !busy && self.found.is_none() {
                ui.label("Vul een naam in om te zoeken.");
            }
            if let Some(f) = &self.found {
                if let Some(e) = &f.error {
                    ui.colored_label(egui::Color32::RED, format!("Zoeken is niet gelukt: {e}"));
                } else if f.hits.is_empty() {
                    ui.label("Niets gevonden. Pas de naam of plaats aan, of zoek verder in de browser.");
                }
                egui::ScrollArea::vertical().max_height(380.0).auto_shrink([false, true]).show(ui, |ui| {
                    for h in &f.hits {
                        let Some(u) = web(&h.url) else { continue };
                        ui.hyperlink_to(RichText::new(&h.title).size(15.5), &u).on_hover_text(&u);
                        ui.weak(site(&u));
                        if !h.text.is_empty() {
                            ui.add(egui::Label::new(&h.text).wrap());
                        }
                        ui.add_space(8.0);
                    }
                });
            }
            if !self.name.trim().is_empty() {
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Zoek in browser").clicked() {
                        let q = encode(format!("{} {}", self.name.trim(), self.town.trim()).trim());
                        ui.ctx().open_url(egui::OpenUrl::new_tab(format!("https://duckduckgo.com/?q={q}")));
                    }
                    if ui.button("Zoek bij KvK").on_hover_text("Handelsregister van de Kamer van Koophandel").clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(format!("https://www.kvk.nl/zoeken/?source=all&q={}", encode(self.name.trim()))));
                    }
                });
            }
            ui.weak("Resultaten van DuckDuckGo. Alleen de naam en plaats hierboven worden verstuurd.");
        });
        if again {
            self.start(ctx);
        }
        if !open || (ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !ctx.egui_wants_keyboard_input()) {
            self.open = false;
            self.wait = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_bank_names() {
        assert_eq!(clean_name("BCK*Versmarkt Voorbeeld 1234"), "Versmarkt Voorbeeld");
        assert_eq!(clean_name("CCV*Garage Demo"), "Garage Demo");
        assert_eq!(clean_name("Voorbeeld Groep B.V."), "Voorbeeld Groep");
        assert_eq!(clean_name("Voorbeeld Beheer B.V. via Mollie"), "Voorbeeld Beheer");
        assert_eq!(clean_name("LOTERIJ DEMO BY BUCKAROO"), "LOTERIJ DEMO");
        assert_eq!(clean_name("Demo NL00DEMO0000000001"), "Demo");
        assert_eq!(town("OOST-VOORBEELD, 1234AB, NLD, 12:45"), "OOST-VOORBEELD");
        assert_eq!(town("Factuur 123, betaling"), "");
    }

    #[test]
    fn reads_results() {
        let page = r##"<a rel="nofollow" class="result__a" href="//duckduckgo.com/y.js?ad_domain=x.nl">Advertentie</a>
            <a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fwww.example.com%2Fa%2Db%2F&amp;rut=1">Demo &amp; Zoon | Home</a>
            <a class="result__snippet" href="//x">Demo is het <b>bedrijf</b> achter
              de demo&#x27;s.</a>
            <a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fwww.example.com%2Fa%2Db%2F&amp;rut=2">Dubbel</a>"##;
        assert_eq!(hits(page), vec![Hit { title: "Demo & Zoon | Home".into(), url: "https://www.example.com/a-b/".into(), text: "Demo is het bedrijf achter de demo's.".into() }]);
        assert_eq!(site("https://www.example.com/a-b/"), "example.com");
    }

    #[test]
    fn opens_only_web_addresses() {
        assert_eq!(web("www.example.com").as_deref(), Some("https://www.example.com"));
        assert_eq!(web("file:///c:/x.exe"), None);
        assert_eq!(web("javascript:1"), None);
    }

    /// Needs internet: cargo test -- --ignored live_lookup --nocapture
    #[test]
    #[ignore]
    fn live_lookup() {
        let f = search(&clean_name("CCV*HEMA B.V. 1234"), "Utrecht");
        println!("{f:#?}");
        assert!(f.error.is_none() && f.hits.iter().any(|h| h.url.contains("hema.nl")));
    }
}
