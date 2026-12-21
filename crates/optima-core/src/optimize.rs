//! Auto-optimize: an A/B loop that keeps a change only when it measurably
//! helps on this PC.
//!
//! 1. Two baseline captures, taken back to back, give the reference and the
//!    run-to-run noise band.
//! 2. Each candidate is applied, measured, and kept only if average FPS or
//!    the 1% low beats the reference by more than the noise, without the
//!    other getting worse by more than the noise. Anything else is undone.
//! 3. The run is time-boxed. Before the next step, it checks there is time
//!    for that step and a final check; if not, it finishes.
//! 4. A final capture checks the result against the baseline. If it is worse
//!    by more than the noise, every change of the run is undone (hard stop).
//!
//! Rust reads client.cfg only at startup and rewrites it on exit, so most
//! candidates need a restart: the run closes the game, makes the change,
//! starts the game again through Steam and waits for the player to rejoin
//! and say they are back in position. Windows-only changes such as the power
//! plan are tested live. Config changes can't be undone while the game
//! runs, so a rejected one is undone at the next restart.
//!
//! The loop talks to the world through [`Env`], so it runs the same against
//! the real game and in tests.

use serde::{Deserialize, Serialize};

use crate::capture::Report;
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Quick,
    Deep,
}

impl Mode {
    pub fn budget_s(self) -> u64 {
        match self {
            Mode::Quick => 15 * 60,
            Mode::Deep => 45 * 60,
        }
    }

    pub fn capture_s(self) -> u32 {
        match self {
            Mode::Quick => 30,
            Mode::Deep => 60,
        }
    }
}

/// Time a step that needs a restart is expected to take on top of its
/// capture: close, start, load and get back into position.
pub const RESTART_ESTIMATE_S: u64 = 180;
/// Time for a live step on top of its capture.
pub const LIVE_ESTIMATE_S: u64 = 15;
/// The noise band never drops below these, in percent: two runs that happen
/// to agree closely don't make a 1% gain real.
pub const MIN_NOISE_AVG_PCT: f64 = 2.0;
pub const MIN_NOISE_LOW_PCT: f64 = 3.0;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum CandidateKind {
    /// A tweak from the catalog, by id.
    Tweak { id: String },
    /// A graphics setting, by id, and the value to try.
    Graphics { id: String, value: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub kind: CandidateKind,
    /// True when the change works while the game runs (Windows settings).
    pub live: bool,
}

impl Candidate {
    /// History id of the change, as recorded by `History`.
    pub fn source_id(&self) -> String {
        match &self.kind {
            CandidateKind::Tweak { id } => id.clone(),
            CandidateKind::Graphics { id, .. } => {
                format!("{}{id}", crate::graphics::HISTORY_PREFIX)
            }
        }
    }
}

/// The two numbers a step is judged on.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    pub avg_fps: f64,
    pub low_1_fps: f64,
}

impl From<&Report> for Sample {
    fn from(r: &Report) -> Self {
        Self {
            avg_fps: r.avg_fps,
            low_1_fps: r.low_1_fps,
        }
    }
}

impl Sample {
    fn mean(a: Sample, b: Sample) -> Sample {
        Sample {
            avg_fps: (a.avg_fps + b.avg_fps) / 2.0,
            low_1_fps: (a.low_1_fps + b.low_1_fps) / 2.0,
        }
    }
}

/// Run-to-run noise, as a percentage of the reference.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Noise {
    pub avg_pct: f64,
    pub low_pct: f64,
}

impl Noise {
    /// The spread of two baseline runs, with a floor.
    pub fn from_baselines(a: Sample, b: Sample) -> Noise {
        let spread = |x: f64, y: f64| {
            let mean = (x + y) / 2.0;
            if mean > 0.0 {
                (x - y).abs() / mean * 100.0
            } else {
                0.0
            }
        };
        Noise {
            avg_pct: spread(a.avg_fps, b.avg_fps).max(MIN_NOISE_AVG_PCT),
            low_pct: spread(a.low_1_fps, b.low_1_fps).max(MIN_NOISE_LOW_PCT),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Verdict {
    /// Measurably better: kept.
    Kept,
    /// No change beyond the noise: undone.
    WithinNoise,
    /// Measurably worse: undone.
    Worse,
    /// Already set on this PC: nothing to test.
    AlreadySet,
    /// Applying or measuring failed: undone if it was applied.
    Failed,
}

/// Judges `after` against `reference`. Kept needs one of the two numbers to
/// rise beyond the noise and neither to fall beyond it.
pub fn judge(reference: Sample, after: Sample, noise: Noise) -> Verdict {
    let pct = |new: f64, old: f64| {
        if old > 0.0 {
            (new - old) / old * 100.0
        } else {
            0.0
        }
    };
    let d_avg = pct(after.avg_fps, reference.avg_fps);
    let d_low = pct(after.low_1_fps, reference.low_1_fps);
    let worse = d_avg < -noise.avg_pct || d_low < -noise.low_pct;
    let better = d_avg > noise.avg_pct || d_low > noise.low_pct;
    if worse {
        Verdict::Worse
    } else if better {
        Verdict::Kept
    } else {
        Verdict::WithinNoise
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub candidate: Candidate,
    pub verdict: Verdict,
    /// The reference it was judged against, and what it measured.
    pub before: Option<Sample>,
    pub after: Option<Sample>,
    /// History ids of the changes this step made.
    pub change_ids: Vec<u64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    /// Every candidate was tried.
    Completed,
    /// The time box ran out first.
    TimeUp,
    /// The player stopped the run.
    Stopped,
    /// The final check came out worse than the baseline, so everything this
    /// run changed was undone.
    HardStop,
    /// The run failed before it could measure a baseline.
    Failed,
}

/// What the player is asked to do, shown on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Prompt {
    /// Start Rust, join a server, stand at the spot to measure, then press
    /// the hotkey.
    GetInPosition,
    /// Back in the same spot after a restart, then press the hotkey.
    BackInPosition,
    /// Recording: stay still, keep the game in focus.
    Recording,
    /// The app is closing Rust so a config change can be written.
    Closing,
    /// The app couldn't close Rust: the player is asked to close it.
    CloseGame,
    /// The app is starting Rust through Steam.
    Launching,
    /// Working: applying or undoing.
    Working,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: String,
    pub mode: Mode,
    pub started_at: u64,
    pub ended_at: u64,
    pub outcome: Outcome,
    pub baseline: Option<Sample>,
    pub noise: Option<Noise>,
    /// The final check, or the best kept sample when there was no time for it.
    pub result: Option<Sample>,
    pub steps: Vec<Step>,
    pub error: Option<String>,
}

/// Everything the loop needs from the outside world. Waits return
/// `Err(Error::Cancelled)` when the player stops the run.
pub trait Env {
    fn now_s(&self) -> u64;
    fn game_running(&self) -> bool;
    /// Shows a prompt. Called before every wait.
    fn prompt(&self, p: Prompt, step: Option<&Candidate>);
    /// Reports progress: a step was decided, or a baseline was measured.
    fn progress(&self, summary: &Summary);
    /// Waits until the game runs and the player says they are in position.
    fn wait_in_position(&self) -> Result<()>;
    /// Closes the game and waits until it has exited.
    fn close_game(&self) -> Result<()>;
    /// Starts the game through Steam.
    fn launch_game(&self) -> Result<()>;
    /// True when the player asked to stop.
    fn stop_requested(&self) -> bool;
    fn capture(&self, seconds: u32) -> Result<Sample>;
    /// Whether the candidate's value is already in place.
    fn already_set(&self, c: &Candidate) -> Result<bool>;
    /// Applies a candidate and returns the history ids it recorded.
    fn apply(&self, c: &Candidate) -> Result<Vec<u64>>;
    /// Undoes history changes, newest first.
    fn undo(&self, ids: &[u64]) -> Result<()>;
}

/// Runs a whole session. Never leaves a rejected change applied: those are
/// undone at the next close, at the end, or by the hard stop.
pub fn run(env: &dyn Env, mode: Mode, candidates: &[Candidate]) -> Summary {
    let started_at = env.now_s();
    let deadline = started_at + mode.budget_s();
    let mut s = Summary {
        id: started_at.to_string(),
        mode,
        started_at,
        ended_at: started_at,
        outcome: Outcome::Completed,
        baseline: None,
        noise: None,
        result: None,
        steps: Vec::new(),
        error: None,
    };
    let fail = |s: &mut Summary, e: Error, outcome| {
        s.outcome = if matches!(e, Error::Cancelled) {
            Outcome::Stopped
        } else {
            outcome
        };
        if !matches!(e, Error::Cancelled) {
            s.error = Some(e.to_string());
        }
    };

    // 1. Baseline.
    env.prompt(Prompt::GetInPosition, None);
    let baseline = (|| -> Result<(Sample, Sample)> {
        env.wait_in_position()?;
        env.prompt(Prompt::Recording, None);
        let a = env.capture(mode.capture_s())?;
        let b = env.capture(mode.capture_s())?;
        Ok((a, b))
    })();
    let (a, b) = match baseline {
        Ok(ab) => ab,
        Err(e) => {
            fail(&mut s, e, Outcome::Failed);
            s.ended_at = env.now_s();
            return s;
        }
    };
    let noise = Noise::from_baselines(a, b);
    let base = Sample::mean(a, b);
    s.baseline = Some(base);
    s.noise = Some(noise);
    env.progress(&s);

    let mut reference = base;
    // Rejected config changes waiting for the next restart.
    let mut pending_undo: Vec<u64> = Vec::new();
    let mut kept: Vec<u64> = Vec::new();
    let capture_s = u64::from(mode.capture_s());

    // 2. Candidates.
    for c in candidates {
        if env.stop_requested() {
            s.outcome = Outcome::Stopped;
            break;
        }
        let step_s = capture_s
            + if c.live {
                LIVE_ESTIMATE_S
            } else {
                RESTART_ESTIMATE_S
            };
        // Leave room for the final check.
        let final_s = capture_s
            + if pending_undo.is_empty() {
                LIVE_ESTIMATE_S
            } else {
                RESTART_ESTIMATE_S
            };
        if env.now_s() + step_s + final_s > deadline {
            s.outcome = Outcome::TimeUp;
            break;
        }
        match env.already_set(c) {
            Ok(true) => {
                s.steps
                    .push(step(c, Verdict::AlreadySet, None, None, vec![], None));
                env.progress(&s);
                continue;
            }
            Ok(false) => {}
            Err(e) => {
                s.steps.push(step(
                    c,
                    Verdict::Failed,
                    None,
                    None,
                    vec![],
                    Some(e.to_string()),
                ));
                env.progress(&s);
                continue;
            }
        }
        // The ids of what this step applied travel with any error, so a
        // failure after the apply still gets undone.
        let mut ids: Vec<u64> = Vec::new();
        let result = (|| -> Result<Sample> {
            if !c.live {
                stop_game(env, Some(c))?;
                env.prompt(Prompt::Working, Some(c));
                env.undo(&pending_undo)?;
                pending_undo.clear();
            }
            env.prompt(Prompt::Working, Some(c));
            ids = env.apply(c)?;
            if !c.live {
                start_game(env, Some(c))?;
            }
            env.prompt(Prompt::Recording, Some(c));
            env.capture(mode.capture_s())
        })();
        match result {
            Ok(after) => {
                let before = reference;
                let verdict = judge(reference, after, noise);
                if verdict == Verdict::Kept {
                    reference = after;
                    kept.extend(&ids);
                } else if c.live {
                    let _ = env.undo(&ids);
                } else {
                    pending_undo.extend(&ids);
                }
                s.steps
                    .push(step(c, verdict, Some(before), Some(after), ids, None));
                env.progress(&s);
            }
            Err(e) => {
                if c.live {
                    let _ = env.undo(&ids);
                } else {
                    pending_undo.extend(&ids);
                }
                let cancelled = matches!(e, Error::Cancelled);
                s.steps.push(step(
                    c,
                    Verdict::Failed,
                    Some(reference),
                    None,
                    ids,
                    (!cancelled).then(|| e.to_string()),
                ));
                env.progress(&s);
                if cancelled {
                    s.outcome = Outcome::Stopped;
                    break;
                }
            }
        }
    }

    // 3. Undo what is still waiting, then the final check.
    let stopped = s.outcome == Outcome::Stopped;
    let finish = (|| -> Result<Option<Sample>> {
        if !pending_undo.is_empty() {
            stop_game(env, None)?;
            env.prompt(Prompt::Working, None);
            env.undo(&pending_undo)?;
            pending_undo.clear();
            if stopped || kept.is_empty() {
                return Ok(None);
            }
            start_game(env, None)?;
        } else if stopped || kept.is_empty() || !env.game_running() {
            return Ok(None);
        }
        env.prompt(Prompt::Recording, None);
        env.capture(mode.capture_s()).map(Some)
    })();
    match finish {
        Ok(Some(final_sample)) => {
            s.result = Some(final_sample);
            if judge(base, final_sample, noise) == Verdict::Worse {
                // 4. Hard stop: the run as a whole made things worse.
                s.outcome = Outcome::HardStop;
                let undo = stop_game(env, None).and_then(|_| {
                    env.prompt(Prompt::Working, None);
                    env.undo(&kept)
                });
                if let Err(e) = undo {
                    s.error = Some(e.to_string());
                }
            }
        }
        Ok(None) => s.result = Some(reference),
        Err(e) => {
            if !matches!(e, Error::Cancelled) {
                s.error = Some(e.to_string());
            }
            s.result = Some(reference);
            if matches!(s.outcome, Outcome::Completed | Outcome::TimeUp) {
                s.outcome = Outcome::Stopped;
            }
        }
    }
    s.ended_at = env.now_s();
    env.progress(&s);
    s
}

/// Tweaks tested live, then restart tweaks, in the order tried. Launch
/// options are left out: Steam must be closed to write them, and the run
/// relaunches the game through Steam.
const LIVE_TWEAKS: &[&str] = &["power-plan", "game-mode"];
const RESTART_TWEAKS: &[&str] = &["grass-distance", "motion-blur", "fullscreen-opt"];
/// Graphics settings to try lowering to their Competitive value, biggest
/// expected gain first.
const GRAPHICS_ORDER: &[&str] = &[
    "tree-quality",
    "shadow-quality",
    "lod-bias",
    "grass-quality",
    "water-reflections",
    "shadow-lights",
    "mesh-quality",
    "terrain-quality",
    "ambient-occlusion",
    "contact-shadows",
    "aggressive-shadow-lod",
    "parallax",
    "particle-quality",
    "water-quality",
];

/// The candidates for this PC, in the order they are tried: live Windows
/// changes first (cheap to test), then the graphics settings that cost the
/// most, then the other restart tweaks. A graphics setting is only tried
/// when its Competitive value is cheaper than what the player has now
/// (`graphics_now`, by setting id); a missing one is skipped.
pub fn candidates(graphics_now: &std::collections::HashMap<String, String>) -> Vec<Candidate> {
    let tweak = |id: &str, live| Candidate {
        kind: CandidateKind::Tweak { id: id.to_string() },
        live,
    };
    let mut out: Vec<Candidate> = LIVE_TWEAKS.iter().map(|id| tweak(id, true)).collect();
    for id in GRAPHICS_ORDER {
        let Some(setting) = crate::graphics::find(id) else {
            continue;
        };
        let Some(now) = graphics_now.get(*id) else {
            continue;
        };
        let target = setting.preset_value(crate::graphics::Preset::Competitive);
        let cheaper = match (now.trim().parse::<f64>(), target.parse::<f64>()) {
            (Ok(n), Ok(t)) => t < n,
            _ => !now.trim().eq_ignore_ascii_case(target),
        };
        if cheaper {
            out.push(Candidate {
                kind: CandidateKind::Graphics {
                    id: id.to_string(),
                    value: target.to_string(),
                },
                live: false,
            });
        }
    }
    out.extend(RESTART_TWEAKS.iter().map(|id| tweak(id, false)));
    out
}

/// Closes the game if it runs.
fn stop_game(env: &dyn Env, c: Option<&Candidate>) -> Result<()> {
    if env.game_running() {
        env.prompt(Prompt::Closing, c);
        env.close_game()?;
    }
    Ok(())
}

/// Starts the game and waits for the player to be back in position.
fn start_game(env: &dyn Env, c: Option<&Candidate>) -> Result<()> {
    env.prompt(Prompt::Launching, c);
    env.launch_game()?;
    env.prompt(Prompt::BackInPosition, c);
    env.wait_in_position()
}

fn step(
    c: &Candidate,
    verdict: Verdict,
    before: Option<Sample>,
    after: Option<Sample>,
    change_ids: Vec<u64>,
    error: Option<String>,
) -> Step {
    Step {
        candidate: c.clone(),
        verdict,
        before,
        after,
        change_ids,
        error,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;

    use super::*;

    fn sample(avg: f64, low: f64) -> Sample {
        Sample {
            avg_fps: avg,
            low_1_fps: low,
        }
    }

    const NOISE: Noise = Noise {
        avg_pct: 2.0,
        low_pct: 3.0,
    };

    #[test]
    fn judging_against_the_noise_band() {
        let r = sample(100.0, 60.0);
        assert_eq!(judge(r, sample(103.0, 60.0), NOISE), Verdict::Kept);
        assert_eq!(judge(r, sample(100.0, 62.5), NOISE), Verdict::Kept);
        assert_eq!(judge(r, sample(101.5, 61.0), NOISE), Verdict::WithinNoise);
        assert_eq!(judge(r, sample(97.0, 60.0), NOISE), Verdict::Worse);
        // A higher average does not excuse much worse lows.
        assert_eq!(judge(r, sample(110.0, 55.0), NOISE), Verdict::Worse);
    }

    #[test]
    fn the_noise_band_comes_from_the_baselines_with_a_floor() {
        let n = Noise::from_baselines(sample(100.0, 60.0), sample(110.0, 60.0));
        assert!((n.avg_pct - 9.52).abs() < 0.01);
        assert_eq!(n.low_pct, MIN_NOISE_LOW_PCT);
    }

    #[derive(Default)]
    struct FakeEnv {
        now: Cell<u64>,
        running: Cell<bool>,
        captures: RefCell<VecDeque<Sample>>,
        already: Vec<String>,
        next_id: Cell<u64>,
        applied: RefCell<Vec<u64>>,
        undone: RefCell<Vec<u64>>,
        closes: Cell<u32>,
        launches: Cell<u32>,
        /// Cancel on this call to wait_in_position (1-based).
        cancel_on_wait: Option<u32>,
        waits: Cell<u32>,
        prompts: RefCell<Vec<Prompt>>,
        live_ids: RefCell<Vec<u64>>,
    }

    impl FakeEnv {
        fn new(captures: &[Sample]) -> Self {
            FakeEnv {
                now: Cell::new(1_000),
                running: Cell::new(true),
                captures: RefCell::new(captures.iter().copied().collect()),
                ..Default::default()
            }
        }
        fn tick(&self, s: u64) {
            self.now.set(self.now.get() + s);
        }
    }

    impl Env for FakeEnv {
        fn now_s(&self) -> u64 {
            self.now.get()
        }
        fn game_running(&self) -> bool {
            self.running.get()
        }
        fn prompt(&self, p: Prompt, _: Option<&Candidate>) {
            self.prompts.borrow_mut().push(p);
        }
        fn progress(&self, _: &Summary) {}
        fn wait_in_position(&self) -> Result<()> {
            self.waits.set(self.waits.get() + 1);
            if self.cancel_on_wait == Some(self.waits.get()) {
                return Err(Error::Cancelled);
            }
            self.tick(60);
            Ok(())
        }
        fn close_game(&self) -> Result<()> {
            assert!(self.running.get());
            self.closes.set(self.closes.get() + 1);
            self.running.set(false);
            self.tick(20);
            Ok(())
        }
        fn launch_game(&self) -> Result<()> {
            assert!(!self.running.get());
            self.launches.set(self.launches.get() + 1);
            self.running.set(true);
            self.tick(60);
            Ok(())
        }
        fn stop_requested(&self) -> bool {
            false
        }
        fn capture(&self, seconds: u32) -> Result<Sample> {
            self.tick(u64::from(seconds) + 5);
            self.captures
                .borrow_mut()
                .pop_front()
                .ok_or_else(|| Error::Invalid("no capture scripted".into()))
        }
        fn already_set(&self, c: &Candidate) -> Result<bool> {
            Ok(self.already.contains(&c.source_id()))
        }
        fn apply(&self, c: &Candidate) -> Result<Vec<u64>> {
            // Config changes can only be written with the game closed.
            assert!(
                c.live || !self.running.get(),
                "config written while the game runs"
            );
            self.next_id.set(self.next_id.get() + 1);
            self.applied.borrow_mut().push(self.next_id.get());
            if c.live {
                self.live_ids.borrow_mut().push(self.next_id.get());
            }
            Ok(vec![self.next_id.get()])
        }
        fn undo(&self, ids: &[u64]) -> Result<()> {
            let all_live = ids.iter().all(|id| self.live_ids.borrow().contains(id));
            assert!(
                all_live || !self.running.get(),
                "config undone while the game runs"
            );
            self.undone.borrow_mut().extend(ids.iter().rev());
            Ok(())
        }
    }

    fn live(id: &str) -> Candidate {
        Candidate {
            kind: CandidateKind::Tweak { id: id.into() },
            live: true,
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

    #[test]
    fn keeps_what_helps_and_undoes_the_rest() {
        let env = FakeEnv::new(&[
            sample(100.0, 60.0), // baseline 1
            sample(101.0, 61.0), // baseline 2
            sample(110.0, 66.0), // tree quality: kept
            sample(109.0, 65.0), // shadows: within noise of 110/66
            sample(111.0, 66.0), // final check
        ]);
        let s = run(
            &env,
            Mode::Quick,
            &[gfx("tree-quality", "50"), gfx("shadow-quality", "1")],
        );
        assert_eq!(s.outcome, Outcome::Completed, "{:?}", s.error);
        let verdicts: Vec<_> = s.steps.iter().map(|x| x.verdict).collect();
        assert_eq!(verdicts, [Verdict::Kept, Verdict::WithinNoise]);
        // The rejected change (id 2) is undone at the end, the kept one stays.
        assert_eq!(*env.undone.borrow(), [2]);
        assert_eq!(s.result, Some(sample(111.0, 66.0)));
        assert_eq!(s.baseline, Some(sample(100.5, 60.5)));
        // Two restarts for the two changes, one more to undo before the final check.
        assert_eq!((env.closes.get(), env.launches.get()), (3, 3));
        assert_eq!(s.steps[1].before, Some(sample(110.0, 66.0)));
    }

    #[test]
    fn a_final_result_worse_than_the_baseline_undoes_everything() {
        let env = FakeEnv::new(&[
            sample(100.0, 60.0),
            sample(100.0, 60.0),
            sample(110.0, 66.0), // kept
            sample(90.0, 50.0),  // final check: worse than the baseline
        ]);
        let s = run(&env, Mode::Quick, &[gfx("tree-quality", "50")]);
        assert_eq!(s.outcome, Outcome::HardStop);
        assert_eq!(*env.undone.borrow(), [1]);
        assert!(!env.running.get());
    }

    #[test]
    fn stops_at_the_time_box() {
        let mut captures = vec![sample(100.0, 60.0), sample(100.0, 60.0)];
        captures.extend(std::iter::repeat(sample(100.0, 60.0)).take(20));
        let env = FakeEnv::new(&captures);
        let candidates: Vec<_> = (0..20).map(|i| gfx(&format!("s{i}"), "0")).collect();
        let s = run(&env, Mode::Quick, &candidates);
        assert_eq!(s.outcome, Outcome::TimeUp);
        assert!(s.steps.len() < 20);
        // Finished, including undoing every rejected change, inside the box.
        assert!(
            s.ended_at - s.started_at <= Mode::Quick.budget_s() + 60,
            "{}",
            s.ended_at - s.started_at
        );
        assert_eq!(env.undone.borrow().len(), s.steps.len());
    }

    #[test]
    fn already_set_changes_are_skipped_without_a_restart() {
        let mut env = FakeEnv::new(&[sample(100.0, 60.0), sample(100.0, 60.0)]);
        env.already = vec!["graphics:tree-quality".into()];
        let s = run(&env, Mode::Quick, &[gfx("tree-quality", "50")]);
        assert_eq!(s.steps[0].verdict, Verdict::AlreadySet);
        assert_eq!(env.closes.get(), 0);
        assert!(env.applied.borrow().is_empty());
    }

    #[test]
    fn stopping_mid_step_still_undoes_the_change() {
        let mut env = FakeEnv::new(&[sample(100.0, 60.0), sample(100.0, 60.0)]);
        // Wait 1 is the baseline; wait 2 is after the first restart.
        env.cancel_on_wait = Some(2);
        let s = run(
            &env,
            Mode::Quick,
            &[gfx("tree-quality", "50"), gfx("shadow-quality", "1")],
        );
        assert_eq!(s.outcome, Outcome::Stopped);
        assert_eq!(s.steps.len(), 1);
        assert_eq!(s.steps[0].verdict, Verdict::Failed);
        assert_eq!(*env.undone.borrow(), [1]);
        assert!(s.error.is_none());
    }

    #[test]
    fn candidates_only_lower_settings() {
        let now: std::collections::HashMap<String, String> = [
            ("tree-quality", "10"),        // already below Competitive (50): skipped
            ("shadow-quality", "2"),       // 2 -> 1: tried
            ("lod-bias", "0.5"),           // equal: skipped
            ("ambient-occlusion", "True"), // -> False: tried
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let ids: Vec<String> = candidates(&now).iter().map(Candidate::source_id).collect();
        assert_eq!(
            ids,
            [
                "power-plan",
                "game-mode",
                "graphics:shadow-quality",
                "graphics:ambient-occlusion",
                "grass-distance",
                "motion-blur",
                "fullscreen-opt"
            ]
        );
        for id in RESTART_TWEAKS.iter().chain(LIVE_TWEAKS) {
            assert!(crate::tweaks::find(id).is_some(), "{id}");
        }
    }

    #[test]
    fn live_changes_need_no_restart() {
        let env = FakeEnv::new(&[
            sample(100.0, 60.0),
            sample(100.0, 60.0),
            sample(100.5, 60.0),
        ]);
        let s = run(&env, Mode::Quick, &[live("power-plan")]);
        assert_eq!(s.steps[0].verdict, Verdict::WithinNoise);
        // Undone straight away, with the game still running.
        assert_eq!(*env.undone.borrow(), [1]);
        assert_eq!((env.closes.get(), env.launches.get()), (0, 0));
        assert_eq!(s.outcome, Outcome::Completed);
    }
}
