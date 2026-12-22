//! Bestand / Gegevens overnemen: copy everything of a previous BankTrans2 copy into this one —
//! administrations, backups, the Import folder, import formats (Profiles), attachments (Bijlagen)
//! and the settings. Offered automatically the first time a new copy starts.
//!
//! Nothing is moved or deleted: the old copy stays as it was. Files that already exist here are kept,
//! except import formats, where the old (possibly changed) version wins.

use crate::app::App;
use crate::model::Admin;
use crate::settings::{self, Settings};
use eframe::egui::{self, Context, RichText};
use std::path::{Path, PathBuf};

/// Where one BankTrans2 copy keeps its things.
#[derive(Clone, Debug)]
pub struct Home {
    pub root: PathBuf,
    pub settings: Option<PathBuf>,
    pub admins: PathBuf,
    pub backup: PathBuf,
    pub import: PathBuf,
    pub profiles: PathBuf,
    pub attachments: PathBuf,
}

#[derive(Default, Clone, Debug)]
pub struct Counts {
    pub admins: usize,
    pub backups: usize,
    pub imports: usize,
    pub profiles: usize,
    pub attachments: usize,
}

fn files(dir: &Path, ext: &[&str]) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    rd.flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter(|p| ext.is_empty() || p.extension().map(|e| ext.iter().any(|x| e.eq_ignore_ascii_case(x))).unwrap_or(false))
        .collect()
}

fn count_tree(dir: &Path) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    rd.flatten().map(|e| e.path()).map(|p| if p.is_dir() { count_tree(&p) } else { 1 }).sum()
}

fn same(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

impl Home {
    /// A folder as a BankTrans2 home, if it holds anything of one.
    pub fn at(root: &Path) -> Option<Home> {
        let admins = if root.join("Administraties").is_dir() { root.join("Administraties") } else { root.to_path_buf() };
        let mut settings_file = Some(root.join("settings.json")).filter(|p| p.is_file());
        // the oldest versions kept settings in AppData and the rest in Documents\BankTrans2
        if settings_file.is_none() && same(root, &settings::documents_dir()) {
            settings_file = Some(settings::appdata_settings()).filter(|p| p.is_file());
        }
        let h = Home {
            root: root.to_path_buf(),
            settings: settings_file,
            admins,
            backup: root.join("Backup"),
            import: root.join("Import"),
            profiles: root.join("Profiles"),
            attachments: root.join("Bijlagen"),
        };
        let c = h.counts();
        if h.settings.is_some() || c.admins > 0 || c.backups > 0 || c.profiles > 0 {
            Some(h)
        } else {
            None
        }
    }

    /// This copy's own places.
    pub fn this() -> Home {
        let s = settings::path();
        Home {
            root: s.parent().map(|p| p.to_path_buf()).unwrap_or_default(),
            settings: Some(s),
            admins: settings::default_admin_dir(),
            backup: settings::default_backup_dir(),
            import: settings::default_import_dir(),
            profiles: crate::profiles::folder(),
            attachments: settings::default_attachment_dir(),
        }
    }

    pub fn counts(&self) -> Counts {
        Counts {
            admins: files(&self.admins, &["bt2", "bav"]).len(),
            backups: count_tree(&self.backup),
            imports: count_tree(&self.import),
            profiles: files(&self.profiles, &["xml"]).len(),
            attachments: count_tree(&self.attachments),
        }
    }

    fn modified(&self) -> std::time::SystemTime {
        let p = self.settings.clone().unwrap_or_else(|| self.root.clone());
        std::fs::metadata(p).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH)
    }
}

/// The list of copies that have run on this PC (each copy adds itself), in AppData.
fn installs_file() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("BankTrans2").join("installs.json")
}

fn read_installs() -> Vec<String> {
    std::fs::read_to_string(installs_file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Remember where this copy keeps its data, so a later copy can find it.
pub fn register() {
    let me = Home::this().root.to_string_lossy().to_string();
    let mut list = read_installs();
    if list.iter().any(|x| x.eq_ignore_ascii_case(&me)) {
        return;
    }
    list.push(me);
    let f = installs_file();
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(t) = serde_json::to_string_pretty(&list) {
        let _ = std::fs::write(f, t);
    }
}

/// Previous copies: those that registered themselves, copies next to this one (an unzipped older
/// release in the same folder) and the Documents\BankTrans2 folder of the first versions. Newest first.
pub fn find_previous() -> Vec<Home> {
    let me = Home::this();
    let mut roots: Vec<PathBuf> = read_installs().into_iter().map(PathBuf::from).collect();
    if let Some(exe_dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())) {
        for base in exe_dir.ancestors().skip(1).take(2) {
            let Ok(rd) = std::fs::read_dir(base) else { continue };
            for e in rd.flatten().take(300) {
                let p = e.path();
                if p.is_dir() && (p.join("BankTrans2.exe").is_file() || p.join("data").is_dir()) {
                    roots.push(p.clone());
                    roots.push(p.join("data"));
                }
            }
        }
    }
    roots.push(settings::documents_dir());
    let mut out: Vec<Home> = Vec::new();
    for r in roots {
        if !r.is_dir() || same(&r, &me.root) || same(&r, &me.admins) || out.iter().any(|h| same(&h.root, &r)) {
            continue;
        }
        if let Some(h) = Home::at(&r) {
            out.push(h);
        }
    }
    out.sort_by_key(|h| std::cmp::Reverse(h.modified()));
    out
}

#[derive(Clone, Copy)]
pub struct What {
    pub admins: bool,
    pub backups: bool,
    pub imports: bool,
    pub profiles: bool,
    pub attachments: bool,
    pub settings: bool,
    /// put the categories and their criteria in the administration that is open
    pub categories: bool,
}

impl Default for What {
    fn default() -> Self {
        What { admins: true, backups: true, imports: true, profiles: true, attachments: true, settings: true, categories: true }
    }
}

#[derive(Default)]
pub struct Report {
    pub copied: usize,
    pub kept: usize,
    pub errors: Vec<String>,
    pub lines: Vec<String>,
}

/// Copies a folder tree. `overwrite`: replace files that exist here already.
fn copy_tree(from: &Path, to: &Path, overwrite: bool, r: &mut Report) -> usize {
    let Ok(rd) = std::fs::read_dir(from) else { return 0 };
    if same(from, to) {
        return 0;
    }
    let _ = std::fs::create_dir_all(to);
    let mut n = 0;
    for e in rd.flatten() {
        let p = e.path();
        let t = to.join(e.file_name());
        if p.is_dir() {
            n += copy_tree(&p, &t, overwrite, r);
        } else if t.exists() && !overwrite {
            r.kept += 1;
        } else {
            if t.exists() {
                // backups are read-only; allow replacing an import format only
                if let Ok(m) = std::fs::metadata(&t) {
                    let mut perm = m.permissions();
                    #[allow(clippy::permissions_set_readonly_false)]
                    perm.set_readonly(false);
                    let _ = std::fs::set_permissions(&t, perm);
                }
            }
            match std::fs::copy(&p, &t) {
                Ok(_) => n += 1,
                Err(e) => r.errors.push(format!("{}: {e}", p.display())),
            }
        }
    }
    n
}

/// A path inside `from` becomes the same path inside `to`; other paths stay.
fn rebase(p: &str, from: &Path, to: &Path) -> Option<String> {
    let pp = Path::new(p);
    let rest = pp.strip_prefix(from).ok()?;
    Some(to.join(rest).to_string_lossy().to_string())
}

fn points_into(p: &str, dir: &Path) -> bool {
    !p.is_empty() && (Path::new(p).starts_with(dir) || same(Path::new(p), dir))
}

/// Copies the administrations. Folder settings inside an administration that point to the old
/// copy's own folders are cleared, so the new copy uses its own.
fn copy_admins(src: &Home, dst: &Home, r: &mut Report) -> usize {
    let _ = std::fs::create_dir_all(&dst.admins);
    let mut n = 0;
    for f in files(&src.admins, &["bt2", "bav"]) {
        let t = dst.admins.join(f.file_name().unwrap_or_default());
        if t.exists() {
            r.kept += 1;
            continue;
        }
        let bytes = match std::fs::read(&f) {
            Ok(b) => b,
            Err(e) => {
                r.errors.push(format!("{}: {e}", f.display()));
                continue;
            }
        };
        let mut out = bytes.clone();
        if let Ok(mut a) = serde_json::from_slice::<Admin>(&bytes) {
            let mut changed = false;
            for (field, dir) in [(&mut a.backup_dir, &src.backup), (&mut a.import_dir, &src.import), (&mut a.attachment_dir, &src.attachments)] {
                if points_into(field, dir) {
                    field.clear();
                    changed = true;
                }
            }
            if changed {
                if let Ok(b) = serde_json::to_vec(&a) {
                    out = b;
                }
            }
        }
        match std::fs::write(&t, out) {
            Ok(()) => n += 1,
            Err(e) => r.errors.push(format!("{}: {e}", t.display())),
        }
    }
    n
}

/// The old copy's settings, with paths into its own folders moved to this copy's folders.
fn moved_settings(src: &Home, dst: &Home) -> Option<Settings> {
    let text = std::fs::read_to_string(src.settings.as_ref()?).ok()?;
    let mut s: Settings = serde_json::from_str(&text).ok()?;
    let fix = |p: &str| rebase(p, &src.admins, &dst.admins).filter(|n| Path::new(n).exists()).unwrap_or_else(|| p.to_string());
    s.file_name = fix(&s.file_name);
    s.recent_files = s.recent_files.iter().map(|p| fix(p)).collect();
    if points_into(&s.data_dir, &src.root) {
        s.data_dir.clear();
    }
    Some(s)
}

/// The administration of the old copy whose categories are used: the last one that was open there, else
/// the newest. Not one with a password.
fn categories_source(src: &Home) -> Result<(PathBuf, Admin), String> {
    let last = src
        .settings
        .as_ref()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str::<Settings>(&t).ok())
        .map(|s| PathBuf::from(s.file_name))
        .filter(|p| p.is_file());
    let newest = || files(&src.admins, &["bt2", "bav"]).into_iter().max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH));
    let f = last.or_else(newest).ok_or("geen administratie gevonden")?;
    let bytes = std::fs::read(&f).map_err(|e| format!("{}: {e}", f.display()))?;
    let name = f.file_name().unwrap_or_default().to_string_lossy().to_string();
    let a = if bytes.starts_with(&crate::bav::MAGIC.to_be_bytes()) {
        crate::bav::load(&bytes).map_err(|e| format!("{name}: {e}"))?.admin
    } else {
        serde_json::from_slice::<Admin>(&bytes).map_err(|_| format!("{name} is geen BankTrans bestand"))?
    };
    if !a.password.is_empty() {
        return Err(format!("{name} heeft een wachtwoord; open die administratie zelf"));
    }
    Ok((f, a))
}

/// Puts the old copy's categories in the open administration; the text for the report.
fn take_categories(src: &Home, app: &mut App) -> Result<String, String> {
    let (f, old) = categories_source(src)?;
    let name = f.file_name().unwrap_or_default().to_string_lossy().to_string();
    // a new, empty administration only has the standard categories: these make place
    if app.path.is_none() && !app.dirty && app.admin.transactions.is_empty() {
        app.admin.categories.clear();
        // these are positions in the list
        app.cat_selected = None;
        app.tree_cats.clear();
    }
    let (added, filled) = app.admin.merge_categories(&old);
    if added + filled == 0 {
        return Ok("Categorieën: waren er al".into());
    }
    app.changed();
    Ok(format!("Categorieën uit {name}: {added} toegevoegd, {filled} kregen criteria. Sla de administratie op om ze te bewaren."))
}

pub fn copy_from(src: &Home, what: What) -> Report {
    copy_between(src, &Home::this(), what)
}

pub fn copy_between(src: &Home, dst: &Home, what: What) -> Report {
    let mut r = Report::default();
    if what.admins {
        let n = copy_admins(src, dst, &mut r);
        r.copied += n;
        r.lines.push(format!("Administraties: {n}"));
    }
    if what.backups {
        let n = copy_tree(&src.backup, &dst.backup, false, &mut r);
        r.copied += n;
        r.lines.push(format!("Backups: {n}"));
    }
    if what.imports {
        let n = copy_tree(&src.import, &dst.import, false, &mut r);
        r.copied += n;
        r.lines.push(format!("Importmap: {n}"));
    }
    if what.profiles {
        // the old copy's formats win: they may have been changed there
        let shipped_old = std::fs::read_to_string(src.profiles.join("shipped.txt")).unwrap_or_default();
        let shipped_new = std::fs::read_to_string(dst.profiles.join("shipped.txt")).unwrap_or_default();
        let n = copy_tree(&src.profiles, &dst.profiles, true, &mut r);
        let mut names: Vec<&str> = shipped_old.lines().chain(shipped_new.lines()).filter(|l| !l.trim().is_empty()).collect();
        names.sort();
        names.dedup();
        let _ = std::fs::write(dst.profiles.join("shipped.txt"), names.join("\n"));
        r.copied += n;
        r.lines.push(format!("Importformaten: {n}"));
    }
    if what.attachments {
        let n = copy_tree(&src.attachments, &dst.attachments, false, &mut r);
        r.copied += n;
        r.lines.push(format!("Bijlagen: {n}"));
    }
    if what.settings {
        if let (Some(s), Some(p)) = (moved_settings(src, dst), dst.settings.as_ref()) {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            match serde_json::to_string_pretty(&s).map_err(|e| e.to_string()).and_then(|t| std::fs::write(p, t).map_err(|e| e.to_string())) {
                Ok(()) => r.lines.push("Instellingen: overgenomen".into()),
                Err(e) => r.errors.push(format!("{}: {e}", p.display())),
            }
        }
    }
    r
}

/// The window.
#[derive(Default)]
pub struct MigrateDlg {
    open: bool,
    homes: Vec<(Home, Counts)>,
    sel: usize,
    what: What,
    first_run: bool,
}

impl MigrateDlg {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self, first_run: bool) {
        self.homes = find_previous().into_iter().map(|h| {
            let c = h.counts();
            (h, c)
        }).collect();
        self.sel = 0;
        self.what = What::default();
        self.first_run = first_run;
        self.open = !first_run || !self.homes.is_empty();
    }

    pub fn show(&mut self, app: &mut App, ctx: &Context) {
        if !self.open {
            return;
        }
        let mut open = true;
        let mut go = false;
        let mut pick = false;
        egui::Window::new("Gegevens overnemen van een vorige versie").open(&mut open).collapsible(false).resizable(false).min_width(640.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            if self.first_run {
                ui.label(RichText::new("Dit is de eerste keer dat deze versie van BankTrans2 start.").strong());
            }
            ui.label("Neem alles over van een vorige versie: administraties (met hun categorieën), backups, de importmap, importformaten, bijlagen en instellingen. De vorige versie blijft ongewijzigd.");
            ui.add_space(6.0);
            if self.homes.is_empty() {
                ui.weak("Er is geen vorige versie gevonden. Kies de map van de vorige versie (de map met BankTrans2.exe, of de map 'data').");
            }
            for (k, (h, c)) in self.homes.iter().enumerate() {
                let text = format!(
                    "{}\n    {} administraties, {} backups, {} in importmap, {} importformaten, {} bijlagen{}",
                    h.root.display(),
                    c.admins,
                    c.backups,
                    c.imports,
                    c.profiles,
                    c.attachments,
                    if h.settings.is_some() { ", instellingen" } else { "" }
                );
                if ui.radio(self.sel == k, text).clicked() {
                    self.sel = k;
                }
            }
            if ui.button("Andere map kiezen...").clicked() {
                pick = true;
            }
            if !self.homes.is_empty() {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.what.admins, "Administraties");
                    ui.checkbox(&mut self.what.categories, "Categorieën").on_hover_text("De categorieën met hun criteria uit de laatst gebruikte administratie van de vorige versie. Wat ontbreekt komt in de administratie die open is; bestaande categorieën blijven. Neemt u ook Administraties over, dan zitten ze daar al in.");
                    ui.checkbox(&mut self.what.backups, "Backups");
                    ui.checkbox(&mut self.what.imports, "Importmap");
                    ui.checkbox(&mut self.what.profiles, "Importformaten");
                    ui.checkbox(&mut self.what.attachments, "Bijlagen");
                    ui.checkbox(&mut self.what.settings, "Instellingen");
                });
                ui.weak("Bestanden die hier al bestaan blijven staan; alleen importformaten worden vervangen door die van de vorige versie.");
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!self.homes.is_empty(), egui::Button::new(RichText::new("Overnemen").strong())).clicked() {
                    go = true;
                }
                if ui.button(if self.first_run { "Niet nu" } else { "Annuleren" }).clicked() {
                    self.open = false;
                }
            });
            if self.first_run {
                ui.weak("Dit kan later ook via Bestand, Gegevens overnemen.");
            }
        });
        if pick {
            if let Some(d) = rfd::FileDialog::new().pick_folder() {
                let h = Home::at(&d).or_else(|| Home::at(&d.join("data")));
                match h {
                    Some(h) if !same(&h.root, &Home::this().root) => {
                        let c = h.counts();
                        self.homes.insert(0, (h, c));
                        self.sel = 0;
                    }
                    _ => app.info("Gegevens overnemen", format!("In '{}' is geen vorige versie van BankTrans2 gevonden.", d.display())),
                }
            }
        }
        if go {
            if let Some((h, _)) = self.homes.get(self.sel).cloned() {
                let mut r = copy_from(&h, self.what);
                // use what was taken over: settings, import formats, last administration
                app.settings = settings::load();
                let (p, e) = crate::profiles::load_all(&app.profile_dir, true);
                app.profiles = p;
                app.profile_errors = e;
                let last = PathBuf::from(&app.settings.file_name);
                if what_opens(&last) && !app.dirty {
                    app.open_path(&last);
                }
                if self.what.categories && app.password_prompt.is_none() {
                    match take_categories(&h, app) {
                        Ok(line) => r.lines.push(line),
                        Err(e) => r.errors.push(format!("Categorieën: {e}")),
                    }
                }
                let mut text = format!("Overgenomen van {}:\n{}", h.root.display(), r.lines.join("\n"));
                if r.kept > 0 {
                    text.push_str(&format!("\n\n{} bestanden bestonden hier al en zijn niet vervangen.", r.kept));
                }
                if !r.errors.is_empty() {
                    text.push_str(&format!("\n\nNiet gelukt:\n{}", r.errors.join("\n")));
                }
                app.info("Gegevens overnemen", text);
            }
            self.open = false;
        }
        if !open {
            self.open = false;
        }
    }
}

fn what_opens(p: &Path) -> bool {
    !p.as_os_str().is_empty() && p.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(root: &Path) -> Home {
        Home {
            root: root.to_path_buf(),
            settings: Some(root.join("settings.json")),
            admins: root.join("Administraties"),
            backup: root.join("Backup"),
            import: root.join("Import"),
            profiles: root.join("Profiles"),
            attachments: root.join("Bijlagen"),
        }
    }

    /// With an own previous copy: BT2_HOME (its folder). Only reads.
    #[test]
    #[ignore]
    fn categories_of_an_own_copy() {
        let h = Home::at(Path::new(&std::env::var("BT2_HOME").unwrap())).unwrap();
        let (_, old) = categories_source(&h).unwrap();
        let mut empty = Admin::default();
        let (added, _) = empty.merge_categories(&old);
        let rules = |a: &Admin| a.categories.iter().map(|c| c.criteria.len()).sum::<usize>();
        println!("old {} categories {} criteria; taken over {added}, {} criteria; again {:?}", old.categories.len(), rules(&old), rules(&empty), old.clone().merge_categories(&old));
    }

    #[test]
    fn merges_categories() {
        let crit = |t: &str| crate::model::Criterion { term: t.into(), ..Default::default() };
        let mut old = Admin::default();
        let home = old.add_category(None, "Wonen").unwrap();
        let rent = old.add_category(Some(home), "Huur").unwrap();
        old.categories[rent].criteria.push(crit("verhuurder"));
        let gas = old.add_category(Some(home), "Energie").unwrap();
        old.categories[gas].criteria.push(crit("oud"));
        let acc = old.add_category(None, "Rekeningen").unwrap();
        old.add_category(Some(acc), "NL00DEMO0000000001").unwrap();
        // here: Wonen exists, Huur without criteria, Energie with its own and at another place
        let mut new = Admin::default();
        new.add_category(None, "Auto").unwrap();
        let w = new.add_category(None, "wonen").unwrap();
        new.add_category(Some(w), "Huur").unwrap();
        let e = new.add_category(None, "Energie").unwrap();
        new.categories[e].criteria.push(crit("nieuw"));
        let x = old.add_category(Some(gas), "Zonnepanelen").unwrap();
        old.categories[x].criteria.push(crit("zon"));
        assert_eq!(new.merge_categories(&old), (1, 1));
        let get = |n: &str| &new.categories[new.cat_index(n).unwrap()];
        assert_eq!(get("Huur").criteria[0].term, "verhuurder");
        assert_eq!((get("Energie").criteria.len(), get("Energie").criteria[0].term.as_str(), get("Energie").parent), (1, "nieuw", None));
        assert_eq!((get("Zonnepanelen").parent, get("Zonnepanelen").criteria[0].term.as_str()), (new.cat_index("Energie"), "zon"));
        assert!(new.cat_index("Rekeningen").is_none() && new.cat_index("NL00DEMO0000000001").is_none());
        // once more: nothing left to add
        assert_eq!(new.merge_categories(&old), (0, 0));
    }

    #[test]
    fn copies_everything_and_moves_paths() {
        let base = std::env::temp_dir().join(format!("bt2-migrate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (old, new) = (base.join("old"), base.join("new"));
        let o = home(&old);
        let n = home(&new);
        for d in [&o.admins, &o.backup, &o.import, &o.profiles, &o.attachments.join("2025"), &n.admins, &n.profiles] {
            std::fs::create_dir_all(d).unwrap();
        }
        // an administration whose backup folder is the old copy's own Backup folder
        let mut a = Admin::default();
        a.backup_dir = o.backup.to_string_lossy().to_string();
        a.import_dir = "X:\\elders".into();
        std::fs::write(o.admins.join("Mijn.bt2"), serde_json::to_vec(&a).unwrap()).unwrap();
        std::fs::write(o.admins.join("Voorbeeld.bt2"), b"old example").unwrap();
        std::fs::write(n.admins.join("Voorbeeld.bt2"), b"new example").unwrap();
        std::fs::write(o.backup.join("Mijn_1.bac"), b"bac").unwrap();
        std::fs::write(o.import.join("ing.csv"), b"csv").unwrap();
        std::fs::write(o.profiles.join("ING.xml"), b"<changed/>").unwrap();
        std::fs::write(n.profiles.join("ING.xml"), b"<shipped/>").unwrap();
        std::fs::write(o.profiles.join("shipped.txt"), "ING").unwrap();
        std::fs::write(n.profiles.join("shipped.txt"), "ING\nKnab").unwrap();
        std::fs::write(o.attachments.join("2025").join("bon.pdf"), b"pdf").unwrap();
        let mut s = Settings::default();
        s.file_name = o.admins.join("Mijn.bt2").to_string_lossy().to_string();
        s.recent_files = vec![s.file_name.clone(), "E:\\Elders\\Ander.bt2".into()];
        s.dark_mode = true;
        std::fs::write(o.settings.as_ref().unwrap(), serde_json::to_string(&s).unwrap()).unwrap();

        let r = copy_between(&o, &n, What::default());
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert_eq!(r.kept, 1); // Voorbeeld.bt2 already there
        assert_eq!(std::fs::read(n.admins.join("Voorbeeld.bt2")).unwrap(), b"new example");
        let a2: Admin = serde_json::from_slice(&std::fs::read(n.admins.join("Mijn.bt2")).unwrap()).unwrap();
        assert_eq!(a2.backup_dir, "", "own Backup folder of the old copy is cleared");
        assert_eq!(a2.import_dir, "X:\\elders", "a folder elsewhere stays");
        assert!(n.backup.join("Mijn_1.bac").is_file());
        assert!(n.import.join("ing.csv").is_file());
        assert!(n.attachments.join("2025").join("bon.pdf").is_file());
        assert_eq!(std::fs::read(n.profiles.join("ING.xml")).unwrap(), b"<changed/>");
        let shipped = std::fs::read_to_string(n.profiles.join("shipped.txt")).unwrap();
        assert!(shipped.contains("ING") && shipped.contains("Knab"));
        let s2: Settings = serde_json::from_str(&std::fs::read_to_string(n.settings.as_ref().unwrap()).unwrap()).unwrap();
        assert_eq!(PathBuf::from(&s2.file_name), n.admins.join("Mijn.bt2"));
        assert_eq!(s2.recent_files[1], "E:\\Elders\\Ander.bt2");
        assert!(s2.dark_mode);
        // the old copy is unchanged
        assert!(o.admins.join("Mijn.bt2").is_file() && o.backup.join("Mijn_1.bac").is_file());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn recognises_layouts() {
        let base = std::env::temp_dir().join(format!("bt2-layout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        // portable data folder: administrations directly in it
        let data = base.join("data");
        std::fs::create_dir_all(data.join("Backup")).unwrap();
        std::fs::write(data.join("settings.json"), "{}").unwrap();
        std::fs::write(data.join("Mijn.bt2"), "{}").unwrap();
        let h = Home::at(&data).unwrap();
        assert_eq!(h.admins, data);
        assert_eq!(h.counts().admins, 1);
        // an empty folder is no home
        let empty = base.join("leeg");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(Home::at(&empty).is_none());
        let _ = std::fs::remove_dir_all(&base);
    }
}