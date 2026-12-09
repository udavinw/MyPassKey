fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/logo_256.png");

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "RustVault");
        res.set("FileDescription", "RustVault — Portable Encrypted Password Manager");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Could not embed Windows icon resource: {e}");
        }
    }
}
