//! Commands the UI calls through `invoke`. Each returns plain JSON.

use std::collections::HashMap;

use optima_core::capture::{self, Report, ReportStore};
use optima_core::config_file::ConfigFile;
use optima_core::graphics::{self, GraphicsSetting};
use optima_core::health::{self, Check};
use optima_core::history::{Change, History, TargetKind, UndoReport};
use optima_core::scan::{self, PcScan};
use optima_core::settings::Settings;
use optima_core::system::SystemInfo;
use optima_core::tweaks::Tweak;
use optima_core::{game, system, tweaks, Error, Result};
use serde::Serialize;
use tauri::State;

use crate::state::{AppState, StartupNotice};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameStatus {
    running: bool,
    steam_running: bool,
    install_dir: Option<String>,
}

#[tauri::command]
pub async fn system_info() -> SystemInfo {
    system::scan()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanReport {
    scan: PcScan,
    checks: Vec<Check>,
    score: u8,
}

/// Full PC scan plus health checks. WMI and process listing can take a
/// second, so it runs off the main thread.
#[tauri::command]
pub async fn scan_pc(state: State<'_, AppState>) -> Result<ScanReport> {
    let install = state.install_dir();
    tauri::async_runtime::spawn_blocking(move || {
        let scan = scan::scan(install.as_deref());
        let today = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64 / 86_400)
            .unwrap_or(0);
        let checks = health::run(&scan, today);
        let score = health::score(&checks);
        ScanReport {
            scan,
            checks,
            score,
        }
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))
}

/// Seconds a capture may last, so a typo can't start an hour-long run.
const MAX_CAPTURE_S: u32 = 300;

/// PresentMon ships next to the app's own executable as a Tauri sidecar.
pub fn presentmon_path() -> Result<std::path::PathBuf> {
    let exe = std::env::current_exe()?;
    let dir = exe.parent().ok_or(Error::Invalid("no app folder".into()))?;
    Ok(dir.join(if cfg!(windows) {
        "presentmon.exe"
    } else {
        "presentmon"
    }))
}

/// Records `seconds` of frame times from the running game and saves a report.
/// `display_hz` is the refresh rate the UI already knows from the PC scan;
/// it helps tell a V-Sync cap from a CPU limit.
#[tauri::command]
pub async fn run_benchmark(
    state: State<'_, AppState>,
    seconds: u32,
    display_hz: Option<u32>,
) -> Result<Report> {
    if !game::is_game_running() {
        return Err(Error::Invalid(
            "start Rust and join a server first; the benchmark measures the running game".into(),
        ));
    }
    let guard = state.activity.begin()?;
    let seconds = seconds.clamp(10, MAX_CAPTURE_S);
    let presentmon = presentmon_path()?;
    let data_dir = state.data_dir.clone();
    let cfg = state
        .install_dir()
        .and_then(|i| ConfigFile::load(&game::client_cfg(&i)).ok());
    let caps = capture::known_caps(cfg.as_ref(), display_hz);
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        let report = capture::run(&presentmon, seconds, &data_dir.join("captures"), &caps)?;
        ReportStore {
            dir: data_dir.join("benchmarks"),
        }
        .save(&report)?;
        Ok(report)
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))?
}

#[tauri::command]
pub fn list_benchmarks(state: State<'_, AppState>) -> Result<Vec<Report>> {
    ReportStore {
        dir: state.data_dir.join("benchmarks"),
    }
    .list()
}

#[tauri::command]
pub fn game_status(state: State<'_, AppState>) -> GameStatus {
    GameStatus {
        running: game::is_game_running(),
        steam_running: game::is_steam_running(),
        install_dir: state.install_dir().map(|p| p.display().to_string()),
    }
}

#[tauri::command]
pub fn list_tweaks() -> Vec<Tweak> {
    tweaks::catalog()
}

/// The current value of a tweak's setting, for the before/after preview.
#[tauri::command]
pub fn tweak_current_value(state: State<'_, AppState>, id: String) -> Result<Option<String>> {
    let tweak = tweaks::find(&id).ok_or(Error::UnknownTweak(id))?;
    History::current(&tweak, &state.targets())
}

#[tauri::command]
pub fn apply_tweak(state: State<'_, AppState>, id: String) -> Result<Option<Change>> {
    let tweak = tweaks::find(&id).ok_or(Error::UnknownTweak(id))?;
    let _guard = state.activity.begin()?;
    let targets = state.targets();
    let running = game::is_game_running();
    state
        .history
        .lock()
        .unwrap()
        .apply(&tweak, &targets, running)
}

#[tauri::command]
pub fn undo_change(state: State<'_, AppState>, id: u64) -> Result<Change> {
    let _guard = state.activity.begin()?;
    let targets = state.targets();
    let running = game::is_game_running();
    state.history.lock().unwrap().undo(id, &targets, running)
}

#[tauri::command]
pub fn undo_all(state: State<'_, AppState>) -> Result<UndoReport> {
    let _guard = state.activity.begin()?;
    let targets = state.targets();
    let running = game::is_game_running();
    Ok(state.history.lock().unwrap().undo_all(&targets, running))
}

/// Anything the player should know about how the app started.
#[tauri::command]
pub fn startup_notice(state: State<'_, AppState>) -> StartupNotice {
    state.notice.lock().unwrap().clone()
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

#[tauri::command]
pub fn graphics_catalog() -> Vec<GraphicsSetting> {
    graphics::catalog()
}

/// Current value of every graphics setting in the game's client.cfg, by
/// setting id. A setting whose key is not in the file is left out, and the
/// screen does not offer it.
#[tauri::command]
pub fn graphics_values(state: State<'_, AppState>) -> Result<HashMap<String, String>> {
    let install = state.install_dir().ok_or(Error::GameNotFound)?;
    let cfg = ConfigFile::load(&game::client_cfg(&install))?;
    Ok(graphics::catalog()
        .into_iter()
        .filter_map(|s| cfg.get(s.key).map(|v| (s.id.to_string(), v.to_string())))
        .collect())
}

/// Writes graphics settings to client.cfg as one step, each with a
/// snapshot for undo. Refused while the game runs, because Rust rewrites
/// client.cfg when it closes.
#[tauri::command]
pub fn apply_graphics(
    state: State<'_, AppState>,
    values: HashMap<String, String>,
) -> Result<Vec<Change>> {
    let mut batch = Vec::new();
    for (id, value) in &values {
        let setting = graphics::find(id)
            .ok_or_else(|| Error::Invalid(format!("unknown graphics setting: {id}")))?;
        batch.push((
            format!("{}{}", graphics::HISTORY_PREFIX, setting.id),
            TargetKind::GameConfig,
            setting.key.to_string(),
            setting.normalize(value)?,
        ));
    }
    // Same order every time, so the history reads in catalog order.
    let order: Vec<&str> = graphics::catalog().iter().map(|s| s.key).collect();
    batch.sort_by_key(|(_, _, key, _)| order.iter().position(|k| k == key));
    let _guard = state.activity.begin()?;
    let targets = state.targets();
    let running = game::is_game_running();
    state
        .history
        .lock()
        .unwrap()
        .apply_values(&batch, &targets, running)
}

/// Starts an auto-optimize run; the screen polls `optimize_status`.
#[tauri::command]
pub fn optimize_start(
    app: tauri::AppHandle,
    mode: optima_core::optimize::Mode,
    display_hz: Option<u32>,
) -> Result<()> {
    crate::optimizer::start(app, mode, display_hz)
}

#[tauri::command]
pub fn optimize_status(state: State<'_, AppState>) -> optima_core::session::Status {
    state.optimizer.status()
}

/// Asks the run to stop; it rolls back what it has not kept.
#[tauri::command]
pub fn optimize_stop(state: State<'_, AppState>) {
    state.optimizer.stop();
}

/// Same as the hotkey: the player is in position.
#[tauri::command]
pub fn optimize_ready(state: State<'_, AppState>) {
    state.optimizer.ready();
}

#[tauri::command]
pub fn list_optimize_reports(
    state: State<'_, AppState>,
) -> Result<Vec<optima_core::optimize::Summary>> {
    crate::optimizer::list_reports(&state.data_dir)
}
