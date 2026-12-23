//! What `pravel add app` writes: the build step of Tauri, only for the window.

/// Watches the page, and prepares what `#[pravel_app::main]` embeds.
fn main() {
    println!("cargo:rerun-if-changed=ui");
    if std::env::var_os("CARGO_FEATURE_DESKTOP").is_some() {
        tauri_build::build();
    }
}
