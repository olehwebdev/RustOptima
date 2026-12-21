//! Commands the UI calls through `invoke`. Each returns plain JSON.

use optima_core::history::Change;
use optima_core::settings::Settings;
use optima_core::system::SystemInfo;
use optima_core::tweaks::Tweak;
use optima_core::{game, system, tweaks, Error, Result};
use serde::Serialize;
use tauri::State;

use crate::state::AppState;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameStatus {
    running: bool,
    install_dir: Option<String>,
}

#[tauri::command]
pub async fn system_info() -> SystemInfo {
    system::scan()
}

#[tauri::command]
pub fn game_status(state: State<'_, AppState>) -> GameStatus {
    GameStatus {
        running: game::is_game_running(),
        install_dir: state.install_dir().map(|p| p.display().to_string()),
    }
}

#[tauri::command]
pub fn list_tweaks() -> Vec<Tweak> {
    tweaks::catalog()
}

#[tauri::command]
pub fn apply_tweak(state: State<'_, AppState>, id: String) -> Result<Change> {
    let tweak = tweaks::find(&id).ok_or(Error::UnknownTweak(id))?;
    let target = state.game_config()?;
    let running = game::is_game_running();
    state
        .history
        .lock()
        .unwrap()
        .apply(&tweak, &target, running)
}

#[tauri::command]
pub fn undo_change(state: State<'_, AppState>, id: u64) -> Result<Change> {
    let target = state.game_config()?;
    let running = game::is_game_running();
    state.history.lock().unwrap().undo(id, &target, running)
}

#[tauri::command]
pub fn undo_all(state: State<'_, AppState>) -> Result<Vec<Change>> {
    let target = state.game_config()?;
    let running = game::is_game_running();
    state.history.lock().unwrap().undo_all(&target, running)
}

#[tauri::command]
pub fn list_history(state: State<'_, AppState>) -> Vec<Change> {
    state.history.lock().unwrap().changes().cloned().collect()
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Settings {
    state.settings.lock().unwrap().clone()
}

#[tauri::command]
pub fn save_settings(state: State<'_, AppState>, settings: Settings) -> Result<Settings> {
    settings.save(&state.settings_path())?;
    *state.settings.lock().unwrap() = settings.clone();
    Ok(settings)
}
