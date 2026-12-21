// SPDX-License-Identifier: GPL-3.0-or-later
//! Embeds the Ferrix icon and version information into the Windows executable.

fn main() {
    println!("cargo:rerun-if-changed=assets/logo/ferrix.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        // Resource id 1: the app icon (also loaded at runtime for the window icon).
        res.set_icon_with_id("assets/logo/ferrix.ico", "1")
            .set("ProductName", "Ferrix")
            .set("FileDescription", "Ferrix web browser")
            .set("CompanyName", "Ferrix")
            .set("LegalCopyright", "Ferrix contributors");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed Windows resources: {e}");
        }
    }
}
