mod commands;
mod optimizer;
mod state;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    // Must be the first plugin. Two copies of the app would overwrite each
    // other's history, so a second start brings the first window forward.
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
    }));
    builder
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            app.manage(state::AppState::load(data_dir)?);
            #[cfg(desktop)]
            {
                use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
                app.handle().plugin(
                    tauri_plugin_global_shortcut::Builder::new()
                        .with_handler(|app, _shortcut, event| {
                            if event.state() == ShortcutState::Pressed {
                                app.state::<state::AppState>().optimizer.ready();
                            }
                        })
                        .build(),
                )?;
                // Another app may own the keys; the screen's button still works.
                if let Err(e) = app.global_shortcut().register(optimizer::READY_HOTKEY) {
                    eprintln!("could not register {}: {e}", optimizer::READY_HOTKEY);
                }
            }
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
            commands::startup_notice,
            commands::list_history,
            commands::graphics_catalog,
            commands::graphics_values,
            commands::apply_graphics,
            commands::get_settings,
            commands::save_settings,
            commands::optimize_start,
            commands::optimize_status,
            commands::optimize_stop,
            commands::optimize_ready,
            commands::list_optimize_reports,
        ])
        .run(tauri::generate_context!())
        .expect("error while running RustOptima");
}
