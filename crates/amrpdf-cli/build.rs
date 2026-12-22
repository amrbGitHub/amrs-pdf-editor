// Embed the app icon (shown in Explorer, the taskbar and Start) and version
// details into the Windows executable.
fn main() {
    println!("cargo:rerun-if-changed=../amrpdf-gui/assets/logo.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../amrpdf-gui/assets/logo.ico")
            .set("ProductName", "Amr's PDF Editor")
            .set("FileDescription", "Amr's PDF Editor command line")
            .set("LegalCopyright", "Copyright (c) 2026 Amr Belbeisi and contributors. MIT License.");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed the app icon: {e}");
        }
    }
}
