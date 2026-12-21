//! Runs an auto-optimize session against the real game: the waits, the
//! timeouts, the stop button, and writing and undoing through the history.
//!
//! The parts that touch the PC sit behind [`Machine`], so all of this is
//! tested on any OS with a fake game and a fake clock.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::Serialize;

use crate::capture::Report;
use crate::history::{History, Targets};
use crate::optimize::{self, Candidate, Env, Mode, Prompt, Recording, Summary};
use crate::{Error, Result};

/// How long Rust gets to close on its own before the player is asked.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(90);
/// How long Steam gets to start the game.
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(300);
/// A moment to let the camera settle after the hotkey.
const SETTLE: Duration = Duration::from_secs(3);
/// Rust writes client.cfg as it exits; give the file a moment.
const AFTER_EXIT: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(250);

/// The PC a session runs on.
pub trait Machine {
    /// Unix time in seconds.
    fn now_s(&self) -> u64;
    /// A clock that only moves forward.
    fn elapsed(&self) -> Duration;
    fn sleep(&self, d: Duration);
    fn game_running(&self) -> bool;
    /// Asks the game to close. Does not wait.
    fn request_close(&self) -> Result<()>;
    /// Starts the game. Does not wait.
    fn launch(&self) -> Result<()>;
    /// Records frame times; ends with [`Error::Cancelled`] when `stop` does.
    fn record(&self, seconds: u32, stop: &dyn Fn() -> bool) -> Result<Report>;
    /// Runs `f` with the change history and the places changes are written.
    fn with_history(&self, f: &mut dyn FnMut(&mut History, &dyn Targets));
}

/// What the screen shows.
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
    /// The time box; both are 0 until the player is in position.
    pub started_at: u64,
    pub deadline: u64,
    /// Everything measured and decided so far; the final report once done.
    pub summary: Option<Summary>,
    pub error: Option<String>,
}

/// Shared between the running session, the hotkey and the screen.
#[derive(Default)]
pub struct Control {
    status: Mutex<Status>,
    stop: AtomicBool,
    ready: AtomicBool,
}

impl Control {
    /// The lock is only ever held inside this module, for one statement.
    fn status_mut(&self) -> MutexGuard<'_, Status> {
        self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn status(&self) -> Status {
        self.status_mut().clone()
    }

    /// Gets ready for a new run.
    pub fn begin(&self, mode: Mode, candidates: usize) {
        self.stop.store(false, Ordering::SeqCst);
        self.ready.store(false, Ordering::SeqCst);
        *self.status_mut() = Status {
            running: true,
            mode: Some(mode),
            prompt: Some(Prompt::Working),
            candidates,
            ..Default::default()
        };
    }

    /// The run ended with a report, or could not start.
    pub fn end(&self, result: std::result::Result<Summary, Error>) {
        let mut st = self.status_mut();
        st.running = false;
        st.prompt = None;
        st.candidate = None;
        match result {
            Ok(summary) => {
                st.error = summary.error.clone();
                st.summary = Some(summary);
            }
            Err(e) => st.error = Some(e.to_string()),
        }
    }

    /// The player asked to stop.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// The player is in position.
    pub fn ready(&self) {
        self.ready.store(true, Ordering::SeqCst);
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
}

/// Runs a session to the end and returns its report.
pub fn run(
    machine: &dyn Machine,
    control: &Control,
    mode: Mode,
    candidates: &[Candidate],
) -> Summary {
    optimize::run(&Session { machine, control }, mode, candidates)
}

struct Session<'a> {
    machine: &'a dyn Machine,
    control: &'a Control,
}

impl Session<'_> {
    /// Waits until `done` holds; `Ok(false)` on timeout. A stop ends the
    /// wait, unless `cleanup` is set.
    fn wait_until(
        &self,
        timeout: Option<Duration>,
        cleanup: bool,
        done: impl Fn() -> bool,
    ) -> Result<bool> {
        let begun = self.machine.elapsed();
        loop {
            if !cleanup && self.control.stopped() {
                return Err(Error::Cancelled);
            }
            if done() {
                return Ok(true);
            }
            if timeout.is_some_and(|t| self.machine.elapsed() - begun > t) {
                return Ok(false);
            }
            self.machine.sleep(POLL);
        }
    }

    fn with_history<T>(&self, mut f: impl FnMut(&mut History, &dyn Targets) -> T) -> Option<T> {
        let mut out = None;
        self.machine.with_history(&mut |h, t| out = Some(f(h, t)));
        out
    }
}

fn no_history() -> Error {
    Error::Invalid("the change history is not available".into())
}

impl Env for Session<'_> {
    fn now_s(&self) -> u64 {
        self.machine.now_s()
    }

    fn game_running(&self) -> bool {
        self.machine.game_running()
    }

    fn prompt(&self, p: Prompt, step: Option<&Candidate>) {
        let mut st = self.control.status_mut();
        st.prompt = Some(p);
        st.candidate = step.cloned();
    }

    fn progress(&self, summary: &Summary) {
        self.control.status_mut().summary = Some(summary.clone());
    }

    fn clock_started(&self, started_at: u64, deadline: u64) {
        let mut st = self.control.status_mut();
        st.started_at = started_at;
        st.deadline = deadline;
    }

    fn wait_in_position(&self) -> Result<()> {
        self.control.ready.store(false, Ordering::SeqCst);
        self.wait_until(None, false, || {
            self.machine.game_running() && self.control.ready.load(Ordering::SeqCst)
        })?;
        self.machine.sleep(SETTLE);
        Ok(())
    }

    fn close_game(&self, cleanup: bool) -> Result<()> {
        self.machine.request_close()?;
        let closed = || !self.machine.game_running();
        if !self.wait_until(Some(CLOSE_TIMEOUT), cleanup, closed)? {
            // Rust asked something or ignored the request: hand it to the
            // player.
            self.control.status_mut().prompt = Some(Prompt::CloseGame);
            self.wait_until(None, cleanup, closed)?;
        }
        self.machine.sleep(AFTER_EXIT);
        Ok(())
    }

    fn launch_game(&self) -> Result<()> {
        self.machine.launch()?;
        if !self.wait_until(Some(LAUNCH_TIMEOUT), false, || self.machine.game_running())? {
            return Err(Error::Invalid(
                "Rust did not start; is Steam running and signed in?".into(),
            ));
        }
        Ok(())
    }

    fn stop_requested(&self) -> bool {
        self.control.stopped()
    }

    fn capture(&self, seconds: u32) -> Result<Recording> {
        let report = self.machine.record(seconds, &|| self.control.stopped())?;
        Recording::from_report(&report)
    }

    fn already_set(&self, c: &Candidate) -> Result<bool> {
        let writes = c.writes()?;
        self.with_history(|_, targets| {
            for (_, kind, key, value) in &writes {
                let now = targets.get(*kind)?.read(key)?;
                if !now.is_some_and(|n| n.eq_ignore_ascii_case(value)) {
                    return Ok(false);
                }
            }
            Ok(true)
        })
        .unwrap_or_else(|| Err(no_history()))
    }

    fn apply(&self, c: &Candidate) -> Result<Vec<u64>> {
        let writes = c.writes()?;
        // Live changes are Windows settings, safe while the game runs.
        let running = !c.live && self.machine.game_running();
        self.with_history(|h, targets| {
            let changes = h.apply_trial(&writes, targets, running)?;
            Ok(changes.iter().map(|c| c.id).collect())
        })
        .unwrap_or_else(|| Err(no_history()))
    }

    fn keep(&self, ids: &[u64]) {
        // If this can't be saved the change stays on trial and the next
        // start of the app undoes it: the safe side.
        self.with_history(|h, _| h.set_trial(ids, false).is_ok());
    }

    fn undo(&self, ids: &[u64]) -> Vec<u64> {
        let running = self.machine.game_running();
        self.with_history(|h, targets| {
            h.undo_many(ids, targets, running)
                .failed
                .iter()
                .map(|f| f.change.id)
                .collect()
        })
        .unwrap_or_else(|| ids.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::path::PathBuf;

    use super::*;
    use crate::history::{GameConfig, Target, TargetKind};
    use crate::optimize::{candidates, CandidateKind, GraphicsItem, Outcome, Verdict};
    use crate::windows::fake::FakeBackend;
    use crate::windows::WindowsTarget;

    const CFG: &str = "tree.quality \"400\"\r\ngraphics.shadowmode \"2\"\r\n";

    struct Pc {
        dir: tempfile::TempDir,
        windows: WindowsTarget<FakeBackend>,
        game: GameConfig,
    }

    impl Targets for Pc {
        fn get(&self, kind: TargetKind) -> Result<&dyn Target> {
            match kind {
                TargetKind::GameConfig => Ok(&self.game),
                TargetKind::Windows => Ok(&self.windows),
                TargetKind::LaunchOptions => Err(Error::SteamConfigNotFound),
            }
        }
    }

    type Fps = Box<dyn Fn(&str) -> f64>;

    /// A PC with a game that takes time to close, start and load, and a
    /// player who presses the hotkey once in position.
    struct Fake {
        pc: Pc,
        history: RefCell<History>,
        control: Control,
        clock: Cell<Duration>,
        running: Cell<bool>,
        closes_at: Cell<Option<Duration>>,
        close_takes: Duration,
        rejoin_takes: Duration,
        ready_at: Cell<Duration>,
        /// Average FPS for the config the game was started with.
        fps: Fps,
        /// The config the game read when it started.
        loaded: RefCell<String>,
        cap: Option<f64>,
        recordings: Cell<u32>,
        restarts: Cell<u32>,
        unfocused: Vec<u32>,
        stop_in_recording: Option<u32>,
        prompts: RefCell<Vec<Prompt>>,
    }

    impl Fake {
        fn new(fps: impl Fn(&str) -> f64 + 'static) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("client.cfg");
            std::fs::write(&path, CFG).unwrap();
            let backend = FakeBackend::default();
            *backend.scheme.lock().unwrap() = "balanced".into();
            Fake {
                history: RefCell::new(History::load(&dir.path().join("history.json")).unwrap()),
                pc: Pc {
                    windows: WindowsTarget {
                        backend,
                        game_exe: Some(PathBuf::from("RustClient.exe")),
                    },
                    game: GameConfig { path },
                    dir,
                },
                control: Control::default(),
                clock: Cell::new(Duration::ZERO),
                running: Cell::new(true),
                closes_at: Cell::new(None),
                close_takes: Duration::from_secs(10),
                rejoin_takes: Duration::from_secs(90),
                ready_at: Cell::new(Duration::from_secs(60)),
                fps: Box::new(fps),
                loaded: RefCell::new(CFG.into()),
                cap: None,
                recordings: Cell::new(0),
                restarts: Cell::new(0),
                unfocused: vec![],
                stop_in_recording: None,
                prompts: RefCell::default(),
            }
        }

        fn cfg(&self) -> String {
            std::fs::read_to_string(&self.pc.game.path).unwrap()
        }

        fn run(&self, mode: Mode, candidates: &[Candidate]) -> Summary {
            self.control.begin(mode, candidates.len());
            run(self, &self.control, mode, candidates)
        }

        fn active(&self) -> usize {
            let h = self.history.borrow();
            let n = h
                .changes()
                .filter(|c| c.status == crate::history::ChangeStatus::Active)
                .count();
            n
        }
    }

    impl Machine for Fake {
        fn now_s(&self) -> u64 {
            1_000_000 + self.clock.get().as_secs()
        }
        fn elapsed(&self) -> Duration {
            self.clock.get()
        }
        fn sleep(&self, d: Duration) {
            self.clock.set(self.clock.get() + d);
            if self.closes_at.get().is_some_and(|t| self.clock.get() >= t) {
                self.closes_at.set(None);
                self.running.set(false);
            }
            // Reading the status here fails if the session holds its lock
            // while it waits, as the screen would.
            let st = self.control.status.try_lock().expect("status is locked");
            let prompt = st.prompt;
            drop(st);
            if let Some(p) = prompt {
                if self.prompts.borrow().last() != Some(&p) {
                    self.prompts.borrow_mut().push(p);
                }
                let asks = matches!(p, Prompt::GetInPosition | Prompt::BackInPosition);
                if asks && self.clock.get() >= self.ready_at.get() {
                    self.control.ready();
                }
            }
        }
        fn game_running(&self) -> bool {
            self.running.get()
        }
        fn request_close(&self) -> Result<()> {
            self.closes_at
                .set(Some(self.clock.get() + self.close_takes));
            Ok(())
        }
        fn launch(&self) -> Result<()> {
            assert!(!self.running.get());
            self.restarts.set(self.restarts.get() + 1);
            *self.loaded.borrow_mut() = self.cfg();
            self.running.set(true);
            self.ready_at.set(self.clock.get() + self.rejoin_takes);
            Ok(())
        }
        fn record(&self, seconds: u32, stop: &dyn Fn() -> bool) -> Result<Report> {
            assert!(self.running.get(), "recording without the game");
            let n = self.recordings.get() + 1;
            self.recordings.set(n);
            self.clock
                .set(self.clock.get() + Duration::from_secs(u64::from(seconds)));
            if self.stop_in_recording == Some(n) {
                self.control.stop();
            }
            if stop() {
                return Err(Error::Cancelled);
            }
            let fps = (self.fps)(&self.loaded.borrow());
            let fps = self.cap.map_or(fps, |cap| fps.min(cap));
            Ok(Report {
                id: n.to_string(),
                started_at: 0,
                duration_s: seconds,
                frames: 1000,
                avg_fps: fps,
                low_1_fps: fps * 0.6,
                low_01_fps: fps * 0.4,
                stutters: 0,
                cpu_bound_percent: None,
                gpu_bound_percent: None,
                waiting_percent: None,
                fps_cap: self.cap.filter(|cap| fps >= *cap),
                unfocused_s: self.unfocused.contains(&n).then_some(seconds),
                excluded_frames: 0,
                frame_times_ms: vec![],
            })
        }
        fn with_history(&self, f: &mut dyn FnMut(&mut History, &dyn Targets)) {
            f(&mut self.history.borrow_mut(), &self.pc);
        }
    }

    fn gfx(id: &str, value: &str) -> Candidate {
        Candidate {
            kind: CandidateKind::Graphics {
                id: id.into(),
                value: value.into(),
            },
            live: false,
        }
    }

    fn power_plan() -> Candidate {
        Candidate {
            kind: CandidateKind::Tweak {
                id: "power-plan".into(),
            },
            live: true,
        }
    }

    const TREES_LOW: &str = "tree.quality \"50\"";
    const SHADOWS_LOW: &str = "graphics.shadowmode \"1\"";

    /// Fewer trees help, lower shadows don't.
    fn trees_help(cfg: &str) -> f64 {
        if cfg.contains(TREES_LOW) {
            115.0
        } else {
            100.0
        }
    }

    fn both() -> [Candidate; 2] {
        [gfx("tree-quality", "50"), gfx("shadow-quality", "1")]
    }

    #[test]
    fn keeps_what_helps_and_undoes_the_rest() {
        let pc = Fake::new(trees_help);
        let s = pc.run(Mode::Deep, &both());
        assert_eq!(s.outcome, Outcome::Completed, "{:?}", s.error);
        let verdicts: Vec<_> = s.steps.iter().map(|x| x.verdict).collect();
        assert_eq!(verdicts, [Verdict::Kept, Verdict::WithinNoise]);
        assert_eq!(pc.cfg(), CFG.replace("tree.quality \"400\"", TREES_LOW));
        assert_eq!(s.result.unwrap().avg_fps, 115.0);
        assert_eq!(s.steps[1].before.unwrap().avg_fps, 115.0);
        assert!(s.not_undone.is_empty());
        // Kept changes are no longer on trial.
        assert!(pc.history.borrow().changes().all(|c| !c.trial));
        // One restart per change, one to undo the second before the check.
        assert_eq!(pc.restarts.get(), 3);
    }

    #[test]
    fn stopping_while_recording_undoes_the_change_and_earlier_rejected_ones() {
        // Baselines are recordings 1 to 3, shadows 4, trees 5.
        for stop_in in [4, 5] {
            let mut pc = Fake::new(|_| 100.0);
            pc.stop_in_recording = Some(stop_in);
            let s = pc.run(
                Mode::Deep,
                &[gfx("shadow-quality", "1"), gfx("tree-quality", "50")],
            );
            assert_eq!(s.outcome, Outcome::Stopped);
            assert!(s.error.is_none() && s.not_undone.is_empty());
            assert_eq!(pc.cfg(), CFG, "stopped in recording {stop_in}");
            assert_eq!(pc.active(), 0);
        }
    }

    #[test]
    fn stopping_keeps_what_was_already_kept() {
        let mut pc = Fake::new(trees_help);
        // Trees are recorded twice (4 and 5), shadows are recording 6.
        pc.stop_in_recording = Some(6);
        let s = pc.run(Mode::Deep, &both());
        assert_eq!(s.outcome, Outcome::Stopped);
        assert_eq!(pc.cfg(), CFG.replace("tree.quality \"400\"", TREES_LOW));
    }

    #[test]
    fn a_game_that_is_slow_to_close_is_handed_to_the_player() {
        let mut pc = Fake::new(trees_help);
        pc.close_takes = Duration::from_secs(200);
        let s = pc.run(Mode::Deep, &both()[..1]);
        assert_eq!(s.outcome, Outcome::Completed, "{:?}", s.error);
        assert!(pc.prompts.borrow().contains(&Prompt::CloseGame));
        assert_eq!(s.steps[0].verdict, Verdict::Kept);
    }

    #[test]
    fn a_change_that_only_looked_good_once_is_not_kept() {
        let n = Cell::new(0);
        // Recording 4 is the first of the change: a lucky one.
        let pc = Fake::new(move |_| {
            n.set(n.get() + 1);
            if n.get() == 4 {
                108.0
            } else {
                100.0
            }
        });
        let s = pc.run(Mode::Deep, &both()[..1]);
        assert_eq!(s.steps[0].verdict, Verdict::WithinNoise);
        assert_eq!(pc.cfg(), CFG);
    }

    #[test]
    fn a_gain_the_final_check_does_not_confirm_is_undone() {
        for (end, outcome) in [(100.0, Outcome::NotConfirmed), (80.0, Outcome::HardStop)] {
            let n = Cell::new(0);
            let pc = Fake::new(move |_| {
                n.set(n.get() + 1);
                match n.get() {
                    1..=3 => 100.0,
                    4 | 5 => 115.0,
                    _ => end,
                }
            });
            let s = pc.run(Mode::Deep, &both()[..1]);
            assert_eq!(s.outcome, outcome);
            assert_eq!(pc.cfg(), CFG);
            assert_eq!(pc.active(), 0);
        }
    }

    #[test]
    fn a_capped_baseline_ends_the_run_before_anything_changes() {
        let mut pc = Fake::new(|_| 200.0);
        pc.cap = Some(141.0);
        let s = pc.run(Mode::Deep, &both());
        assert_eq!((s.outcome, s.fps_cap), (Outcome::Failed, Some(141.0)));
        assert_eq!(pc.history.borrow().changes().count(), 0);
    }

    #[test]
    fn reaching_the_cap_ends_the_run_with_the_gain_kept() {
        let mut pc = Fake::new(trees_help);
        pc.cap = Some(112.0);
        let s = pc.run(Mode::Deep, &both());
        assert_eq!((s.outcome, s.fps_cap), (Outcome::CapReached, Some(112.0)));
        assert_eq!(s.steps.len(), 1);
        assert!(pc.cfg().contains(TREES_LOW));
    }

    #[test]
    fn a_background_recording_is_repeated_not_judged() {
        let mut pc = Fake::new(trees_help);
        pc.unfocused = vec![2, 5];
        let s = pc.run(Mode::Deep, &both()[..1]);
        assert_eq!(s.outcome, Outcome::Completed, "{:?}", s.error);
        // 3 baselines, 2 for the change, 2 at the end, 2 repeated.
        assert_eq!(pc.recordings.get(), 9);

        let mut pc = Fake::new(trees_help);
        pc.unfocused = (1..99).collect();
        let s = pc.run(Mode::Deep, &both());
        assert_eq!(s.outcome, Outcome::Failed);
        assert!(s.error.unwrap().contains("background"));
    }

    #[test]
    fn live_changes_need_no_restart() {
        let pc = Fake::new(|_| 100.0);
        let s = pc.run(Mode::Quick, &[power_plan()]);
        assert_eq!(s.steps[0].verdict, Verdict::WithinNoise);
        assert_eq!(*pc.pc.windows.backend.scheme.lock().unwrap(), "balanced");
        assert_eq!(pc.restarts.get(), 0);
        assert!(pc.running.get());
    }

    #[test]
    fn a_setting_already_in_place_is_skipped_without_a_restart() {
        let pc = Fake::new(|_| 100.0);
        let s = pc.run(Mode::Quick, &[gfx("tree-quality", "400")]);
        assert_eq!(s.steps[0].verdict, Verdict::AlreadySet);
        assert_eq!(pc.restarts.get(), 0);
    }

    #[test]
    fn a_quick_run_tests_several_groups_inside_its_time_box() {
        let mut pc = Fake::new(|c| {
            if c.contains(SHADOWS_LOW) {
                112.0
            } else {
                100.0
            }
        });
        // Waiting for the player at the start doesn't use up the time box.
        pc.ready_at = Cell::new(Duration::from_secs(1200));
        let now = [
            ("shadow-quality", "2"),
            ("tree-quality", "400"),
            ("lod-bias", "2"),
            ("water-quality", "2"),
            ("particle-quality", "100"),
        ]
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .into();
        let s = pc.run(Mode::Quick, &candidates(&now, Mode::Quick));
        assert_eq!(s.outcome, Outcome::TimeUp);
        let groups = s
            .steps
            .iter()
            .filter(|x| matches!(x.candidate.kind, CandidateKind::GraphicsGroup { .. }))
            .count();
        assert!(groups >= 2, "{groups} groups");
        assert!(s.ended_at - s.started_at <= Mode::Quick.budget_s());
        assert!(pc.cfg().contains(SHADOWS_LOW) && !pc.cfg().contains(TREES_LOW));
        assert_eq!(pc.active(), 1);
    }

    #[test]
    fn a_group_is_applied_and_undone_as_one() {
        let pc = Fake::new(|_| 100.0);
        let item = |id: &str, value: &str| GraphicsItem {
            id: id.into(),
            value: value.into(),
        };
        let group = Candidate {
            kind: CandidateKind::GraphicsGroup {
                id: crate::graphics::Group::Shadows,
                items: vec![item("shadow-quality", "1"), item("tree-quality", "50")],
            },
            live: false,
        };
        let s = pc.run(Mode::Quick, &[group]);
        assert_eq!(s.steps[0].change_ids.len(), 2);
        assert_eq!(s.steps[0].verdict, Verdict::WithinNoise);
        assert_eq!(pc.cfg(), CFG);
    }

    #[test]
    fn a_run_cut_short_is_cleaned_up_at_the_next_start() {
        let pc = Fake::new(|_| 100.0);
        pc.running.set(false);
        let session = Session {
            machine: &pc,
            control: &pc.control,
        };
        session.apply(&gfx("tree-quality", "50")).unwrap();
        assert!(pc.cfg().contains(TREES_LOW));
        // The app is gone; the next one only has the history file.
        let mut h = History::load(&pc.pc.dir.path().join("history.json")).unwrap();
        assert_eq!(h.undo_trials(&pc.pc, false).undone.len(), 1);
        assert_eq!(pc.cfg(), CFG);
    }
}
