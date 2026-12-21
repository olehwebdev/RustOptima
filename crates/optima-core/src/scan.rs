//! The PC scan: hardware, the drive the game is on, and apps that tend to
//! cost FPS. Read-only.
//!
//! Cross-platform parts use `sysinfo`. Memory speed, GPU driver and display
//! mode come from WMI on Windows; elsewhere they are reported as unknown.
//! Temperatures need the sensor sidecar and are not scanned yet.

use std::path::Path;

use serde::Serialize;
use sysinfo::{DiskKind, Disks, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System};

use crate::system::{self, SystemInfo};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MemoryType {
    Ddr3,
    Ddr4,
    Ddr5,
    Other,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryInfo {
    pub modules: u32,
    pub kind: Option<MemoryType>,
    /// The speed the memory runs at now, in MT/s.
    pub configured_mts: Option<u32>,
    /// The highest speed the modules report, in MT/s. Often the JEDEC
    /// default rather than the XMP/EXPO profile, so it can't prove XMP is on.
    pub rated_mts: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuDriver {
    pub name: String,
    pub version: Option<String>,
    /// `YYYY-MM-DD`.
    pub date: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Display {
    pub width: u32,
    pub height: u32,
    pub refresh_hz: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DriveKind {
    Ssd,
    Hdd,
    Unknown,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    pub mount: String,
    pub kind: DriveKind,
    pub total_gb: f64,
    pub free_gb: f64,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PcScan {
    pub system: SystemInfo,
    pub memory: MemoryInfo,
    pub gpu_driver: Option<GpuDriver>,
    pub display: Option<Display>,
    pub game_drive: Option<Drive>,
    pub power_plan: Option<String>,
    /// Known overlay and capture apps that are running.
    pub background_apps: Vec<String>,
}

/// Apps that draw overlays or record while you play. Matched by process
/// name, case-insensitive; the value is the name shown to the player.
pub const KNOWN_BACKGROUND_APPS: &[(&str, &str)] = &[
    ("rtss.exe", "RivaTuner Statistics Server"),
    ("msiafterburner.exe", "MSI Afterburner"),
    ("overwolf.exe", "Overwolf"),
    ("medal.exe", "Medal"),
    ("obs64.exe", "OBS Studio"),
    ("wallpaper32.exe", "Wallpaper Engine"),
    ("wallpaper64.exe", "Wallpaper Engine"),
    ("outplayed.exe", "Outplayed"),
    // NVIDIA app and GeForce Experience keep their overlay process running
    // whenever the in-game overlay is switched on.
    ("nvidia overlay.exe", "NVIDIA overlay"),
    ("nvidia share.exe", "NVIDIA overlay"),
    ("amdow.exe", "AMD Radeon overlay"),
    ("gamebar.exe", "Xbox Game Bar"),
];

pub fn scan(install_dir: Option<&Path>) -> PcScan {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut out = PcScan {
        system: system::scan(),
        background_apps: running_background_apps(),
        game_drive: install_dir.and_then(game_drive),
        ..Default::default()
    };
    #[cfg(windows)]
    win::fill(&mut out);
    out
}

fn running_background_apps() -> Vec<String> {
    let Ok(mut sys) = System::new_with_specifics(
        RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing()),
    ) else {
        return Vec::new();
    };
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let names: Vec<String> = sys
        .processes()
        .values()
        .map(|p| p.name().to_string_lossy().to_ascii_lowercase())
        .collect();
    matching_apps(&names)
}

/// Labels of the known apps among `names` (lowercase process names), each once.
fn matching_apps(names: &[String]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for (exe, label) in KNOWN_BACKGROUND_APPS {
        if names.iter().any(|n| n == exe) && !found.iter().any(|f| f == label) {
            found.push(label.to_string());
        }
    }
    found
}

fn game_drive(install: &Path) -> Option<Drive> {
    let disks = Disks::new_with_refreshed_list().ok()?;
    let gb = |b: u64| (b as f64 / 1024f64.powi(3) * 10.0).round() / 10.0;
    disks
        .iter()
        .filter(|d| install.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| Drive {
            mount: d.mount_point().display().to_string(),
            kind: match d.kind() {
                DiskKind::SSD => DriveKind::Ssd,
                DiskKind::HDD => DriveKind::Hdd,
                _ => DriveKind::Unknown,
            },
            total_gb: gb(d.total_space()),
            free_gb: gb(d.available_space()),
        })
}

/// Maps SMBIOS memory type codes (Win32_PhysicalMemory.SMBIOSMemoryType).
pub fn memory_type(code: u32) -> MemoryType {
    match code {
        24 => MemoryType::Ddr3,
        26 => MemoryType::Ddr4,
        34 => MemoryType::Ddr5,
        _ => MemoryType::Other,
    }
}

/// `20240115000000.000000-000` → `2024-01-15`.
pub fn cim_date(s: &str) -> Option<String> {
    let d = s.get(..8)?;
    if !d.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..8]))
}

#[cfg(windows)]
mod win {
    #![allow(non_snake_case, non_camel_case_types)]
    use serde::Deserialize;
    use wmi::WMIConnection;

    use super::*;
    use crate::windows::{Backend, SystemBackend};

    #[derive(Deserialize)]
    struct Win32_PhysicalMemory {
        Speed: Option<u32>,
        ConfiguredClockSpeed: Option<u32>,
        SMBIOSMemoryType: Option<u32>,
    }

    #[derive(Deserialize)]
    struct Win32_VideoController {
        Name: Option<String>,
        DriverVersion: Option<String>,
        DriverDate: Option<String>,
        CurrentHorizontalResolution: Option<u32>,
        CurrentVerticalResolution: Option<u32>,
        CurrentRefreshRate: Option<u32>,
    }

    pub fn fill(out: &mut PcScan) {
        out.power_plan = SystemBackend.active_power_scheme().ok();
        let Ok(con) = WMIConnection::new() else {
            return;
        };

        if let Ok(mods) = con.query::<Win32_PhysicalMemory>() {
            out.memory = MemoryInfo {
                modules: mods.len() as u32,
                kind: mods
                    .iter()
                    .find_map(|m| m.SMBIOSMemoryType)
                    .map(memory_type),
                configured_mts: mods
                    .iter()
                    .filter_map(|m| m.ConfiguredClockSpeed)
                    .filter(|s| *s > 0)
                    .min(),
                rated_mts: mods.iter().filter_map(|m| m.Speed).filter(|s| *s > 0).min(),
            };
        }

        if let Ok(gpus) = con.query::<Win32_VideoController>() {
            // The adapter driving a display is the one the game uses.
            let main = gpus
                .iter()
                .find(|g| g.CurrentRefreshRate.unwrap_or(0) > 0)
                .or(gpus.first());
            if let Some(g) = main {
                out.gpu_driver = Some(GpuDriver {
                    name: g.Name.clone().unwrap_or_default(),
                    version: g.DriverVersion.clone(),
                    date: g.DriverDate.as_deref().and_then(cim_date),
                });
                if let (Some(w), Some(h), Some(r)) = (
                    g.CurrentHorizontalResolution,
                    g.CurrentVerticalResolution,
                    g.CurrentRefreshRate,
                ) {
                    out.display = Some(Display {
                        width: w,
                        height: h,
                        refresh_hz: r,
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_nvidia_overlay_once() {
        let names: Vec<String> = [
            "explorer.exe",
            "nvidia overlay.exe",
            "nvidia share.exe",
            "obs64.exe",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(matching_apps(&names), ["OBS Studio", "NVIDIA overlay"]);
    }

    #[test]
    fn parses_cim_dates() {
        assert_eq!(
            cim_date("20240115000000.000000-000").as_deref(),
            Some("2024-01-15")
        );
        assert_eq!(cim_date("bad"), None);
    }

    #[test]
    fn maps_memory_types() {
        assert_eq!(memory_type(26), MemoryType::Ddr4);
        assert_eq!(memory_type(34), MemoryType::Ddr5);
        assert_eq!(memory_type(0), MemoryType::Other);
    }

    #[test]
    fn scan_runs_without_a_game() {
        let s = scan(None);
        assert!(s.game_drive.is_none());
    }
}
