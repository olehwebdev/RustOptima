mod commands;
mod state;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            app.manage(state::AppState::load(data_dir)?);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::system_info,
            commands::game_status,
            commands::scan_pc,
            commands::run_benchmark,
            commands::list_benchmarks,
            commands::list_tweaks,
            commands::tweak_current_value,
            commands::apply_tweak,
            commands::undo_change,
            commands::undo_all,
            commands::list_history,
            commands::graphics_catalog,
            commands::graphics_values,
            commands::apply_graphics,
            commands::get_settings,
            commands::save_settings,
        ])
        .run(tauri::generate_context!())
        .expect("error while running RustOptima");
}
