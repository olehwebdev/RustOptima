//! Health checks over a [`PcScan`]. Pure functions, so every rule is tested.
//!
//! Each check reports a status and the numbers behind it; the UI turns the
//! id and params into a sentence in the player's language.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::scan::{DriveKind, MemoryType, PcScan};
use crate::windows::HIGH_PERFORMANCE_SCHEME;

/// "Ultimate performance" scheme, which is fine too.
const ULTIMATE_SCHEME: &str = "e9a42b02-d5df-448d-aa00-03f14749eb61";

/// Minimum free space we want on the game's drive, in GB.
pub const MIN_FREE_GB: f64 = 20.0;
/// GPU drivers older than this get a reminder.
pub const DRIVER_MAX_AGE_DAYS: i64 = 180;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Pass,
    /// Worth a look, small or uncertain gain.
    Info,
    /// Likely costing FPS or stability.
    Warn,
    /// We could not measure it.
    Unknown,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub id: &'static str,
    pub status: Status,
    pub params: BTreeMap<&'static str, String>,
}

fn check(id: &'static str, status: Status, params: &[(&'static str, String)]) -> Check {
    Check {
        id,
        status,
        params: params.iter().cloned().collect(),
    }
}

/// `today` is days since 1970-01-01, passed in so tests are stable.
pub fn run(scan: &PcScan, today: i64) -> Vec<Check> {
    vec![
        memory_speed(scan),
        memory_size(scan),
        drive_kind(scan),
        drive_space(scan),
        power_plan(scan),
        gpu_driver(scan, today),
        background_apps(scan),
    ]
}

/// 100 minus 15 per warning and 5 per note.
pub fn score(checks: &[Check]) -> u8 {
    let penalty: i32 = checks
        .iter()
        .map(|c| match c.status {
            Status::Warn => 15,
            Status::Info => 5,
            _ => 0,
        })
        .sum();
    (100 - penalty).clamp(0, 100) as u8
}

fn memory_speed(scan: &PcScan) -> Check {
    const ID: &str = "memorySpeed";
    let m = &scan.memory;
    let Some(now) = m.configured_mts else {
        return check(ID, Status::Unknown, &[]);
    };
    let params = [
        ("now", now.to_string()),
        ("rated", m.rated_mts.unwrap_or(now).to_string()),
    ];
    if m.rated_mts.is_some_and(|r| r as f64 > now as f64 * 1.05) {
        return check(ID, Status::Warn, &params);
    }
    // Windows often reports the JEDEC speed as "rated", so a kit at the base
    // JEDEC speed may still have a faster XMP/EXPO profile switched off.
    let jedec_base = match m.kind {
        Some(MemoryType::Ddr4) => Some(2666),
        Some(MemoryType::Ddr5) => Some(4800),
        _ => None,
    };
    if jedec_base.is_some_and(|base| now <= base) {
        return check(ID, Status::Info, &params);
    }
    check(ID, Status::Pass, &params)
}

fn memory_size(scan: &PcScan) -> Check {
    const ID: &str = "memorySize";
    let Some(gb) = scan.system.memory_gb else {
        return check(ID, Status::Unknown, &[]);
    };
    let params = [("gb", format!("{}", gb.round()))];
    // Rust uses 10+ GB on its own on big servers.
    let status = if gb < 11.0 {
        Status::Warn
    } else if gb < 15.0 {
        Status::Info
    } else {
        Status::Pass
    };
    check(ID, status, &params)
}

fn drive_kind(scan: &PcScan) -> Check {
    const ID: &str = "driveKind";
    match &scan.game_drive {
        None => check(ID, Status::Unknown, &[]),
        Some(d) => {
            let params = [("mount", d.mount.clone())];
            let status = match d.kind {
                DriveKind::Ssd => Status::Pass,
                DriveKind::Hdd => Status::Warn,
                DriveKind::Unknown => Status::Unknown,
            };
            check(ID, status, &params)
        }
    }
}

fn drive_space(scan: &PcScan) -> Check {
    const ID: &str = "driveSpace";
    match &scan.game_drive {
        None => check(ID, Status::Unknown, &[]),
        Some(d) => {
            let params = [
                ("mount", d.mount.clone()),
                ("free", format!("{}", d.free_gb.round())),
                ("min", format!("{MIN_FREE_GB}")),
            ];
            check(
                ID,
                if d.free_gb < MIN_FREE_GB {
                    Status::Warn
                } else {
                    Status::Pass
                },
                &params,
            )
        }
    }
}

fn power_plan(scan: &PcScan) -> Check {
    const ID: &str = "powerPlan";
    match scan.power_plan.as_deref() {
        None => check(ID, Status::Unknown, &[]),
        Some(g) if g == HIGH_PERFORMANCE_SCHEME || g == ULTIMATE_SCHEME => {
            check(ID, Status::Pass, &[("scheme", g.into())])
        }
        Some(g) => check(ID, Status::Info, &[("scheme", g.into())]),
    }
}

fn gpu_driver(scan: &PcScan, today: i64) -> Check {
    const ID: &str = "gpuDriver";
    let Some(date) = scan.gpu_driver.as_ref().and_then(|d| d.date.clone()) else {
        return check(ID, Status::Unknown, &[]);
    };
    let Some(days) = days_from_iso(&date) else {
        return check(ID, Status::Unknown, &[]);
    };
    let age = today - days;
    let params = [("date", date), ("days", age.to_string())];
    check(
        ID,
        if age > DRIVER_MAX_AGE_DAYS {
            Status::Info
        } else {
            Status::Pass
        },
        &params,
    )
}

fn background_apps(scan: &PcScan) -> Check {
    const ID: &str = "backgroundApps";
    let params = [
        ("apps", scan.background_apps.join(", ")),
        ("count", scan.background_apps.len().to_string()),
    ];
    check(
        ID,
        if scan.background_apps.is_empty() {
            Status::Pass
        } else {
            Status::Info
        },
        &params,
    )
}

/// Days since 1970-01-01 for `YYYY-MM-DD` (proleptic Gregorian).
pub fn days_from_iso(date: &str) -> Option<i64> {
    let mut it = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (it.next()??, it.next()??, it.next()??);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Howard Hinnant's days_from_civil.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146097 + doe - 719468)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::{Drive, GpuDriver, MemoryInfo};

    fn by_id<'a>(checks: &'a [Check], id: &str) -> &'a Check {
        checks.iter().find(|c| c.id == id).unwrap()
    }

    fn base() -> PcScan {
        let mut s = PcScan::default();
        s.system.memory_gb = Some(32.0);
        s.memory = MemoryInfo {
            modules: 2,
            kind: Some(MemoryType::Ddr4),
            configured_mts: Some(3600),
            rated_mts: Some(3600),
        };
        s.game_drive = Some(Drive {
            mount: "D:\\".into(),
            kind: DriveKind::Ssd,
            total_gb: 1000.0,
            free_gb: 200.0,
        });
        s.power_plan = Some(HIGH_PERFORMANCE_SCHEME.into());
        s.gpu_driver = Some(GpuDriver {
            name: "GPU".into(),
            version: None,
            date: Some("2026-11-01".into()),
        });
        s
    }

    fn today() -> i64 {
        days_from_iso("2026-12-21").unwrap()
    }

    #[test]
    fn healthy_pc_scores_100() {
        let checks = run(&base(), today());
        assert!(
            checks.iter().all(|c| c.status == Status::Pass),
            "{checks:?}"
        );
        assert_eq!(score(&checks), 100);
    }

    #[test]
    fn memory_below_rated_is_a_warning() {
        let mut s = base();
        s.memory.configured_mts = Some(2133);
        assert_eq!(by_id(&run(&s, today()), "memorySpeed").status, Status::Warn);
    }

    #[test]
    fn memory_at_jedec_base_is_a_note() {
        let mut s = base();
        s.memory.configured_mts = Some(2400);
        s.memory.rated_mts = Some(2400);
        assert_eq!(by_id(&run(&s, today()), "memorySpeed").status, Status::Info);
        s.memory.kind = Some(MemoryType::Ddr5);
        s.memory.configured_mts = Some(6000);
        s.memory.rated_mts = Some(4800);
        assert_eq!(by_id(&run(&s, today()), "memorySpeed").status, Status::Pass);
    }

    #[test]
    fn slow_or_full_drive() {
        let mut s = base();
        s.game_drive = Some(Drive {
            mount: "E:\\".into(),
            kind: DriveKind::Hdd,
            total_gb: 1000.0,
            free_gb: 8.0,
        });
        let checks = run(&s, today());
        assert_eq!(by_id(&checks, "driveKind").status, Status::Warn);
        assert_eq!(by_id(&checks, "driveSpace").status, Status::Warn);
        assert_eq!(score(&checks), 70);
    }

    #[test]
    fn old_driver_power_plan_and_overlays_are_notes() {
        let mut s = base();
        s.gpu_driver.as_mut().unwrap().date = Some("2025-01-10".into());
        s.power_plan = Some("381b4222-f694-41f0-9685-ff5bb260df2e".into());
        s.background_apps = vec!["Overwolf".into()];
        let checks = run(&s, today());
        assert_eq!(by_id(&checks, "gpuDriver").status, Status::Info);
        assert_eq!(by_id(&checks, "powerPlan").status, Status::Info);
        assert_eq!(by_id(&checks, "backgroundApps").params["apps"], "Overwolf");
        assert_eq!(score(&checks), 85);
    }

    #[test]
    fn missing_data_is_unknown_not_a_penalty() {
        let checks = run(&PcScan::default(), today());
        assert!(checks
            .iter()
            .filter(|c| c.id != "backgroundApps")
            .all(|c| c.status == Status::Unknown));
        assert_eq!(score(&checks), 100);
    }

    #[test]
    fn civil_days() {
        assert_eq!(days_from_iso("1970-01-01"), Some(0));
        assert_eq!(days_from_iso("2000-03-01"), Some(11017));
        assert_eq!(days_from_iso("nope"), None);
    }
}
