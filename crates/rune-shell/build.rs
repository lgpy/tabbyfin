//! Embeds the app icon in Windows builds, as icon resource 1: Explorer shows it for the
//! executable, and the window asks for it by that number (`run` in `src/lib.rs`).

fn main() {
    println!("cargo:rerun-if-changed=../../packaging/tabbyfin.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("../../packaging/tabbyfin.ico");
    if let Err(err) = resource.compile() {
        panic!("couldn't embed the app icon: {err}");
    }
}
