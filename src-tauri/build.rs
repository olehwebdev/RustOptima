fn main() {
    // tauri-build copies the PresentMon sidecar next to the app, but only when
    // this script runs; rerun it when the fetched binary appears or changes.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=binaries");
    }
    tauri_build::build()
}
