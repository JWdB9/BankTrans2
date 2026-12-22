# BankTrans2

Read bank statements, categorise them, filter them and make reports. BankTrans2 is a standalone Windows program written in Rust (egui), rebuilt from scratch because the program BankTrans is no longer maintained. It is an independent project, not made by or connected to the makers of BankTrans.

**Download:** the latest ZIP is under [Releases](https://github.com/JWdB9/BankTrans2/releases/latest). Unzip it and run `BankTrans2.exe`. No installation needed.

![BankTrans2 with two years of made-up demo data](docs/screenshot.png)

## What it does
- Imports bank export files (CSV, TXT and XLSX) with import formats ("profiles") for many Dutch and Belgian banks.
- Opens old BankTrans `.bav` administrations (format 12) and saves them as `.bt2`. The old file stays unchanged.
- Categorises automatically with criteria, with split and extra categories and transfers between your own accounts.
- Select transactions with Ctrl+click, Shift+click or Ctrl+A, and drag them onto a category in Elementenbeheer to give them that category.
- Saved filters, reports with CSV export, budget, graphs, and a print preview of totals per period (PDF).

## Where your data goes
Everything stays on your PC. By default `settings.json` and the **Administraties**, **Profiles**, **Backup** and **Import** folders are kept next to `BankTrans2.exe`. Opening and saving an administration starts in the Administraties folder. Save the bank files you want to import in the Import folder (Bestand → Importmap openen); Importeren opens there. Another folder can be set under Instellingen → Import, where you can also have files chosen elsewhere (such as Downloads) copied to it. If the program folder is read-only (for example under Program Files), `settings.json` goes to `%APPDATA%\BankTrans2`, and the folders go to `Documents\BankTrans2`. For a fully portable copy, put a folder named `data` next to the program with a `settings.json` or a `Profiles` folder in it; the program then keeps everything there.

## Updating to a new version
Unzip the new version in its own folder and start it. The first time, it offers to take over everything from a previous version: administrations, categories, backups, the Import folder, import formats, attachments (Bijlagen) and settings. The previous version stays unchanged. This can also be done later with Bestand → Gegevens overnemen.

## Examples
The ZIP contains an example administration, `Administraties\Voorbeeld.bt2`, with two years (2024–2025) of made-up transactions sorted into categories, and an example backup of it in `Backup\Voorbeeld_20251231_120000.bac`. Open the administration with Bestand → Open administratie, or the backup with Backup → Backup importeren. All names and account numbers in them are invented.

## Import profiles
Import formats are plain XML files in the **Profiles** folder. Add or share a profile by dropping its XML file in that folder, and edit them in Bewerken → Importformaten. The formats that come with the program follow the banks' published export layouts; check a profile against a real file from your bank.

## Build

    cargo build --release

The program is `build/release/BankTrans2.exe`. The demo data in `assets/demo.csv` is made by `tools/make_demo.py`; `BankTrans2 --write-examples <folder>` writes the example administration and backup. `BankTrans2 file.bt2` (or `-a file`) opens a file.

## Credits
All credit goes to the original maker of BankTrans and all the work he has done. I used the program for many years. I used the AI Claude to keep the program alive for myself; I'm not a programmer myself.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
