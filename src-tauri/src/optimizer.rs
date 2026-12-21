//! Runs an auto-optimize session on a background thread and keeps its live
//! status for the screen to poll.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use optima_core::capture::{self, LiveSession};
use optima_core::config_file::ConfigFile;
use optima_core::history::TargetKind;
use optima_core::optimize::{self, Candidate, CandidateKind, Env, Mode, Prompt, Sample, Summary};
use optima_core::{game, graphics, tweaks, Error, Result};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::state::AppState;

/// The hotkey that tells the app the player is in position.
pub const READY_HOTKEY: &str = "ctrl+shift+KeyB";
/// How long Rust gets to close on its own before the player is asked.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(90);
/// How long Steam gets to start the game.
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(300);
/// A moment to let the camera settle after the hotkey.
const SETTLE: Duration = Duration::from_secs(3);
const POLL: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub running: bool,
    pub mode: Option<Mode>,
    pub prompt: Option<Prompt>,
    /// The change being tested, if any.
    pub candidate: Option<Candidate>,
    /// How many changes this run may try.
    pub candidates: usize,
    pub started_at: u64,
    pub deadline: u64,
    /// Everything measured and decided so far; the final report once done.
    pub summary: Option<Summary>,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct Optimizer {
    pub status: Mutex<Status>,
    pub stop: AtomicBool,
    /// Set by the hotkey or the screen's button.
    pub ready: AtomicBool,
}

impl Optimizer {
    pub fn start(app: AppHandle, mode: Mode, display_hz: Option<u32>) -> Result<()> {
        let state = app.state::<AppState>();
        let opt = state.optimizer.clone();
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
        let candidates = optimize::candidates(&graphics_now);
        let caps = capture::known_caps(cfg.as_ref(), display_hz);
        let presentmon = crate::commands::presentmon_path()?;
        let data_dir = state.data_dir.clone();
        {
            let mut st = opt.status.lock().unwrap();
            if st.running {
                return Err(Error::Invalid(
                    "an auto-optimize run is already going".into(),
                ));
            }
            let now = now_s();
            *st = Status {
                running: true,
                mode: Some(mode),
                prompt: Some(Prompt::Working),
                candidates: candidates.len(),
                started_at: now,
                deadline: now + mode.budget_s(),
                ..Default::default()
            };
        }
        opt.stop.store(false, Ordering::SeqCst);
        opt.ready.store(false, Ordering::SeqCst);

        std::thread::spawn(move || {
            let state = app.state::<AppState>();
            // One PresentMon for the whole run: one admin prompt, now, while
            // the player is looking at the app. It outlives the time box a
            // little so the final check fits.
            let total = u32::try_from(mode.budget_s() + 600).unwrap_or(u32::MAX);
            let summary = match LiveSession::start(&presentmon, total, &data_dir.join("captures")) {
                Ok(session) => {
                    let env = AppEnv {
                        app: app.clone(),
                        opt: opt.clone(),
                        session: Mutex::new(session),
                        caps,
                    };
                    optimize::run(&env, mode, &candidates)
                }
                Err(e) => {
                    let mut st = opt.status.lock().unwrap();
                    st.running = false;
                    st.prompt = None;
                    st.error = Some(e.to_string());
                    return;
                }
            };
            let _ = save_report(&state.data_dir, &summary);
            let mut st = opt.status.lock().unwrap();
            st.running = false;
            st.prompt = None;
            st.candidate = None;
            st.error = summary.error.clone();
            st.summary = Some(summary);
        });
        Ok(())
    }
}

struct AppEnv {
    app: AppHandle,
    opt: Arc<Optimizer>,
    session: Mutex<LiveSession>,
    caps: Vec<f64>,
}

impl AppEnv {
    fn stopped(&self) -> bool {
        self.opt.stop.load(Ordering::SeqCst)
    }

    /// Waits until `done` holds, checking for a stop; `Ok(false)` on timeout.
    fn wait_until(&self, timeout: Option<Duration>, done: impl Fn() -> bool) -> Result<bool> {
        let begun = Instant::now();
        loop {
            if self.stopped() {
                return Err(Error::Cancelled);
            }
            if done() {
                return Ok(true);
            }
            if timeout.is_some_and(|t| begun.elapsed() > t) {
                return Ok(false);
            }
            std::thread::sleep(POLL);
        }
    }

    fn with_history<T>(
        &self,
        f: impl FnOnce(&mut optima_core::history::History, &crate::state::AppTargets) -> Result<T>,
    ) -> Result<T> {
        let state = self.app.state::<AppState>();
        let targets = state.targets();
        let mut history = state.history.lock().unwrap();
        f(&mut history, &targets)
    }
}

impl Env for AppEnv {
    fn now_s(&self) -> u64 {
        now_s()
    }

    fn game_running(&self) -> bool {
        game::is_game_running()
    }

    fn prompt(&self, p: Prompt, step: Option<&Candidate>) {
        let mut st = self.opt.status.lock().unwrap();
        st.prompt = Some(p);
        st.candidate = step.cloned();
    }

    fn progress(&self, summary: &Summary) {
        self.opt.status.lock().unwrap().summary = Some(summary.clone());
    }

    fn wait_in_position(&self) -> Result<()> {
        self.opt.ready.store(false, Ordering::SeqCst);
        self.wait_until(None, || {
            game::is_game_running() && self.opt.ready.load(Ordering::SeqCst)
        })?;
        std::thread::sleep(SETTLE);
        Ok(())
    }

    fn close_game(&self) -> Result<()> {
        game::request_close()?;
        if !self.wait_until(Some(CLOSE_TIMEOUT), || !game::is_game_running())? {
            // Rust asked something or ignored the request: hand it to the player.
            self.prompt(
                Prompt::CloseGame,
                self.opt.status.lock().unwrap().candidate.as_ref(),
            );
            self.wait_until(None, || !game::is_game_running())?;
        }
        // Rust writes client.cfg as it exits; give the file a moment.
        std::thread::sleep(Duration::from_secs(2));
        Ok(())
    }

    fn launch_game(&self) -> Result<()> {
        game::launch()?;
        if !self.wait_until(Some(LAUNCH_TIMEOUT), game::is_game_running)? {
            return Err(Error::Invalid(
                "Rust did not start; is Steam running and signed in?".into(),
            ));
        }
        Ok(())
    }

    fn stop_requested(&self) -> bool {
        self.stopped()
    }

    fn capture(&self, seconds: u32) -> Result<Sample> {
        let report = self
            .session
            .lock()
            .unwrap()
            .record(seconds, &self.caps, &|| self.stopped())?;
        Ok(Sample::from(&report))
    }

    fn already_set(&self, c: &Candidate) -> Result<bool> {
        let state = self.app.state::<AppState>();
        let targets = state.targets();
        let (kind, key, value) = resolve(c)?;
        use optima_core::history::Targets;
        let now = targets.get(kind)?.read(&key)?;
        Ok(now.is_some_and(|n| n.eq_ignore_ascii_case(&value)))
    }

    fn apply(&self, c: &Candidate) -> Result<Vec<u64>> {
        let (kind, key, value) = resolve(c)?;
        // Live changes are Windows settings, safe while the game runs.
        let running = !c.live && game::is_game_running();
        let source = c.source_id();
        self.with_history(|h, t| {
            Ok(h.apply_value(&source, kind, &key, &value, t, running)?
                .map(|ch| vec![ch.id])
                .unwrap_or_default())
        })
    }

    fn undo(&self, ids: &[u64]) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        self.with_history(|h, t| {
            for id in ids.iter().rev() {
                let kind = h.changes().find(|c| c.id == *id).map(|c| c.target_kind);
                // Windows settings can be undone with the game running.
                let running = kind != Some(TargetKind::Windows) && game::is_game_running();
                h.undo(*id, t, running)?;
            }
            Ok(())
        })
    }
}

/// Where a candidate writes, and the key and value.
fn resolve(c: &Candidate) -> Result<(TargetKind, String, String)> {
    match &c.kind {
        CandidateKind::Tweak { id } => {
            let tweak = tweaks::find(id).ok_or_else(|| Error::UnknownTweak(id.clone()))?;
            let (kind, key, value) = optima_core::history::resolve(&tweak.action)?;
            Ok((kind, key.to_string(), value.to_string()))
        }
        CandidateKind::Graphics { id, value } => {
            let s = graphics::find(id)
                .ok_or_else(|| Error::Invalid(format!("unknown graphics setting: {id}")))?;
            Ok((
                TargetKind::GameConfig,
                s.key.to_string(),
                s.normalize(value)?,
            ))
        }
    }
}

fn now_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn reports_dir(data_dir: &std::path::Path) -> PathBuf {
    data_dir.join("optimize")
}

fn save_report(data_dir: &std::path::Path, s: &Summary) -> Result<()> {
    let dir = reports_dir(data_dir);
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join(format!("{}.json", s.id)),
        serde_json::to_string(s)?,
    )?;
    Ok(())
}

/// Saved runs, newest first.
pub fn list_reports(data_dir: &std::path::Path) -> Result<Vec<Summary>> {
    let mut out: Vec<Summary> = match std::fs::read_dir(reports_dir(data_dir)) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .filter_map(|e| std::fs::read_to_string(e.path()).ok())
            .filter_map(|t| serde_json::from_str(&t).ok())
            .collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e.into()),
    };
    out.sort_by_key(|s| std::cmp::Reverse(s.started_at));
    Ok(out)
}
