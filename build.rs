// Embeds the app icon and version details in Convertusawa.exe, so Explorer
// and the taskbar show the same blossom as the window.
fn main() {
    println!("cargo:rerun-if-changed=assets/app_icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        if std::path::Path::new("assets/app_icon.ico").exists() {
            res.set_icon("assets/app_icon.ico");
        }
        res.set("ProductName", "Convertusawa");
        res.set("FileDescription", "Convertusawa");
        res.compile().expect("embedding the app icon");
    }
}
