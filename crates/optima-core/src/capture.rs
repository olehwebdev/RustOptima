//! Benchmark captures with Intel PresentMon (MIT), run as a separate
//! program. PresentMon reads frame timing from Windows' own event tracing,
//! so nothing hooks into the game.
//!
//! Flow: run PresentMon for N seconds against the game process, parse its
//! CSV, turn it into a [`Report`] and save it as JSON.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::bench::{frame_stats, FrameStats};
use crate::game::CLIENT_PROCESS;
use crate::{Error, Result};

/// A frame counts as GPU-bound when the GPU was busy for at least this
/// share of the frame time; otherwise the CPU side held it up.
pub const GPU_BOUND_SHARE: f64 = 0.85;
/// Frame-time points kept in a report for the chart.
pub const CHART_POINTS: usize = 600;

/// Frame times and GPU busy times of the busiest swap chain in a capture.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Capture {
    pub frame_times_ms: Vec<f64>,
    /// Same length as `frame_times_ms` when the column exists.
    pub gpu_busy_ms: Option<Vec<f64>>,
}

/// Parses PresentMon CSV output, keeping only frames of `process`.
/// Columns are found by name, so 1.x, 2.x and current layouts all work.
pub fn parse_csv(text: &str, process: &str) -> Result<Capture> {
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

    // Group by swap chain and keep the one with the most frames: launchers
    // and overlays can present from the same process.
    let mut chains: Vec<(String, Capture, bool)> = Vec::new();
    for line in lines {
        let f: Vec<&str> = line.split(',').map(str::trim).collect();
        if !f.get(app).is_some_and(|a| a.eq_ignore_ascii_case(process)) {
            continue;
        }
        let Some(ft) = f
            .get(frame)
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| *v > 0.0)
        else {
            continue;
        };
        let key = swap.and_then(|i| f.get(i)).unwrap_or(&"").to_string();
        let idx = match chains.iter().position(|(k, _, _)| *k == key) {
            Some(i) => i,
            None => {
                chains.push((key, Capture::default(), gpu.is_some()));
                chains.len() - 1
            }
        };
        let (_, cap, has_gpu) = &mut chains[idx];
        cap.frame_times_ms.push(ft);
        let g = gpu
            .and_then(|i| f.get(i))
            .and_then(|v| v.parse::<f64>().ok());
        match g {
            Some(g) if *has_gpu => cap.gpu_busy_ms.get_or_insert_with(Vec::new).push(g),
            // A missing value breaks the pairing, so drop GPU data for this chain.
            _ => {
                *has_gpu = false;
                cap.gpu_busy_ms = None;
            }
        }
    }
    chains
        .into_iter()
        .max_by_key(|(_, c, _)| c.frame_times_ms.len())
        .map(|(_, c, has_gpu)| Capture {
            gpu_busy_ms: if has_gpu { c.gpu_busy_ms } else { None },
            ..c
        })
        .filter(|c| !c.frame_times_ms.is_empty())
        .ok_or_else(|| {
            Error::Invalid(format!(
                "no frames from {process} were captured; is the game in focus and rendering?"
            ))
        })
}

/// Share of frames, in percent, where the CPU side was the limit.
pub fn cpu_bound_percent(c: &Capture) -> Option<f64> {
    let gpu = c.gpu_busy_ms.as_ref()?;
    let cpu_bound = c
        .frame_times_ms
        .iter()
        .zip(gpu)
        .filter(|(ft, g)| **g < **ft * GPU_BOUND_SHARE)
        .count();
    Some((cpu_bound as f64 / c.frame_times_ms.len() as f64 * 1000.0).round() / 10.0)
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
    /// Frame times for the chart, downsampled.
    pub frame_times_ms: Vec<f32>,
}

impl Report {
    pub fn from_capture(c: &Capture, started_at: u64, duration_s: u32) -> Result<Self> {
        let FrameStats {
            frames,
            avg_fps,
            low_1_fps,
            low_01_fps,
            stutters,
        } = frame_stats(&c.frame_times_ms)
            .ok_or_else(|| Error::Invalid("no valid frames".into()))?;
        let r1 = |v: f64| (v * 10.0).round() / 10.0;
        Ok(Self {
            id: started_at.to_string(),
            started_at,
            duration_s,
            frames,
            avg_fps: r1(avg_fps),
            low_1_fps: r1(low_1_fps),
            low_01_fps: r1(low_01_fps),
            stutters,
            cpu_bound_percent: cpu_bound_percent(c),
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
        "--restart_as_admin",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// Runs one capture and returns the report. Blocks for `seconds` plus
/// start-up time, so call it off the UI thread.
pub fn run(presentmon: &Path, seconds: u32, work_dir: &Path) -> Result<Report> {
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
    let status = std::process::Command::new(presentmon)
        .args(presentmon_args(seconds, &csv))
        .status()?;
    let text = std::fs::read_to_string(&csv).map_err(|_| {
        Error::Invalid(format!(
            "PresentMon finished with {status} and wrote no data; was the admin prompt declined?"
        ))
    })?;
    let _ = std::fs::remove_file(&csv);
    let capture = parse_csv(&text, CLIENT_PROCESS)?;
    Report::from_capture(&capture, started_at, seconds)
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
        let a = Report::from_capture(&c, 1_000, 60).unwrap();
        let b = Report::from_capture(&c, 2_000, 60).unwrap();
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
}
