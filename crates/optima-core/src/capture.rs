//! Benchmark captures with Intel PresentMon (MIT), run as a separate
//! program. PresentMon reads frame timing from Windows' own event tracing,
//! so nothing hooks into the game.
//!
//! Flow: run PresentMon for N seconds against the game process, parse its
//! CSV, turn it into a [`Report`] and save it as JSON.

use std::net::{Shutdown, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::bench::{frame_stats, FrameStats};
use crate::config_file::ConfigFile;
use crate::game::{self, CLIENT_PROCESS};
use crate::recorder;
use crate::{Error, Result};

/// A frame counts as GPU-bound when the GPU was busy for at least this
/// share of the frame time; otherwise the CPU side held it up.
pub const GPU_BOUND_SHARE: f64 = 0.85;
/// Frame-time points kept in a report for the chart.
pub const CHART_POINTS: usize = 600;
/// A run counts as capped when at least this share of frames waited (neither
/// CPU nor GPU busy), or when this share of frame times sits within
/// [`CAP_TOLERANCE`] of the median while the GPU is mostly idle.
pub const CAP_SHARE: f64 = 0.5;
pub const STEADY_SHARE: f64 = 0.8;
pub const CAP_TOLERANCE: f64 = 0.03;

/// Frame times and GPU busy times of the busiest swap chain in a capture.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Capture {
    pub frame_times_ms: Vec<f64>,
    /// Same length as `frame_times_ms` when the column exists.
    pub gpu_busy_ms: Option<Vec<f64>>,
    /// Same length as `frame_times_ms` when the column exists (PresentMon 2).
    pub cpu_busy_ms: Option<Vec<f64>>,
    /// When each frame started on the CPU, as the system performance
    /// counter in milliseconds (`--qpc_time_ms`), so frames can be matched
    /// with moments the game was in the background.
    pub qpc_ms: Option<Vec<f64>>,
}

impl Capture {
    /// Drops frames whose start time falls in any of `spans` (performance
    /// counter milliseconds, inclusive). Returns how many were dropped.
    /// Does nothing without frame start times.
    pub fn drop_frames_in(&mut self, spans: &[(f64, f64)]) -> usize {
        self.retain_frames(|t| !spans.iter().any(|(a, b)| t >= *a && t <= *b))
    }

    /// Keeps the frames whose start time passes `keep`, dropping the rest.
    /// Returns how many were dropped. Does nothing without start times.
    pub fn retain_frames(&mut self, keep: impl Fn(f64) -> bool) -> usize {
        let Some(times) = &self.qpc_ms else {
            return 0;
        };
        let keep: Vec<bool> = times.iter().map(|t| keep(*t)).collect();
        let dropped = keep.iter().filter(|k| !**k).count();
        if dropped == 0 {
            return 0;
        }
        let filter = |v: &mut Vec<f64>| {
            let mut i = 0;
            v.retain(|_| {
                i += 1;
                keep[i - 1]
            });
        };
        filter(&mut self.frame_times_ms);
        for series in [
            &mut self.gpu_busy_ms,
            &mut self.cpu_busy_ms,
            &mut self.qpc_ms,
        ]
        .into_iter()
        .flatten()
        {
            filter(series);
        }
        dropped
    }
}

/// Parses PresentMon CSV output, keeping only frames of `process`.
/// Columns are found by name, so 1.x, 2.x and current layouts all work.
pub fn parse_csv(text: &str, process: &str) -> Result<Capture> {
    parse_csv_between(text, process, None)
}

/// [`parse_csv`], keeping only frames that started between two performance
/// counter times. The time filter comes before the busiest swap chain is
/// picked: the game gets a new swap chain each time it starts, and one from
/// before a restart must not win over the one being recorded.
fn parse_csv_between(text: &str, process: &str, span: Option<(f64, f64)>) -> Result<Capture> {
    // PresentMon 2 writes a UTF-8 byte order mark before the header.
    let text = text.trim_start_matches('\u{feff}');
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header: Vec<&str> = lines
        .next()
        .ok_or_else(|| Error::Invalid("empty PresentMon output".into()))?
        .split(',')
        .map(str::trim)
        .collect();
    let col = |names: &[&str]| {
        names
            .iter()
            .find_map(|n| header.iter().position(|h| h.eq_ignore_ascii_case(n)))
    };
    let app = col(&["Application"])
        .ok_or_else(|| Error::Invalid("PresentMon output has no Application column".into()))?;
    let swap = col(&["SwapChainAddress"]);
    let frame = col(&["MsBetweenPresents", "MsBetweenAppStart", "FrameTime"])
        .ok_or_else(|| Error::Invalid("PresentMon output has no frame time column".into()))?;
    let gpu = col(&["MsGPUBusy", "GPUBusy"]);
    let cpu = col(&["MsCPUBusy", "CPUBusy"]);
    let qpc = col(&["CPUStartQPCTimeInMs"]);
    let pid = col(&["ProcessID"]);

    // Group by process and swap chain and keep the one with the most frames:
    // launchers and overlays can present from the same process.
    let mut chains: Vec<((String, String), Capture, [bool; 3])> = Vec::new();
    for line in lines {
        let f: Vec<&str> = line.split(',').map(str::trim).collect();
        if !f.get(app).is_some_and(|a| a.eq_ignore_ascii_case(process)) {
            continue;
        }
        if let Some((from, to)) = span {
            let start = qpc.and_then(|i| f.get(i)).and_then(|v| v.parse().ok());
            if !start.is_some_and(|t: f64| t >= from && t <= to) {
                continue;
            }
        }
        let Some(ft) = f
            .get(frame)
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| *v > 0.0)
        else {
            continue;
        };
        let text = |col: Option<usize>| col.and_then(|i| f.get(i)).unwrap_or(&"").to_string();
        let key = (text(pid), text(swap));
        let idx = match chains.iter().position(|(k, ..)| *k == key) {
            Some(i) => i,
            None => {
                let has = [gpu.is_some(), cpu.is_some(), qpc.is_some()];
                chains.push((key, Capture::default(), has));
                chains.len() - 1
            }
        };
        let (_, cap, [has_gpu, has_cpu, has_qpc]) = &mut chains[idx];
        cap.frame_times_ms.push(ft);
        let value = |col: Option<usize>| {
            col.and_then(|i| f.get(i))
                .and_then(|v| v.parse::<f64>().ok())
        };
        // A missing value breaks the pairing, so drop that column for this chain.
        push_or_drop(&mut cap.gpu_busy_ms, has_gpu, value(gpu));
        push_or_drop(&mut cap.cpu_busy_ms, has_cpu, value(cpu));
        push_or_drop(&mut cap.qpc_ms, has_qpc, value(qpc));
    }
    chains
        .into_iter()
        .max_by_key(|(_, c, ..)| c.frame_times_ms.len())
        .map(|(_, c, [has_gpu, has_cpu, has_qpc])| Capture {
            gpu_busy_ms: if has_gpu { c.gpu_busy_ms } else { None },
            cpu_busy_ms: if has_cpu { c.cpu_busy_ms } else { None },
            qpc_ms: if has_qpc { c.qpc_ms } else { None },
            ..c
        })
        .filter(|c| !c.frame_times_ms.is_empty())
        .ok_or_else(|| {
            Error::Invalid(format!(
                "no frames from {process} were captured; is the game in focus and rendering?"
            ))
        })
}

fn push_or_drop(series: &mut Option<Vec<f64>>, keep: &mut bool, v: Option<f64>) {
    match v {
        Some(v) if *keep => series.get_or_insert_with(Vec::new).push(v),
        _ => {
            *keep = false;
            *series = None;
        }
    }
}

/// What held each frame back, as percentages of frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    pub cpu: f64,
    pub gpu: f64,
    /// Neither side was busy: an FPS cap, V-Sync or background throttling.
    /// Only known when the capture has CPU busy times.
    pub waiting: f64,
}

/// Splits frames into GPU-bound (GPU busy for most of the frame), waiting
/// (neither CPU nor GPU busy for most of it) and CPU-bound (the rest).
pub fn limits(c: &Capture) -> Option<Limits> {
    let gpu = c.gpu_busy_ms.as_ref()?;
    let (mut n_cpu, mut n_gpu, mut n_wait) = (0usize, 0usize, 0usize);
    for (i, (ft, g)) in c.frame_times_ms.iter().zip(gpu).enumerate() {
        let busy = ft * GPU_BOUND_SHARE;
        if *g >= busy {
            n_gpu += 1;
        } else if c.cpu_busy_ms.as_ref().is_some_and(|cpu| cpu[i] < busy) {
            n_wait += 1;
        } else {
            n_cpu += 1;
        }
    }
    let pct = |n: usize| (n as f64 / c.frame_times_ms.len() as f64 * 1000.0).round() / 10.0;
    Some(Limits {
        cpu: pct(n_cpu),
        gpu: pct(n_gpu),
        waiting: pct(n_wait),
    })
}

/// Share of frames, in percent, where the CPU side was the limit.
pub fn cpu_bound_percent(c: &Capture) -> Option<f64> {
    limits(c).map(|l| l.cpu)
}

/// Frame rates games and displays commonly cap at, including Rust's own
/// 30 FPS limit for a game in the background.
pub const COMMON_CAPS: &[f64] = &[30.0, 60.0, 75.0, 90.0, 120.0, 144.0, 165.0, 240.0];
/// How close the held FPS must be to a known cap to count as that cap.
pub const KNOWN_CAP_TOLERANCE: f64 = 0.02;
/// Limiters jitter (Rust's by about ±1 ms at 60 FPS), so for a known cap
/// frames only need to land within this share of the cap's frame time.
pub const KNOWN_CAP_SPREAD: f64 = 0.10;

/// Caps a run may be held at: [`COMMON_CAPS`], every `fps.*limit*` value in
/// the game's config, and the display refresh rate (and half of it, for
/// V-Sync that misses every other refresh).
pub fn known_caps(cfg: Option<&ConfigFile>, display_hz: Option<u32>) -> Vec<f64> {
    let mut caps = COMMON_CAPS.to_vec();
    if let Some(cfg) = cfg {
        caps.extend(
            cfg.entries()
                .filter(|(k, _)| {
                    let k = k.to_ascii_lowercase();
                    k.starts_with("fps.") && k.contains("limit")
                })
                .filter_map(|(_, v)| v.parse::<f64>().ok())
                .filter(|v| *v > 0.0),
        );
    }
    if let Some(hz) = display_hz.filter(|hz| *hz > 0) {
        caps.push(f64::from(hz));
        caps.push(f64::from(hz) / 2.0);
    }
    caps
}

/// The FPS a run was held at, when it looks capped. A capped run says
/// nothing about CPU vs GPU. Either most frames waited with CPU and GPU
/// idle, or frame times sit flat while the GPU is mostly idle and either
/// the flat rate matches one of `known_caps` or there are no CPU busy times.
/// The known-cap check matters because some limiters, Rust's included,
/// sleep inside the frame, which PresentMon counts as CPU busy time.
pub fn detect_cap(c: &Capture, known_caps: &[f64]) -> Option<f64> {
    let l = limits(c);
    let mut sorted = c.frame_times_ms.clone();
    sorted.sort_by(f64::total_cmp);
    let median = *sorted.get(sorted.len() / 2)?;
    let near: Vec<f64> = c
        .frame_times_ms
        .iter()
        .copied()
        .filter(|ft| (ft - median).abs() <= median * CAP_TOLERANCE)
        .collect();
    let steady = near.len() as f64 / c.frame_times_ms.len() as f64;
    let waited = l.is_some_and(|l| l.waiting >= CAP_SHARE * 100.0);
    // The mean of the frames around the median is the steadiest estimate.
    let held_ms = if near.is_empty() {
        median
    } else {
        near.iter().sum::<f64>() / near.len() as f64
    };
    let held_fps = 1000.0 / held_ms;
    let matches_known = known_caps
        .iter()
        .any(|cap| (held_fps - cap).abs() <= cap * KNOWN_CAP_TOLERANCE);
    let gpu_idle = l.map_or(true, |l| l.gpu < CAP_SHARE * 100.0);
    let flat_and_idle =
        steady >= STEADY_SHARE && (c.cpu_busy_ms.is_none() || matches_known) && gpu_idle;
    if waited || flat_and_idle {
        return Some(held_fps.round());
    }
    // A jittery limiter: the average sits on a known cap and nearly all
    // frames are near its frame time, even if few are within 3% of each other.
    let n = c.frame_times_ms.len() as f64;
    let avg_fps = 1000.0 * n / c.frame_times_ms.iter().sum::<f64>();
    let jittery = known_caps.iter().find(|cap| {
        let cap_ms = 1000.0 / **cap;
        let near_cap = c
            .frame_times_ms
            .iter()
            .filter(|ft| (**ft - cap_ms).abs() <= cap_ms * KNOWN_CAP_SPREAD)
            .count() as f64;
        (avg_fps - **cap).abs() <= **cap * KNOWN_CAP_TOLERANCE && near_cap / n >= STEADY_SHARE
    });
    jittery.filter(|_| gpu_idle).map(|cap| cap.round())
}

/// Shrinks a series to at most `n` points, keeping the slowest frame of each
/// bucket so stutters stay visible on the chart.
pub fn downsample_max(values: &[f64], n: usize) -> Vec<f32> {
    if values.len() <= n || n == 0 {
        return values.iter().map(|v| *v as f32).collect();
    }
    let size = values.len().div_ceil(n);
    values
        .chunks(size)
        .map(|c| c.iter().copied().fold(0.0f64, f64::max) as f32)
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub id: String,
    /// Unix time in seconds.
    pub started_at: u64,
    pub duration_s: u32,
    pub frames: usize,
    pub avg_fps: f64,
    pub low_1_fps: f64,
    pub low_01_fps: f64,
    pub stutters: usize,
    pub cpu_bound_percent: Option<f64>,
    #[serde(default)]
    pub gpu_bound_percent: Option<f64>,
    /// Frames where neither CPU nor GPU was busy (cap, V-Sync, throttling).
    #[serde(default)]
    pub waiting_percent: Option<f64>,
    /// Set when the run looks held at a fixed FPS; the CPU vs GPU split
    /// is not meaningful then.
    #[serde(default)]
    pub fps_cap: Option<f64>,
    /// Seconds the game was not the foreground window while recording.
    /// `None` when not measured.
    #[serde(default)]
    pub unfocused_s: Option<u32>,
    /// Frames left out of the stats because the game was in the background
    /// when they were drawn (admin prompt, Alt+Tab).
    #[serde(default)]
    pub excluded_frames: usize,
    /// Frame times for the chart, downsampled.
    pub frame_times_ms: Vec<f32>,
}

impl Report {
    /// The game was in the background for half the recording or more, so it
    /// measured the background limiter, not the PC. Same rule as
    /// `mostlyUnfocused` in src/lib/benchmarks.ts.
    pub fn mostly_unfocused(&self) -> bool {
        self.unfocused_s
            .is_some_and(|s| s.saturating_mul(2) >= self.duration_s)
    }
}

impl Report {
    pub fn from_capture(
        c: &Capture,
        started_at: u64,
        duration_s: u32,
        known_caps: &[f64],
    ) -> Result<Self> {
        let FrameStats {
            frames,
            avg_fps,
            low_1_fps,
            low_01_fps,
            stutters,
        } = frame_stats(&c.frame_times_ms)
            .ok_or_else(|| Error::Invalid("no valid frames".into()))?;
        let r1 = |v: f64| (v * 10.0).round() / 10.0;
        let limits = limits(c);
        Ok(Self {
            id: started_at.to_string(),
            started_at,
            duration_s,
            frames,
            avg_fps: r1(avg_fps),
            low_1_fps: r1(low_1_fps),
            low_01_fps: r1(low_01_fps),
            stutters,
            cpu_bound_percent: limits.map(|l| l.cpu),
            gpu_bound_percent: limits.map(|l| l.gpu),
            waiting_percent: limits
                .filter(|_| c.cpu_busy_ms.is_some())
                .map(|l| l.waiting),
            fps_cap: detect_cap(c, known_caps),
            unfocused_s: None,
            excluded_frames: 0,
            frame_times_ms: downsample_max(&c.frame_times_ms, CHART_POINTS),
        })
    }
}

/// Saved reports, one JSON file each, in `<data>/benchmarks`.
pub struct ReportStore {
    pub dir: PathBuf,
}

impl ReportStore {
    pub fn save(&self, r: &Report) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        std::fs::write(
            self.dir.join(format!("{}.json", r.id)),
            serde_json::to_string(r)?,
        )?;
        Ok(())
    }

    /// Newest first. Unreadable files are skipped.
    pub fn list(&self) -> Result<Vec<Report>> {
        let mut out: Vec<Report> = match std::fs::read_dir(&self.dir) {
            Ok(rd) => rd
                .filter_map(|e| e.ok())
                .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
                .filter_map(|e| std::fs::read_to_string(e.path()).ok())
                .filter_map(|t| serde_json::from_str(&t).ok())
                .collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        out.sort_by_key(|r| std::cmp::Reverse(r.started_at));
        Ok(out)
    }
}

/// Arguments for a timed capture of the game. `--restart_as_admin` makes
/// PresentMon ask Windows for elevation (one UAC prompt) when it needs it;
/// it waits for the elevated copy and returns its exit code.
pub fn presentmon_args(seconds: u32, csv: &Path) -> Vec<String> {
    [
        "--process_name",
        CLIENT_PROCESS,
        "--output_file",
        &csv.display().to_string(),
        "--timed",
        &seconds.to_string(),
        "--terminate_after_timed",
        "--session_name",
        "RustOptima",
        "--stop_existing_session",
        "--no_console_stats",
        "--qpc_time_ms",
        "--restart_as_admin",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// Arguments for a live recording by the already elevated [`recorder`], which
/// reads the CSV from PresentMon's output as it is written.
pub(crate) fn live_args(seconds: u32) -> Vec<String> {
    [
        "--process_name",
        CLIENT_PROCESS,
        "--output_stdout",
        "--timed",
        &seconds.to_string(),
        "--terminate_after_timed",
        "--session_name",
        "RustOptima",
        "--stop_existing_session",
        "--no_console_stats",
        "--qpc_time_ms",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// Runs one capture and returns the report. `known_caps` comes from
/// [`known_caps`]. Blocks for `seconds` plus
/// start-up time, so call it off the UI thread.
pub fn run(presentmon: &Path, seconds: u32, work_dir: &Path, known_caps: &[f64]) -> Result<Report> {
    if !presentmon.is_file() {
        return Err(Error::Invalid(format!(
            "PresentMon was not found at {}",
            presentmon.display()
        )));
    }
    std::fs::create_dir_all(work_dir)?;
    let started_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let csv = work_dir.join(format!("capture-{started_at}.csv"));
    let mut child = std::process::Command::new(presentmon)
        .args(presentmon_args(seconds, &csv))
        .spawn()?;

    // While PresentMon records (its CSV exists), check twice a second that
    // the game is the foreground window: Rust and Windows throttle a game in
    // the background, which skews the numbers. Moments in the background are
    // noted on the performance counter clock PresentMon uses.
    let (mut samples, mut unfocused_at) = (0u32, Vec::<f64>::new());
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        std::thread::sleep(FOCUS_POLL);
        if csv.exists() {
            if let Some(focused) = game::game_has_focus() {
                samples += 1;
                if !focused {
                    unfocused_at.push(game::qpc_ms().unwrap_or(f64::NAN));
                }
            }
        }
    };

    let text = std::fs::read_to_string(&csv).map_err(|_| {
        Error::Invalid(format!(
            "PresentMon finished with {status} and wrote no data; was the admin prompt declined?"
        ))
    })?;
    // Keep the CSV when it can't be read, so the problem can be looked at.
    let mut capture = parse_csv(&text, CLIENT_PROCESS)
        .map_err(|e| Error::Invalid(format!("{e} (raw capture kept at {})", csv.display())))?;
    let _ = std::fs::remove_file(&csv);
    let excluded = exclude_background_frames(&mut capture, &unfocused_at);
    let mut report = Report::from_capture(&capture, started_at, seconds, known_caps)?;
    report.excluded_frames = excluded;
    if samples > 0 {
        let poll_s = FOCUS_POLL.as_secs_f64();
        report.unfocused_s = Some((unfocused_at.len() as f64 * poll_s).round() as u32);
    }
    Ok(report)
}

/// Keep at least this many frames after leaving out background ones;
/// otherwise the whole run stays in and is flagged as mostly unfocused.
pub const MIN_FOCUSED_FRAMES: usize = 300;

/// Leaves out frames drawn while the game was in the background: each
/// sample at `t` (performance counter ms) covers the poll interval before it,
/// plus a margin either side for the frames around the switch.
pub fn exclude_background_frames(capture: &mut Capture, unfocused_at: &[f64]) -> usize {
    let poll = FOCUS_POLL.as_secs_f64() * 1000.0;
    let margin = 500.0;
    let spans: Vec<(f64, f64)> = unfocused_at
        .iter()
        .filter(|t| t.is_finite())
        .map(|t| (t - poll - margin, t + margin))
        .collect();
    if spans.is_empty() {
        return 0;
    }
    let mut trial = capture.clone();
    let dropped = trial.drop_frames_in(&spans);
    if dropped > 0 && trial.frame_times_ms.len() >= MIN_FOCUSED_FRAMES {
        *capture = trial;
        dropped
    } else {
        0
    }
}

const FOCUS_POLL: std::time::Duration = std::time::Duration::from_millis(500);

/// One PresentMon process for a whole auto-optimize run, so the admin
/// prompt appears once, at the start, instead of before every capture.
/// PresentMon runs under the elevated [`recorder`], which sends each frame
/// here as it is drawn. Frames carry performance-counter times, and each
/// [`LiveSession::record`] cuts its window out of them. PresentMon follows the
/// game by name, so it keeps recording across restarts.
///
/// Dropping the session ends PresentMon.
pub struct LiveSession {
    stream: TcpStream,
    feed: Arc<Feed>,
}

/// What the recorder has sent so far.
#[derive(Default)]
struct Feed {
    state: Mutex<FeedState>,
    changed: Condvar,
}

#[derive(Default)]
struct FeedState {
    ready: bool,
    /// Why the recorder stopped, once it has.
    ended: Option<String>,
    /// The CSV header. PresentMon writes it once, with the first frame.
    header: String,
    /// Frame lines, kept only while a recording runs.
    recording: bool,
    frames: String,
}

/// How long the recorder may take from its start until PresentMon records.
const READY_TIMEOUT: Duration = Duration::from_secs(20);
/// How long ending a session waits for PresentMon to be gone, so the next
/// one doesn't meet it.
const END_TIMEOUT: Duration = Duration::from_secs(5);

impl LiveSession {
    /// Asks for admin rights, starts PresentMon for up to `total_s` seconds
    /// and waits until it is recording.
    pub fn start(total_s: u32) -> Result<Self> {
        Self::start_with(total_s, recorder::launch_elevated)
    }

    fn start_with(
        total_s: u32,
        launch: impl FnOnce(&recorder::Request) -> Result<()>,
    ) -> Result<Self> {
        let stream = recorder::connect(total_s, launch)?;
        let feed = Arc::new(Feed::default());
        let reader = stream.try_clone()?;
        std::thread::spawn({
            let feed = feed.clone();
            move || feed.read(reader)
        });
        let session = Self { stream, feed };
        let state = session.feed.state.lock().unwrap();
        let (state, _) = session
            .feed
            .changed
            .wait_timeout_while(state, READY_TIMEOUT, |s| !s.ready && s.ended.is_none())
            .unwrap();
        state.check()?;
        if !state.ready {
            return Err(Error::Invalid(
                "PresentMon did not start recording in time".into(),
            ));
        }
        drop(state);
        Ok(session)
    }

    /// Records `seconds` of the game from now and returns the report.
    /// Frames drawn while the game was in the background are left out, as in
    /// [`run`]. `stop` is checked twice a second; when it returns true the
    /// recording ends with [`Error::Cancelled`].
    pub fn record(
        &mut self,
        seconds: u32,
        known_caps: &[f64],
        stop: &dyn Fn() -> bool,
    ) -> Result<Report> {
        let started_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let t0 = game::qpc_ms().ok_or_else(|| Error::Invalid("recording needs Windows".into()))?;
        let _frames = self.feed.keep_frames();
        let mut unfocused_at = Vec::new();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(u64::from(seconds));
        while std::time::Instant::now() < end {
            if stop() {
                return Err(Error::Cancelled);
            }
            self.feed.state.lock().unwrap().check()?;
            std::thread::sleep(FOCUS_POLL);
            if game::game_has_focus() == Some(false) {
                unfocused_at.push(game::qpc_ms().unwrap_or(f64::NAN));
            }
        }
        let t1 = game::qpc_ms().unwrap_or(t0);
        // PresentMon writes each frame as it is processed, a moment after it
        // is drawn: wait until the frames have caught up with the window's end.
        let mut capture = None;
        for _ in 0..10 {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let c = self.feed.window(t0, t1);
            let caught_up = c
                .as_ref()
                .and_then(|c| c.qpc_ms.as_ref())
                .and_then(|t| t.last())
                .is_some_and(|last| *last >= t1 - 1000.0);
            capture = c;
            if caught_up {
                break;
            }
        }
        let mut capture = capture.ok_or_else(|| {
            Error::Invalid(
                "no frames from the game in this recording; is it running and in focus?".into(),
            )
        })?;
        let excluded = exclude_background_frames(&mut capture, &unfocused_at);
        let mut report = Report::from_capture(&capture, started_at, seconds, known_caps)?;
        report.excluded_frames = excluded;
        report.unfocused_s =
            Some((unfocused_at.len() as f64 * FOCUS_POLL.as_secs_f64()).round() as u32);
        Ok(report)
    }
}

impl FeedState {
    fn check(&self) -> Result<()> {
        match &self.ended {
            Some(reason) => Err(Error::Invalid(reason.clone())),
            None => Ok(()),
        }
    }
}

impl Feed {
    /// Takes in what the recorder sends until the connection closes.
    fn read(&self, stream: TcpStream) {
        recorder::for_each_line(stream, |line| {
            let mut state = self.state.lock().unwrap();
            if line == recorder::READY {
                state.ready = true;
                self.changed.notify_all();
            } else if let Some(reason) = line.strip_prefix(recorder::ERROR) {
                state.ended = Some(reason.to_string());
                self.changed.notify_all();
            } else if state.header.is_empty() {
                // Anything before the header is not a frame.
                if line.starts_with("Application,") {
                    state.header = format!("{line}\n");
                }
            } else if state.recording {
                state.frames.push_str(line);
                state.frames.push('\n');
            }
        });
        let mut state = self.state.lock().unwrap();
        state
            .ended
            .get_or_insert_with(|| "the frame recorder stopped".into());
        self.changed.notify_all();
    }

    /// Keeps frames from now until the returned guard is dropped.
    fn keep_frames(&self) -> KeepFrames<'_> {
        self.state.lock().unwrap().recording = true;
        KeepFrames(self)
    }

    /// Kept frames between `t0` and `t1` (performance counter ms). `None`
    /// when there are none.
    fn window(&self, t0: f64, t1: f64) -> Option<Capture> {
        let text = {
            let state = self.state.lock().unwrap();
            format!("{}{}", state.header, state.frames)
        };
        window(&text, t0, t1)
    }
}

struct KeepFrames<'a>(&'a Feed);

impl Drop for KeepFrames<'_> {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap();
        state.recording = false;
        state.frames = String::new();
    }
}

/// The game's frames between `t0` and `t1` in a CSV that may still be
/// growing: a last line without its newline is ignored.
pub fn window(text: &str, t0: f64, t1: f64) -> Option<Capture> {
    let complete = &text[..text.rfind('\n').map_or(0, |i| i + 1)];
    parse_csv_between(complete, CLIENT_PROCESS, Some((t0, t1))).ok()
}

impl Drop for LiveSession {
    fn drop(&mut self) {
        // Closing our side tells the recorder to end PresentMon. It closes
        // its side when that is done.
        let _ = self.stream.shutdown(Shutdown::Write);
        let state = self.feed.state.lock().unwrap();
        let _ = self
            .feed
            .changed
            .wait_timeout_while(state, END_TIMEOUT, |s| s.ended.is_none());
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CSV: &str =
        "Application,ProcessID,SwapChainAddress,PresentRuntime,MsBetweenPresents,MsGPUBusy\n\
        RustClient.exe,100,0xA,DXGI,10.0,9.5\n\
        RustClient.exe,100,0xA,DXGI,10.0,5.0\n\
        RustClient.exe,100,0xA,DXGI,60.0,8.0\n\
        RustClient.exe,100,0xA,DXGI,10.0,9.0\n\
        RustClient.exe,100,0xB,DXGI,16.0,1.0\n\
        steam.exe,200,0xC,DXGI,5.0,1.0\n";

    #[test]
    fn keeps_the_busiest_swap_chain_of_the_game() {
        let c = parse_csv(CSV, "rustclient.exe").unwrap();
        assert_eq!(c.frame_times_ms, vec![10.0, 10.0, 60.0, 10.0]);
        assert_eq!(c.gpu_busy_ms.as_deref(), Some(&[9.5, 5.0, 8.0, 9.0][..]));
        // Frames 2 and 3 waited on the CPU.
        assert_eq!(cpu_bound_percent(&c), Some(50.0));
    }

    #[test]
    fn skips_the_byte_order_mark_presentmon_writes() {
        let csv = format!("\u{feff}{CSV}");
        let c = parse_csv(&csv, CLIENT_PROCESS).unwrap();
        assert_eq!(c.frame_times_ms.len(), 4);
    }

    /// `n` frames of `ft` ms with the given GPU and CPU busy times, in the
    /// PresentMon 2.6 column layout.
    fn frames(n: usize, ft: f64, gpu: f64, cpu: f64) -> String {
        let mut s = String::from(
            "Application,ProcessID,SwapChainAddress,MsBetweenPresents,MsCPUBusy,MsCPUWait,MsGPUBusy\n",
        );
        for _ in 0..n {
            s += &format!("RustClient.exe,1,0xA,{ft},{cpu},0.1,{gpu}\n");
        }
        s
    }

    #[test]
    fn a_capped_run_is_reported_as_a_cap_not_cpu_bound() {
        // 60 fps cap: CPU 4 ms and GPU 5 ms busy out of 16.7 ms frames.
        let c = parse_csv(&frames(100, 16.7, 5.0, 4.0), CLIENT_PROCESS).unwrap();
        let l = limits(&c).unwrap();
        assert_eq!((l.cpu, l.gpu, l.waiting), (0.0, 0.0, 100.0));
        assert_eq!(detect_cap(&c, COMMON_CAPS), Some(60.0));
        let r = Report::from_capture(&c, 1, 30, COMMON_CAPS).unwrap();
        assert_eq!(r.fps_cap, Some(60.0));
        assert_eq!(r.waiting_percent, Some(100.0));
    }

    #[test]
    fn a_busy_cpu_is_still_cpu_bound() {
        let c = parse_csv(&frames(100, 10.0, 5.0, 9.5), CLIENT_PROCESS).unwrap();
        assert_eq!(limits(&c).unwrap().cpu, 100.0);
        assert_eq!(detect_cap(&c, COMMON_CAPS), None);
        let gpu = parse_csv(&frames(100, 10.0, 9.5, 9.5), CLIENT_PROCESS).unwrap();
        assert_eq!(limits(&gpu).unwrap().gpu, 100.0);
        assert_eq!(detect_cap(&gpu, COMMON_CAPS), None);
    }

    #[test]
    fn rusts_background_cap_is_found_although_its_sleep_counts_as_cpu_busy() {
        // Measured on a real PC: Rust in the background, held at 30 FPS.
        let mut csv = String::from(
            "Application,SwapChainAddress,MsBetweenPresents,MsCPUBusy,MsCPUWait,MsGPUBusy\n",
        );
        for i in 0..100 {
            let ft = if i % 12 == 0 { 40.0 } else { 33.3 };
            csv += &format!("RustClient.exe,0xA,{ft},{},0.15,13.3\n", ft - 0.1);
        }
        let c = parse_csv(&csv, CLIENT_PROCESS).unwrap();
        assert_eq!(limits(&c).unwrap().cpu, 100.0);
        assert_eq!(detect_cap(&c, COMMON_CAPS), Some(30.0));
    }

    /// 1000 frames, 10 ms apart from t = 1000 ms; frames 100..250 are
    /// slow background frames.
    fn timed_capture() -> Capture {
        let mut csv = String::from(
            "Application,SwapChainAddress,CPUStartQPCTimeInMs,MsBetweenPresents,MsCPUBusy,MsGPUBusy\n",
        );
        for i in 0..1000 {
            let ft = if (100..=250).contains(&i) { 60.0 } else { 10.0 };
            csv += &format!("RustClient.exe,0xA,{}.0000,{ft},4.0,9.5\n", 1000 + 10 * i);
        }
        parse_csv(&csv, CLIENT_PROCESS).unwrap()
    }

    #[test]
    fn a_window_after_a_restart_uses_the_new_swap_chain() {
        let mut csv = String::from(
            "Application,ProcessID,SwapChainAddress,CPUStartQPCTimeInMs,MsBetweenPresents\n",
        );
        // A long session before the restart, a short one after it. The new
        // chain can even get the old address.
        for (pid, chain, from, n) in [(1, "0xA", 0, 9000), (2, "0xB", 200_000, 500)] {
            for i in 0..n {
                csv += &format!("RustClient.exe,{pid},{chain},{}.0,10.0\n", from + 10 * i);
            }
        }
        let c = window(&csv, 201_000.0, 202_000.0).unwrap();
        assert_eq!(c.frame_times_ms.len(), 101);
        let c = window(&csv.replace("0xB", "0xA"), 201_000.0, 202_000.0).unwrap();
        assert_eq!(c.frame_times_ms.len(), 101);
    }

    #[test]
    fn a_window_is_cut_from_a_growing_csv() {
        let mut csv = String::from(
            "Application,SwapChainAddress,CPUStartQPCTimeInMs,MsBetweenPresents,MsGPUBusy\n",
        );
        for i in 0..100 {
            csv += &format!("RustClient.exe,0xA,{}.0,10.0,9.0\n", 1000 + 10 * i);
        }
        // A line PresentMon is still writing.
        csv += "RustClient.exe,0xA,2000.0,1";
        let c = window(&csv, 1200.0, 1500.0).unwrap();
        assert_eq!(c.frame_times_ms.len(), 31);
        assert_eq!(c.qpc_ms.as_ref().unwrap().first(), Some(&1200.0));
        assert!(window(&csv, 5000.0, 6000.0).is_none());
    }

    #[test]
    fn frames_drawn_in_the_background_are_left_out() {
        let mut c = timed_capture();
        assert_eq!(c.qpc_ms.as_ref().map(Vec::len), Some(1000));
        // One background sample at t = 3000 covers 2000..=3500 ms.
        assert_eq!(exclude_background_frames(&mut c, &[3000.0]), 151);
        assert_eq!(c.frame_times_ms.len(), 849);
        assert!(c.frame_times_ms.iter().all(|ft| *ft == 10.0));
        assert_eq!(c.gpu_busy_ms.as_ref().map(Vec::len), Some(849));
        assert_eq!(c.cpu_busy_ms.as_ref().map(Vec::len), Some(849));
        let r = Report::from_capture(&c, 1, 30, COMMON_CAPS).unwrap();
        assert_eq!(r.stutters, 0);
    }

    #[test]
    fn a_run_mostly_in_the_background_is_kept_whole() {
        let mut c = timed_capture();
        let samples: Vec<f64> = (0..20).map(|i| 1500.0 + 500.0 * f64::from(i)).collect();
        assert_eq!(exclude_background_frames(&mut c, &samples), 0);
        assert_eq!(c.frame_times_ms.len(), 1000);
        // Without frame times nothing can be matched.
        let mut untimed = parse_csv(CSV, CLIENT_PROCESS).unwrap();
        assert_eq!(exclude_background_frames(&mut untimed, &[3000.0]), 0);
    }

    #[test]
    fn a_jittery_60_fps_limit_is_found() {
        // Measured on a real PC: fps.limit 60 from the console, frames
        // 16.7 ± 1 ms, the limiter's sleep counted as CPU busy.
        let mut csv =
            String::from("Application,SwapChainAddress,MsBetweenPresents,MsCPUBusy,MsGPUBusy\n");
        for i in 0..1000 {
            let ft = [15.7, 16.2, 16.7, 17.2, 17.7][i % 5];
            csv += &format!("RustClient.exe,0xA,{ft},{},6.0\n", ft - 0.1);
        }
        let c = parse_csv(&csv, CLIENT_PROCESS).unwrap();
        assert_eq!(limits(&c).unwrap().cpu, 100.0);
        assert_eq!(detect_cap(&c, COMMON_CAPS), Some(60.0));
        // The same jitter with a busy GPU is GPU-bound, not capped.
        let gpu = csv.replace(",6.0\n", ",16.0\n");
        let g = parse_csv(&gpu, CLIENT_PROCESS).unwrap();
        assert_eq!(detect_cap(&g, COMMON_CAPS), None);
    }

    #[test]
    fn a_flat_cpu_bound_run_off_any_known_cap_is_not_a_cap() {
        let c = parse_csv(&frames(100, 10.5, 5.0, 10.4), CLIENT_PROCESS).unwrap();
        assert_eq!(detect_cap(&c, COMMON_CAPS), None);
        // Unless the player's config limits FPS there (95 FPS = 10.5 ms).
        let cfg = ConfigFile::parse("fps.limit \"95\"\nfps.backgroundlimit 30\ngrass.on 1\n");
        let caps = known_caps(Some(&cfg), Some(165));
        assert!(caps.contains(&95.0) && caps.contains(&165.0) && caps.contains(&82.5));
        assert_eq!(detect_cap(&c, &caps), Some(95.0));
    }

    #[test]
    fn flat_frame_times_with_an_idle_gpu_look_capped_without_cpu_data() {
        let mut csv = String::from("Application,MsBetweenPresents,MsGPUBusy\n");
        for i in 0..100 {
            csv += &format!("RustClient.exe,{},3.0\n", 6.894 + f64::from(i % 3) * 0.05);
        }
        let c = parse_csv(&csv, CLIENT_PROCESS).unwrap();
        assert_eq!(detect_cap(&c, COMMON_CAPS), Some(144.0));
    }

    #[test]
    fn falls_back_to_other_frame_time_columns_and_na_values() {
        let csv = "Application,MsBetweenAppStart,MsGPUBusy\nRustClient.exe,8.0,NA\nRustClient.exe,9.0,7.0\n";
        let c = parse_csv(csv, CLIENT_PROCESS).unwrap();
        assert_eq!(c.frame_times_ms, vec![8.0, 9.0]);
        assert_eq!(c.gpu_busy_ms, None);
        assert_eq!(cpu_bound_percent(&c), None);
    }

    #[test]
    fn errors_when_the_game_was_not_captured() {
        assert!(parse_csv(
            "Application,MsBetweenPresents\nsteam.exe,5\n",
            CLIENT_PROCESS
        )
        .is_err());
        assert!(parse_csv("", CLIENT_PROCESS).is_err());
        assert!(parse_csv("Foo,Bar\n", CLIENT_PROCESS).is_err());
    }

    #[test]
    fn downsampling_keeps_spikes() {
        let mut v = vec![10.0; 1200];
        v[777] = 80.0;
        let d = downsample_max(&v, 600);
        assert_eq!(d.len(), 600);
        assert!(d.contains(&80.0));
        assert_eq!(downsample_max(&[1.0, 2.0], 600), vec![1.0, 2.0]);
    }

    #[test]
    fn reports_are_saved_and_listed_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let store = ReportStore {
            dir: dir.path().join("benchmarks"),
        };
        assert!(store.list().unwrap().is_empty());
        let c = parse_csv(CSV, CLIENT_PROCESS).unwrap();
        let a = Report::from_capture(&c, 1_000, 60, COMMON_CAPS).unwrap();
        let b = Report::from_capture(&c, 2_000, 60, COMMON_CAPS).unwrap();
        store.save(&a).unwrap();
        store.save(&b).unwrap();
        let list = store.list().unwrap();
        assert_eq!(
            list.iter().map(|r| r.started_at).collect::<Vec<_>>(),
            vec![2_000, 1_000]
        );
        assert_eq!(list[0].stutters, 1);
        assert_eq!(list[0].cpu_bound_percent, Some(50.0));
    }

    #[test]
    fn capture_arguments() {
        let args = presentmon_args(60, Path::new("out.csv"));
        assert!(args
            .windows(2)
            .any(|w| w == ["--process_name", "RustClient.exe"]));
        assert!(args.windows(2).any(|w| w == ["--timed", "60"]));
        assert!(args.contains(&"--terminate_after_timed".to_string()));
    }

    /// A live session against a stand-in for PresentMon: a shell script.
    #[cfg(unix)]
    mod live {
        use super::*;
        use std::os::unix::fs::PermissionsExt;
        use std::time::Instant;

        const HEADER: &str =
            "Application,ProcessID,SwapChainAddress,CPUStartQPCTimeInMs,MsBetweenPresents";

        /// Writes the script and returns it. Every call appends its process
        /// id and arguments to `calls` beside it.
        fn fake(dir: &Path, body: &str) -> PathBuf {
            let path = dir.join("presentmon");
            let calls = dir.join("calls");
            let script = format!(
                "#!/bin/sh\necho \"$$ $*\" >> '{}'\ncase \"$1\" in --terminate_existing_session) exit 0;; esac\n{body}\n",
                calls.display()
            );
            std::fs::write(&path, script).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        }

        fn start(presentmon: &Path) -> Result<LiveSession> {
            let presentmon = presentmon.to_path_buf();
            LiveSession::start_with(60, move |request| {
                let request = request.clone();
                std::thread::spawn(move || recorder::serve(&request, &presentmon));
                Ok(())
            })
        }

        fn calls(dir: &Path) -> Vec<String> {
            std::fs::read_to_string(dir.join("calls"))
                .unwrap()
                .lines()
                .map(str::to_string)
                .collect()
        }

        fn wait_for_frames(session: &LiveSession, t0: f64, t1: f64) -> Capture {
            let begun = Instant::now();
            loop {
                if let Some(c) = session.feed.window(t0, t1) {
                    if c.frame_times_ms.len() >= 5 {
                        return c;
                    }
                }
                assert!(begun.elapsed() < Duration::from_secs(10), "no frames");
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        /// Prints a frame every 10 ms, with a counter as its time.
        fn endless() -> String {
            format!(
                "printf '\\357\\273\\277{HEADER}\\r\\n'; i=0; while :; do i=$((i+1)); \
                 printf 'RustClient.exe,7,0x1,%d,10.0\\r\\n' $i; sleep 0.01; done"
            )
        }

        #[test]
        fn frames_arrive_while_presentmon_runs() {
            let dir = tempfile::tempdir().unwrap();
            let session = start(&fake(dir.path(), &endless())).unwrap();
            // Nothing is kept until a recording starts.
            assert!(session.feed.window(0.0, f64::MAX).is_none());
            let guard = session.feed.keep_frames();
            let first = wait_for_frames(&session, 0.0, f64::MAX);
            let t = *first.qpc_ms.as_ref().unwrap().last().unwrap();
            drop(guard);
            assert!(session.feed.window(0.0, f64::MAX).is_none());

            // A second recording sees only its own frames.
            let _guard = session.feed.keep_frames();
            let second = wait_for_frames(&session, t + 1.0, f64::MAX);
            assert!(second.qpc_ms.unwrap()[0] > t);
        }

        #[test]
        fn dropping_the_session_ends_presentmon() {
            let dir = tempfile::tempdir().unwrap();
            let session = start(&fake(dir.path(), &endless())).unwrap();
            let pid = calls(dir.path())[0].split(' ').next().unwrap().to_string();
            let alive = || Path::new("/proc").join(&pid).exists();
            assert!(alive());
            drop(session);
            // Gone, with its trace session, by the time drop returns.
            assert!(!alive());
            let calls = calls(dir.path());
            assert_eq!(calls.len(), 2);
            assert!(
                calls[1].ends_with("--terminate_existing_session --session_name RustOptima"),
                "{calls:?}"
            );
        }

        #[test]
        fn a_presentmon_that_fails_gives_its_reason() {
            let dir = tempfile::tempdir().unwrap();
            let script = fake(
                dir.path(),
                "echo 'error: failed to start trace session: access denied.' >&2; exit 6",
            );
            let err = start(&script).err().unwrap().to_string();
            assert!(err.contains("access denied"), "{err}");
        }

        #[test]
        fn a_missing_presentmon_is_reported() {
            let dir = tempfile::tempdir().unwrap();
            let err = start(&dir.path().join("nope")).err().unwrap().to_string();
            assert!(err.contains("could not start PresentMon"), "{err}");
        }

        #[test]
        fn presentmon_ending_early_is_noticed() {
            let dir = tempfile::tempdir().unwrap();
            let session = start(&fake(dir.path(), "sleep 2")).unwrap();
            let begun = Instant::now();
            while session.feed.state.lock().unwrap().check().is_ok() {
                assert!(begun.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}
