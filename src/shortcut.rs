//! A shortcut to this copy of BankTrans2 on the desktop: asked at the first start, later via
//! Extra, Snelkoppeling op bureaublad.

use crate::app::App;
use eframe::egui::{self, Context, RichText};
use std::path::{Path, PathBuf};

const FILE: &str = "BankTrans2.lnk";

/// Writes (or replaces) the shortcut in `dir` through Windows' own script object. The paths go by
/// environment variables, so no character in them can be taken for a command.
#[cfg(windows)]
pub fn create(dir: &Path, exe: &Path) -> Result<PathBuf, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const SCRIPT: &str = "$ErrorActionPreference='Stop'; $s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:BT2_LINK); $s.TargetPath=$env:BT2_EXE; $s.WorkingDirectory=$env:BT2_DIR; $s.IconLocation=$env:BT2_EXE+',0'; $s.Description='BankTrans2'; $s.Save()";
    let link = dir.join(FILE);
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    let out = std::process::Command::new(root.join("System32\\WindowsPowerShell\\v1.0\\powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("BT2_LINK", &link)
        .env("BT2_EXE", exe)
        .env("BT2_DIR", exe.parent().unwrap_or(Path::new("")))
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() && link.is_file() {
        Ok(link)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("onbekende fout").to_string())
    }
}

#[cfg(not(windows))]
pub fn create(_dir: &Path, _exe: &Path) -> Result<PathBuf, String> {
    Err("Dit kan alleen in Windows.".into())
}

/// Makes the shortcut on the desktop and tells the result.
pub fn on_desktop(app: &mut App) {
    const TITLE: &str = "Snelkoppeling";
    let (Some(dir), Ok(exe)) = (dirs::desktop_dir(), std::env::current_exe()) else {
        app.info(TITLE, "Het bureaublad is niet gevonden.");
        return;
    };
    // started from inside the zip: Windows runs a temporary copy that disappears
    if exe.starts_with(std::env::temp_dir()) {
        app.info(TITLE, "BankTrans2 is gestart vanuit een tijdelijke map. Pak het zipbestand eerst uit in een eigen map en start het programma daar.");
        return;
    }
    match create(&dir, &exe) {
        Ok(_) => app.info(TITLE, format!("De snelkoppeling BankTrans2 staat op het bureaublad en start:\n{}", exe.display())),
        Err(e) => app.info(TITLE, format!("De snelkoppeling is niet gemaakt: {e}")),
    }
}

/// The question at the first start.
#[derive(Default)]
pub struct ShortcutDlg {
    pub open: bool,
}

impl ShortcutDlg {
    pub fn show(&mut self, app: &mut App, ctx: &Context) {
        // one thing at a time: first the take-over window and its result
        if !self.open || app.message.is_some() {
            return;
        }
        let mut answer = None;
        egui::Window::new("Snelkoppeling").id(egui::Id::new("shortcut_dlg")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(RichText::new("Wilt u een snelkoppeling naar BankTrans2 op het bureaublad?").strong());
            if dirs::desktop_dir().is_some_and(|d| d.join(FILE).is_file()) {
                ui.label("Er staat al een snelkoppeling BankTrans2. Die start daarna deze versie.");
            }
            ui.weak("Dit kan later ook via Extra, Snelkoppeling op bureaublad.");
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Ja").clicked() {
                    answer = Some(true);
                }
                if ui.button("Nee").clicked() {
                    answer = Some(false);
                }
            });
        });
        if let Some(yes) = answer {
            self.open = false;
            if yes {
                on_desktop(app);
            }
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn makes_and_replaces_a_shortcut() {
        // a folder with characters that would break a command line
        let dir = std::env::temp_dir().join(format!("bt2 link & 'test' {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = std::env::current_exe().unwrap();
        for _ in 0..2 {
            let link = create(&dir, &exe).unwrap();
            let bytes = std::fs::read(&link).unwrap();
            let name = exe.file_name().unwrap().to_string_lossy().to_string();
            let wide: Vec<u8> = name.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
            assert!(bytes.windows(wide.len()).any(|w| w == wide) || bytes.windows(name.len()).any(|w| w == name.as_bytes()));
        }
        assert!(create(&dir.join("bestaat niet"), &exe).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
