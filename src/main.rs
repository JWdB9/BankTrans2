#![windows_subsystem = "windows"]
#![allow(deprecated, dead_code)]

mod app;
mod autocat;
mod bav;
mod details;
mod dialogs;
mod graph;
mod import;
mod learn;
mod matching;
mod dashboard;
mod io_report;
mod print;
mod migrate;
mod company;
mod shortcut;
mod split_dlg;
mod tx_report;
mod year_end;
mod model;
mod pdf;
mod period_report;
mod period_screen;
mod profiles;
mod profiles_dlg;
mod reports;
mod settings;
mod table;

use eframe::egui;
use std::path::PathBuf;

#[derive(Default)]
pub struct Start {
    pub screenshot: Option<PathBuf>,
    /// `-a "file"` opens this administration (as in the original).
    pub open: Option<PathBuf>,
    /// `--dark` starts in dark mode.
    pub dark: bool,
    /// `--import-formats` opens the Importformaten window at the start.
    pub show_profiles: bool,
    /// `--period-report` opens the print preview of Totalen per periode at the start.
    pub show_period: bool,
    /// `--settings` opens Instellingen at the start.
    pub show_settings: bool,
    /// `--window name` opens a Bewerken window at the start (categoriseren, rekeningen, transactietypes,
    /// leren), mainly for screenshots with `--screenshot`.
    pub windows: Vec<String>,
}

fn main() -> eframe::Result {
    let mut start = Start::default();
    let mut args = std::env::args_os().skip(1);
    while let Some(a) = args.next() {
        match a.to_str() {
            Some("--screenshot") => start.screenshot = args.next().map(PathBuf::from),
            Some("-a") => start.open = args.next().map(PathBuf::from),
            Some("--dark") => start.dark = true,
            Some("--import-formats") => start.show_profiles = true,
            Some("--period-report") => start.show_period = true,
            Some("--settings") => start.show_settings = true,
            Some("--window") => start.windows.extend(args.next().and_then(|s| s.into_string().ok())),
            Some("--write-examples") => {
                let dir = args.next().map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
                std::process::exit(match write_examples(&dir) {
                    Ok(()) => 0,
                    Err(e) => {
                        eprintln!("{e}");
                        1
                    }
                });
            }
            _ => start.open = Some(PathBuf::from(a)),
        }
    }
    let shot = start.screenshot.is_some();
    let mut vp = egui::ViewportBuilder::default().with_title("BankTrans2").with_icon(window_icon()).with_inner_size([1240.0, 680.0]).with_min_inner_size([800.0, 500.0]);
    if shot {
        vp = vp.with_active(false);
        #[cfg(target_os = "windows")]
        {
            vp = vp.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions { viewport: vp, centered: true, ..Default::default() };
    #[cfg(target_os = "macos")]
    if shot {
        options.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            b.with_activate_ignoring_other_apps(false);
        }));
    }
    eframe::run_native("BankTrans2", options, Box::new(move |cc| Ok(Box::new(app::App::new(&cc.egui_ctx, start)))))
}

/// The window and taskbar icon: "BT2" in red (assets/icon.png; the same picture is the exe's icon via build.rs).
fn window_icon() -> egui::IconData {
    match image::load_from_memory(include_bytes!("../assets/icon.png")) {
        Ok(i) => {
            let i = i.to_rgba8();
            egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }
        }
        Err(_) => egui::IconData::default(),
    }
}

/// `--write-examples dir`: writes the example administration Administraties/Voorbeeld.bt2 and an example backup
/// Backup/Voorbeeld_20251231_120000.bac (read-only, like every backup) for the release ZIP.
fn write_examples(dir: &std::path::Path) -> Result<(), String> {
    let admin = app::demo_admin();
    let data = serde_json::to_vec(&admin).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir.join("Backup")).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir.join("Administraties")).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("Administraties").join("Voorbeeld.bt2"), &data).map_err(|e| e.to_string())?;
    let bac = dir.join("Backup").join("Voorbeeld_20251231_120000.bac");
    std::fs::write(&bac, &data).map_err(|e| e.to_string())?;
    let mut perm = std::fs::metadata(&bac).map_err(|e| e.to_string())?.permissions();
    perm.set_readonly(true);
    std::fs::set_permissions(&bac, perm).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn examples_open_again() {
        let dir = std::env::temp_dir().join(format!("bt2-examples-{}", std::process::id()));
        super::write_examples(&dir).unwrap();
        for f in [dir.join("Administraties").join("Voorbeeld.bt2"), dir.join("Backup").join("Voorbeeld_20251231_120000.bac")] {
            let a: crate::model::Admin = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
            assert_eq!(a.transactions.len(), 541);
            assert!(a.transactions.iter().filter(|t| t.single_category().is_some()).count() > 500);
        }
        let bac = dir.join("Backup").join("Voorbeeld_20251231_120000.bac");
        let mut perm = std::fs::metadata(&bac).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(false);
        let _ = std::fs::set_permissions(&bac, perm);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
