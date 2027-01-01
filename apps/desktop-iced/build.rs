//! Embeds the owl icon and file details in the Windows exe. The installer's shortcuts, the uninstall entry and the
//! `dissent://` handler all point at icon 0 of `dissent-desktop.exe`, and Windows shows a blank icon without it.

fn main() {
    println!("cargo:rerun-if-changed=packaging/icons/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("packaging/icons/icon.ico").set("ProductName", "Dissent").set("FileDescription", "Dissent");
    if let Err(e) = res.compile() {
        panic!("could not embed the Windows icon: {e}");
    }
}
