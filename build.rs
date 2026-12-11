//! Nhúng icon + thông tin phiên bản vào exe (Explorer, shortcut, Start Menu, taskbar).

fn main() {
    println!("cargo:rerun-if-changed=assets/jayfin.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/jayfin.ico")
            .set("ProductName", "Jayfin")
            .set("FileDescription", "Jayfin")
            .set("LegalCopyright", "bar9ain");
        if let Err(e) = res.compile() {
            panic!("không nhúng được icon: {e}");
        }
    }
}
