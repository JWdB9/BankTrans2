#![windows_subsystem = "windows"]
#![allow(deprecated, dead_code)]

mod app;
mod autocat;
mod bav;
mod details;
mod dialogs;
mod graph;
mod import;
mod matching;
mod model;
mod pdf;
mod period_report;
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
            _ => start.open = Some(PathBuf::from(a)),
        }
    }
    let shot = start.screenshot.is_some();
    let mut vp = egui::ViewportBuilder::default().with_title("BankTrans2").with_inner_size([1240.0, 680.0]).with_min_inner_size([800.0, 500.0]);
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
