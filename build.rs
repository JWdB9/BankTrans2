//! Puts assets/icon.ico ("BT2" in red) into BankTrans2.exe, so Explorer and shortcuts show it.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        if let Err(e) = res.compile() {
            // a build without the Windows resource compiler still works, only without the exe icon
            println!("cargo:warning=exe icon not added: {e}");
        }
    }
}
