fn main() {
    println!("cargo:rerun-if-changed=assets/needle.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    winresource::WindowsResource::new()
        .set_icon("assets/needle.ico")
        .set("FileDescription", "Needle — Portable File Search")
        .set("ProductName", "Needle")
        .set("OriginalFilename", "needle.exe")
        .compile_for("needle")
        .expect("Unable to embed application icon and version information");
}
