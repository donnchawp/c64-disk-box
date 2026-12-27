fn main() {
    slint_build::compile("ui/app.slint").unwrap();
    // The icon that Explorer shows for the program.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=windows/icon.ico");
        winresource::WindowsResource::new().set_icon("windows/icon.ico").set("ProductName", "C64 Disk Box").set("FileDescription", "C64 Disk Box").compile().unwrap();
    }
}
