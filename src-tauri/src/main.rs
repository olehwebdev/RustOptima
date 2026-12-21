// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // The elevated copy that records frames is this same program: it must not
    // open a window or hand over to the copy that started it.
    if let Some(code) = rustoptima_lib::run_recorder() {
        std::process::exit(code);
    }
    rustoptima_lib::run()
}
