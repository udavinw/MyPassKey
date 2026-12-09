fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/logo_256.png");

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "RustVault");
        res.set("FileDescription", "RustVault — Encrypted Password Manager");
        res.set("CompanyName", "Udavin Wijesundara");
        res.set(
            "LegalCopyright",
            "Copyright © 2026 Developed by Udavin Wijesundara (udavinwijesundara.com)",
        );
        res.set(
            "Comments",
            "Developed by Udavin Wijesundara — https://udavinwijesundara.com",
        );
        res.set("ProductVersion", env!("CARGO_PKG_VERSION"));
        res.set("FileVersion", env!("CARGO_PKG_VERSION"));
        res.set("OriginalFilename", "rust-vault.exe");
        res.set("InternalName", "RustVault");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Could not embed Windows icon resource: {e}");
        }
    }
}
