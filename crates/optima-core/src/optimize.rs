//! Auto-optimize: an A/B loop that keeps a change only when it measurably
//! helps on this PC.
//!
//! 1. Three baseline recordings give the reference and the run-to-run noise.
//! 2. Each candidate is applied and recorded. If average FPS or the 1% low
//!    beats the reference by more than the noise, without the other getting
//!    worse by more than the noise, it is recorded once more, and kept only
//!    if the mean of both still does. Anything else is undone.
//! 3. The run is time-boxed, counted from the moment the player is in
//!    position. Before the next step, it checks there is time for that step
//!    and a final check; if not, it finishes.
//! 4. A final check, two recordings, must confirm the gain over the
//!    baseline. If it doesn't, every change of the run is undone.
//!
//! Rust reads client.cfg only at startup and rewrites it on exit, so most
//! candidates need a restart: the run closes the game, makes the change,
//! starts the game again through Steam and waits for the player to rejoin
//! and say they are back in position. Rejoining moves FPS by itself, more
//! than two recordings in a row show, so those candidates have to beat a
//! wider band. Windows-only changes such as the power plan are tested live.
//! Config changes can't be undone while the game runs, so a rejected one is
//! undone at the next restart.
//!
//! The loop talks to the world through [`Env`], so it runs the same against
//! the real game and in tests.

use serde::{Deserialize, Serialize};

use crate::capture::Report;
use crate::graphics::{self, Group};
use crate::history::{self, TargetKind, Write};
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

/// Time a restart is expected to take: close, start, load and get back into
/// position. Once a run has seen a real one, it uses that instead.
pub const RESTART_ESTIMATE_S: u64 = 180;
/// Time for a live step on top of its capture.
pub const LIVE_ESTIMATE_S: u64 = 15;
/// Baseline recordings, and how many times their standard deviation a
/// change has to beat.
pub const BASELINES: usize = 3;
pub const NOISE_SDS: f64 = 2.0;
/// The noise band never drops below these, in percent: recordings that
/// happen to agree closely don't make a 1% gain real.
pub const MIN_NOISE: Noise = Noise {
    avg_pct: 3.0,
    low_pct: 5.0,
};
/// The same after a restart. Rejoining changes the time of day, the players
/// nearby and the exact view, which the baselines can't show.
pub const MIN_NOISE_RESTART: Noise = Noise {
    avg_pct: 5.0,
    low_pct: 8.0,
};
/// How often a recording is retried when Rust was in the background.
const FOCUS_RETRIES: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum CandidateKind {
    /// A tweak from the catalog, by id.
    Tweak { id: String },
    /// A graphics setting, by id, and the value to try.
    Graphics { id: String, value: String },
    /// Several graphics settings of one group, tested together so a quick
    /// run needs one restart for all of them.
    GraphicsGroup { id: Group, items: Vec<GraphicsItem> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphicsItem {
    pub id: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub kind: CandidateKind,
    /// True when the change works while the game runs (Windows settings).
    pub live: bool,
}

impl Candidate {
    /// Every value the candidate writes, with its history id.
    pub fn writes(&self) -> Result<Vec<Write>> {
        let graphics = |id: &str, value: &str| -> Result<Write> {
            let s = graphics::find(id)
                .ok_or_else(|| Error::Invalid(format!("unknown graphics setting: {id}")))?;
            Ok((
                format!("{}{id}", graphics::HISTORY_PREFIX),
                TargetKind::GameConfig,
                s.key.to_string(),
                s.normalize(value)?,
            ))
        };
        match &self.kind {
            CandidateKind::Tweak { id } => {
                let tweak =
                    crate::tweaks::find(id).ok_or_else(|| Error::UnknownTweak(id.clone()))?;
                let (kind, key, value) = history::resolve(&tweak.action)?;
                Ok(vec![(id.clone(), kind, key.to_string(), value.to_string())])
            }
            CandidateKind::Graphics { id, value } => Ok(vec![graphics(id, value)?]),
            CandidateKind::GraphicsGroup { items, .. } => {
                items.iter().map(|i| graphics(&i.id, &i.value)).collect()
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
    fn mean(samples: &[Sample]) -> Sample {
        let n = samples.len().max(1) as f64;
        Sample {
            avg_fps: samples.iter().map(|s| s.avg_fps).sum::<f64>() / n,
            low_1_fps: samples.iter().map(|s| s.low_1_fps).sum::<f64>() / n,
        }
    }
}

/// One recording, ready to be judged.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Recording {
    pub sample: Sample,
    /// The FPS the game was held at, when the recording looks capped.
    pub cap: Option<f64>,
}

impl Recording {
    /// Refuses a recording that measured Rust in the background.
    pub fn from_report(r: &Report) -> Result<Self> {
        if r.mostly_unfocused() {
            return Err(Error::NotFocused);
        }
        Ok(Self {
            sample: Sample::from(r),
            cap: r.fps_cap,
        })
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
    /// [`NOISE_SDS`] standard deviations of the baselines, with a floor.
    pub fn from_baselines(samples: &[Sample]) -> Noise {
        let band = |of: fn(&Sample) -> f64| {
            let n = samples.len() as f64;
            let mean = samples.iter().map(of).sum::<f64>() / n;
            if n < 2.0 || mean <= 0.0 {
                return 0.0;
            }
            let var = samples.iter().map(|s| (of(s) - mean).powi(2)).sum::<f64>() / (n - 1.0);
            NOISE_SDS * var.sqrt() / mean * 100.0
        };
        Noise {
            avg_pct: band(|s| s.avg_fps),
            low_pct: band(|s| s.low_1_fps),
        }
        .at_least(MIN_NOISE)
    }

    pub fn at_least(self, floor: Noise) -> Noise {
        Noise {
            avg_pct: self.avg_pct.max(floor.avg_pct),
            low_pct: self.low_pct.max(floor.low_pct),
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
    /// The kept changes brought FPS up to its limit, so nothing more can be
    /// measured.
    CapReached,
    /// The time box ran out first.
    TimeUp,
    /// The player stopped the run.
    Stopped,
    /// The final check came out worse than the baseline, so everything this
    /// run changed was undone.
    HardStop,
    /// The final check didn't confirm the gain, so everything this run
    /// changed was undone.
    NotConfirmed,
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
    /// The band for changes that need a restart.
    #[serde(default)]
    pub restart_noise: Option<Noise>,
    /// Set when FPS was held at a limit: the reason a run failed to start,
    /// or stopped early.
    #[serde(default)]
    pub fps_cap: Option<f64>,
    /// History ids of rejected changes that could not be undone. They are
    /// still applied; the player can undo them in History.
    #[serde(default)]
    pub not_undone: Vec<u64>,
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
    /// The player is in position and the time box starts to count.
    fn clock_started(&self, started_at: u64, deadline: u64);
    /// Waits until the game runs and the player says they are in position.
    fn wait_in_position(&self) -> Result<()>;
    /// Closes the game and waits until it has exited. With `cleanup` set the
    /// wait goes on even after the player asked to stop, because changes
    /// can only be undone once the game is closed.
    fn close_game(&self, cleanup: bool) -> Result<()>;
    /// Starts the game through Steam.
    fn launch_game(&self) -> Result<()>;
    /// True when the player asked to stop.
    fn stop_requested(&self) -> bool;
    fn capture(&self, seconds: u32) -> Result<Recording>;
    /// Whether every value of the candidate is already in place.
    fn already_set(&self, c: &Candidate) -> Result<bool>;
    /// Applies a candidate and returns the history ids it recorded.
    fn apply(&self, c: &Candidate) -> Result<Vec<u64>>;
    /// The candidate was kept: its changes are no longer on trial.
    fn keep(&self, ids: &[u64]);
    /// Undoes history changes, newest first, and returns the ones that are
    /// still applied.
    fn undo(&self, ids: &[u64]) -> Vec<u64>;
}

/// Runs a whole session. A rejected change is undone at the next restart or
/// at the end, also when the player stops the run; one that can't be undone
/// is reported in [`Summary::not_undone`].
pub fn run(env: &dyn Env, mode: Mode, candidates: &[Candidate]) -> Summary {
    let now = env.now_s();
    let mut run = Run {
        env,
        capture_s: mode.capture_s(),
        restart_s: RESTART_ESTIMATE_S,
        deadline: u64::MAX,
        pending: Vec::new(),
        kept: Vec::new(),
        kept_restart: false,
        s: Summary {
            id: now.to_string(),
            mode,
            started_at: now,
            ended_at: now,
            outcome: Outcome::Completed,
            baseline: None,
            noise: None,
            restart_noise: None,
            fps_cap: None,
            not_undone: Vec::new(),
            result: None,
            steps: Vec::new(),
            error: None,
        },
    };
    match run.baseline(mode) {
        Ok(base) => {
            let reference = run.candidates(base, candidates);
            run.finish(base, reference);
        }
        Err(e) => {
            run.s.outcome = Outcome::Failed;
            run.note(e);
        }
    }
    run.s.not_undone = run.pending;
    run.s.ended_at = env.now_s();
    env.progress(&run.s);
    run.s
}

struct Run<'a> {
    env: &'a dyn Env,
    capture_s: u32,
    /// How long a restart takes, the last one if there was one.
    restart_s: u64,
    deadline: u64,
    /// Rejected changes that are still applied.
    pending: Vec<u64>,
    kept: Vec<u64>,
    /// Whether a kept change needed a restart.
    kept_restart: bool,
    s: Summary,
}

impl Run<'_> {
    /// Records why the run ended early.
    fn note(&mut self, e: Error) {
        match e {
            Error::Cancelled => self.s.outcome = Outcome::Stopped,
            Error::FpsCapped(fps) => self.s.fps_cap = Some(fps),
            e => self.s.error = Some(e.to_string()),
        }
    }

    fn baseline(&mut self, mode: Mode) -> Result<Sample> {
        self.env.prompt(Prompt::GetInPosition, None);
        self.env.wait_in_position()?;
        // Starting Rust and joining a server doesn't use up the time box.
        self.s.started_at = self.env.now_s();
        self.deadline = self.s.started_at + mode.budget_s();
        self.env.clock_started(self.s.started_at, self.deadline);
        let mut samples = Vec::new();
        for _ in 0..BASELINES {
            let r = self.record(None)?;
            if let Some(cap) = r.cap {
                return Err(Error::FpsCapped(cap));
            }
            samples.push(r.sample);
        }
        let base = Sample::mean(&samples);
        let noise = Noise::from_baselines(&samples);
        self.s.baseline = Some(base);
        self.s.noise = Some(noise);
        self.s.restart_noise = Some(noise.at_least(MIN_NOISE_RESTART));
        self.env.progress(&self.s);
        Ok(base)
    }

    /// The noise band for a change, by whether it needed a restart.
    fn noise(&self, restart: bool) -> Noise {
        let noise = if restart {
            self.s.restart_noise
        } else {
            self.s.noise
        };
        noise.unwrap_or(MIN_NOISE_RESTART)
    }

    /// Records once. If Rust was in the background, asks the player to get
    /// back in position and tries again.
    fn record(&self, c: Option<&Candidate>) -> Result<Recording> {
        let mut retries = 0;
        loop {
            self.env.prompt(Prompt::Recording, c);
            match self.env.capture(self.capture_s) {
                Err(Error::NotFocused) if retries < FOCUS_RETRIES => {
                    retries += 1;
                    self.env.prompt(Prompt::BackInPosition, c);
                    self.env.wait_in_position()?;
                }
                r => return r,
            }
        }
    }

    /// Tries the candidates and returns the last reference.
    fn candidates(&mut self, base: Sample, candidates: &[Candidate]) -> Sample {
        let mut reference = base;
        for c in candidates {
            if self.env.stop_requested() {
                self.s.outcome = Outcome::Stopped;
                break;
            }
            match self.env.already_set(c) {
                Ok(false) => {}
                Ok(true) => {
                    self.step(c, Verdict::AlreadySet, None, None, vec![], None);
                    continue;
                }
                Err(e) => {
                    self.step(c, Verdict::Failed, None, None, vec![], Some(e.to_string()));
                    continue;
                }
            }
            if !self.has_time_for(c) {
                self.s.outcome = Outcome::TimeUp;
                break;
            }

            // The ids of what this step applied outlive an error, so a
            // failure after the apply still gets undone.
            let mut ids: Vec<u64> = Vec::new();
            let result = self.try_candidate(c, reference, &mut ids);
            let (verdict, after, cap, error) = match result {
                Ok((verdict, after, cap)) => (verdict, Some(after), cap, None),
                Err(e) => (Verdict::Failed, None, None, Some(e)),
            };
            let before = reference;
            if verdict == Verdict::Kept {
                self.env.keep(&ids);
                self.kept.extend(&ids);
                self.kept_restart |= !c.live;
                reference = after.unwrap_or(reference);
            } else {
                self.pending.extend(&ids);
                if c.live {
                    self.pending = self.env.undo(&self.pending);
                }
            }
            let cancelled = matches!(error, Some(Error::Cancelled));
            let text = error.filter(|_| !cancelled).map(|e| e.to_string());
            self.step(c, verdict, Some(before), after, ids, text);
            if cancelled {
                self.s.outcome = Outcome::Stopped;
                break;
            }
            if let (Verdict::Kept, Some(fps)) = (verdict, cap) {
                self.s.outcome = Outcome::CapReached;
                self.s.fps_cap = Some(fps);
                break;
            }
        }
        reference
    }

    /// Whether this step and the final check still fit in the time box.
    fn has_time_for(&self, c: &Candidate) -> bool {
        // A change that looks good is recorded twice, and so is the end.
        let recordings = 2 * u64::from(self.capture_s);
        let overhead = |restart| {
            if restart {
                self.restart_s
            } else {
                LIVE_ESTIMATE_S
            }
        };
        let step = overhead(!c.live) + recordings;
        let last = overhead(!c.live || !self.pending.is_empty()) + recordings;
        self.env.now_s() + step + last <= self.deadline
    }

    fn try_candidate(
        &mut self,
        c: &Candidate,
        reference: Sample,
        ids: &mut Vec<u64>,
    ) -> Result<(Verdict, Sample, Option<f64>)> {
        let begun = self.env.now_s();
        if !c.live {
            self.stop_game(Some(c), false)?;
            self.undo_pending(Some(c))?;
        }
        self.env.prompt(Prompt::Working, Some(c));
        *ids = self.env.apply(c)?;
        if !c.live {
            self.start_game(Some(c))?;
            self.restart_s = self.env.now_s() - begun;
        }
        let noise = self.noise(!c.live);
        let first = self.record(Some(c))?;
        let verdict = judge(reference, first.sample, noise);
        if verdict != Verdict::Kept {
            return Ok((verdict, first.sample, None));
        }
        // It looks better: make sure before keeping it.
        let second = self.record(Some(c))?;
        let mean = Sample::mean(&[first.sample, second.sample]);
        Ok((
            judge(reference, mean, noise),
            mean,
            first.cap.and(second.cap),
        ))
    }

    /// Undoes what is still waiting, then checks the result.
    fn finish(&mut self, base: Sample, reference: Sample) {
        let checked = self.final_check(base);
        self.s.result = Some(match checked {
            Ok(Some(sample)) => sample,
            Ok(None) => reference,
            Err(e) => {
                self.s.outcome = Outcome::Stopped;
                self.note(e);
                reference
            }
        });
    }

    fn final_check(&mut self, base: Sample) -> Result<Option<Sample>> {
        let stopped = self.s.outcome == Outcome::Stopped;
        if !self.pending.is_empty() {
            self.stop_game(None, true)?;
            self.undo_pending(None)?;
        }
        if stopped || self.kept.is_empty() {
            return Ok(None);
        }
        if !self.env.game_running() {
            self.start_game(None)?;
        }
        let samples = [self.record(None)?.sample, self.record(None)?.sample];
        let result = Sample::mean(&samples);
        let verdict = judge(base, result, self.noise(self.kept_restart));
        if verdict != Verdict::Kept {
            self.s.outcome = if verdict == Verdict::Worse {
                Outcome::HardStop
            } else {
                Outcome::NotConfirmed
            };
            self.pending = std::mem::take(&mut self.kept);
            // The result is known; only the undo can still go wrong.
            let undone = if self.kept_restart {
                self.stop_game(None, true)
            } else {
                Ok(())
            }
            .and_then(|_| self.undo_pending(None));
            if let Err(e) = undone {
                self.s.error = Some(e.to_string());
            }
        }
        Ok(Some(result))
    }

    fn undo_pending(&mut self, c: Option<&Candidate>) -> Result<()> {
        if self.pending.is_empty() {
            return Ok(());
        }
        self.env.prompt(Prompt::Working, c);
        self.pending = self.env.undo(&self.pending);
        if self.pending.is_empty() {
            Ok(())
        } else {
            Err(Error::Invalid(
                "a rejected change could not be undone".into(),
            ))
        }
    }

    /// Closes the game if it runs.
    fn stop_game(&self, c: Option<&Candidate>, cleanup: bool) -> Result<()> {
        if self.env.game_running() {
            self.env.prompt(Prompt::Closing, c);
            self.env.close_game(cleanup)?;
        }
        Ok(())
    }

    /// Starts the game and waits for the player to be back in position.
    fn start_game(&self, c: Option<&Candidate>) -> Result<()> {
        self.env.prompt(Prompt::Launching, c);
        self.env.launch_game()?;
        self.env.prompt(Prompt::BackInPosition, c);
        self.env.wait_in_position()
    }

    fn step(
        &mut self,
        c: &Candidate,
        verdict: Verdict,
        before: Option<Sample>,
        after: Option<Sample>,
        change_ids: Vec<u64>,
        error: Option<String>,
    ) {
        self.s.steps.push(Step {
            candidate: c.clone(),
            verdict,
            before,
            after,
            change_ids,
            error,
        });
        self.env.progress(&self.s);
    }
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

/// Groups in the order a quick run tries them, biggest expected gain first.
const GROUP_ORDER: &[Group] = &[
    Group::Shadows,
    Group::Foliage,
    Group::Distance,
    Group::Water,
    Group::Effects,
];

/// The candidates for this PC, in the order they are tried: live Windows
/// changes first (cheap to test), then graphics settings, then the other
/// restart tweaks. A graphics setting is only tried when its Competitive
/// value is cheaper than what the player has now (`graphics_now`, by setting
/// id); a missing one is skipped. A quick run has time for a few restarts,
/// so it tests graphics settings a group at a time; a deep run tests them
/// one by one.
pub fn candidates(
    graphics_now: &std::collections::HashMap<String, String>,
    mode: Mode,
) -> Vec<Candidate> {
    let tweak = |id: &str, live| Candidate {
        kind: CandidateKind::Tweak { id: id.to_string() },
        live,
    };
    let mut cheaper: Vec<(Group, GraphicsItem)> = Vec::new();
    for id in GRAPHICS_ORDER {
        let (Some(setting), Some(now)) = (graphics::find(id), graphics_now.get(*id)) else {
            continue;
        };
        let target = setting.preset_value(graphics::Preset::Competitive);
        let is_cheaper = match (now.trim().parse::<f64>(), target.parse::<f64>()) {
            (Ok(n), Ok(t)) => t < n,
            _ => !now.trim().eq_ignore_ascii_case(target),
        };
        if is_cheaper {
            cheaper.push((
                setting.group,
                GraphicsItem {
                    id: id.to_string(),
                    value: target.to_string(),
                },
            ));
        }
    }

    let mut out: Vec<Candidate> = LIVE_TWEAKS.iter().map(|id| tweak(id, true)).collect();
    let restart = |kind| Candidate { kind, live: false };
    match mode {
        Mode::Quick => {
            for group in GROUP_ORDER {
                let items: Vec<GraphicsItem> = cheaper
                    .iter()
                    .filter(|(g, _)| g == group)
                    .map(|(_, i)| i.clone())
                    .collect();
                if !items.is_empty() {
                    out.push(restart(CandidateKind::GraphicsGroup { id: *group, items }));
                }
            }
        }
        Mode::Deep => out.extend(cheaper.into_iter().map(|(_, i)| {
            restart(CandidateKind::Graphics {
                id: i.id,
                value: i.value,
            })
        })),
    }
    out.extend(RESTART_TWEAKS.iter().map(|id| tweak(id, false)));
    out
}

#[cfg(test)]
mod tests {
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
        let n = Noise::from_baselines(&[
            sample(100.0, 60.0),
            sample(105.0, 60.0),
            sample(110.0, 60.0),
        ]);
        // Standard deviation 5 around 105, doubled.
        assert!((n.avg_pct - 9.52).abs() < 0.01);
        assert_eq!(n.low_pct, MIN_NOISE.low_pct);
        assert_eq!(
            n.at_least(MIN_NOISE_RESTART).low_pct,
            MIN_NOISE_RESTART.low_pct
        );
    }

    fn now(pairs: &[(&str, &str)]) -> std::collections::HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn candidates_only_lower_settings() {
        let now = now(&[
            ("tree-quality", "10"),        // already below Competitive (50): skipped
            ("shadow-quality", "2"),       // 2 -> 1: tried
            ("lod-bias", "0.5"),           // equal: skipped
            ("ambient-occlusion", "True"), // -> False: tried
            ("water-quality", "2"),        // -> 0: tried
        ]);
        let ids = |mode| -> Vec<Vec<String>> {
            candidates(&now, mode)
                .iter()
                .map(|c| c.writes().unwrap().into_iter().map(|w| w.0).collect())
                .collect()
        };
        assert_eq!(
            ids(Mode::Deep),
            [
                vec!["power-plan"],
                vec!["game-mode"],
                vec!["graphics:shadow-quality"],
                vec!["graphics:ambient-occlusion"],
                vec!["graphics:water-quality"],
                vec!["grass-distance"],
                vec!["motion-blur"],
                vec!["fullscreen-opt"],
            ]
        );
        // A quick run tests both shadow settings with one restart.
        assert_eq!(
            ids(Mode::Quick)[2..4],
            [
                vec!["graphics:shadow-quality", "graphics:ambient-occlusion"],
                vec!["graphics:water-quality"],
            ]
        );
    }

    /// Changes that do nothing must rarely be kept, also when rejoining the
    /// server moves FPS by itself, and a real gain must still be found.
    #[test]
    fn useless_changes_rarely_survive_and_real_ones_do() {
        let mut state = 42u64;
        let mut uniform = move || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((state >> 11) as f64 + 0.5) / (1u64 << 53) as f64
        };
        let mut normal =
            move || (-2.0 * uniform().ln()).sqrt() * (std::f64::consts::TAU * uniform()).cos();
        // 1% / 2% between recordings, 2% / 3% more between sessions.
        let mut session = |gain: f64, n: usize| -> Vec<Sample> {
            let (sa, sl) = (2.0 * normal(), 3.0 * normal());
            (0..n)
                .map(|_| {
                    sample(
                        100.0 * (1.0 + (gain + sa + normal()) / 100.0),
                        60.0 * (1.0 + (gain + sl + 2.0 * normal()) / 100.0),
                    )
                })
                .collect()
        };
        let mut survives = |gain: f64, tries: usize| {
            let runs = 2000;
            let mut survived = 0;
            for _ in 0..runs {
                let b = session(0.0, BASELINES);
                let base = Sample::mean(&b);
                let noise = Noise::from_baselines(&b).at_least(MIN_NOISE_RESTART);
                let (mut reference, mut level) = (base, 0.0);
                for _ in 0..tries {
                    let r = session(level + gain, 2);
                    let mean = Sample::mean(&r);
                    if judge(reference, r[0], noise) == Verdict::Kept
                        && judge(reference, mean, noise) == Verdict::Kept
                    {
                        reference = mean;
                        level += gain;
                    }
                }
                let end = Sample::mean(&session(level, 2));
                if reference != base && judge(base, end, noise) == Verdict::Kept {
                    survived += 1;
                }
            }
            f64::from(survived) / f64::from(runs)
        };
        let false_gain = survives(0.0, 8);
        let real_gain = survives(8.0, 1);
        assert!(false_gain < 0.10, "{false_gain}");
        assert!(real_gain > 0.75, "{real_gain}");
    }
}
