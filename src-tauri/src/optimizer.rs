//! Starts auto-optimize sessions on a background thread and connects them to
//! the real game. The session itself lives in `optima_core::session`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use optima_core::capture::{self, LiveSession, Report};
use optima_core::config_file::ConfigFile;
use optima_core::history::{History, Targets};
use optima_core::optimize::{self, Mode, Summary};
use optima_core::session::{self, Control, Machine};
use optima_core::{game, graphics, store, Error, Result};
use tauri::{AppHandle, Manager};

use crate::state::AppState;

/// The hotkey that tells the app the player is in position.
pub const READY_HOTKEY: &str = "ctrl+shift+KeyB";
/// How long PresentMon outlives the time box: joining a server before it
/// starts, and undoing after it ends.
const EXTRA_S: u64 = 30 * 60;

pub fn start(app: AppHandle, mode: Mode, display_hz: Option<u32>) -> Result<()> {
    let state = app.state::<AppState>();
    // Held until the run has ended and saved its report.
    let guard = state.activity.begin()?;
    let control: Arc<Control> = state.optimizer.clone();
    let install = state.install_dir().ok_or(Error::GameNotFound)?;
    let cfg = ConfigFile::load(&game::client_cfg(&install)).ok();
    let graphics_now: HashMap<String, String> = cfg
        .as_ref()
        .map(|cfg| {
            graphics::catalog()
                .into_iter()
                .filter_map(|s| cfg.get(s.key).map(|v| (s.id.to_string(), v.to_string())))
                .collect()
        })
        .unwrap_or_default();
    let candidates = optimize::candidates(&graphics_now, mode);
    let caps = capture::known_caps(cfg.as_ref(), display_hz);
    let presentmon = crate::commands::presentmon_path()?;
    let data_dir = state.data_dir.clone();
    control.begin(mode, candidates.len());

    std::thread::spawn(move || {
        let _guard = guard;
        // One PresentMon for the whole run: one admin prompt, now, while
        // the player is looking at the app.
        let total = u32::try_from(mode.budget_s() + EXTRA_S).unwrap_or(u32::MAX);
        let result =
            LiveSession::start(&presentmon, total, &data_dir.join("captures")).map(|session| {
                let machine = GamePc {
                    app,
                    session: Mutex::new(session),
                    caps,
                    started: Instant::now(),
                };
                session::run(&machine, &control, mode, &candidates)
            });
        if let Ok(summary) = &result {
            let file = reports_dir(&data_dir).join(format!("{}.json", summary.id));
            if let Err(e) = store::save(&file, summary) {
                eprintln!("could not save the auto-optimize report: {e}");
            }
        }
        control.end(result);
    });
    Ok(())
}

/// The real PC: the game through Windows and Steam, frames from PresentMon,
/// changes through the app's history.
struct GamePc {
    app: AppHandle,
    session: Mutex<LiveSession>,
    caps: Vec<f64>,
    started: Instant,
}

impl Machine for GamePc {
    fn now_s(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    fn sleep(&self, d: Duration) {
        std::thread::sleep(d);
    }

    fn game_running(&self) -> bool {
        game::is_game_running()
    }

    fn request_close(&self) -> Result<()> {
        game::request_close().map(|_| ())
    }

    fn launch(&self) -> Result<()> {
        game::launch()
    }

    fn record(&self, seconds: u32, stop: &dyn Fn() -> bool) -> Result<Report> {
        self.session
            .lock()
            .unwrap()
            .record(seconds, &self.caps, stop)
    }

    fn with_history(&self, f: &mut dyn FnMut(&mut History, &dyn Targets)) {
        let state = self.app.state::<AppState>();
        let targets = state.targets();
        let mut history = state.history.lock().unwrap();
        f(&mut history, &targets);
    }
}

fn reports_dir(data_dir: &std::path::Path) -> PathBuf {
    data_dir.join("optimize")
}

/// Saved runs, newest first.
pub fn list_reports(data_dir: &std::path::Path) -> Result<Vec<Summary>> {
    let mut out: Vec<Summary> = match std::fs::read_dir(reports_dir(data_dir)) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| std::fs::read_to_string(e.path()).ok())
            .filter_map(|t| serde_json::from_str(&t).ok())
            .collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e.into()),
    };
    out.sort_by_key(|s| std::cmp::Reverse(s.started_at));
    Ok(out)
}
