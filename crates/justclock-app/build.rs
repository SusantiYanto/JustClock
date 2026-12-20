fn main() {
    println!("cargo:rerun-if-changed=../../assets/justclock.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winres::WindowsResource::new();
        res.set_icon("../../assets/justclock.ico");
        res.set("ProductName", "JustClock");
        res.set("FileDescription", "JustClock — Minimalist Native Desktop Clock");
        res.set("LegalCopyright", "JustClock Contributors");
        if let Err(err) = res.compile() {
            println!("cargo:warning=failed to embed Windows icon resource: {err}");
        }
    }
}
