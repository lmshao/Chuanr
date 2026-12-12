//! Embed the Windows application / window / taskbar icon.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/logo.png");

    if std::env::var("CARGO_CFG_TARGET_OS").expect("CARGO_CFG_TARGET_OS") != "windows" {
        return;
    }

    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icon.ico");
    res.set("ProductName", "Chuanr");
    res.set("FileDescription", "Chuanr — Serial Port Tool");
    res.compile().expect("failed to embed Windows icon resource");
}
