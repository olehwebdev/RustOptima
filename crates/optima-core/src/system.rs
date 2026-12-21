//! PC scan. This first version covers CPU, memory, GPU name and OS through
//! `sysinfo`; temperatures, RAM speed and drive type come with the Windows
//! sensor sidecar.

use serde::Serialize;
use sysinfo::{Gpus, System};

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    pub os: Option<String>,
    pub cpu: Option<String>,
    pub cpu_cores: usize,
    pub memory_gb: Option<f64>,
    pub gpu: Option<String>,
    pub gpu_memory_gb: Option<f64>,
}

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

fn gb(bytes: u64) -> f64 {
    (bytes as f64 / GIB * 10.0).round() / 10.0
}

pub fn scan() -> SystemInfo {
    let mut info = SystemInfo {
        os: System::long_os_version().ok(),
        ..Default::default()
    };
    if let Ok(mut sys) = System::new() {
        sys.refresh_cpu_all();
        sys.refresh_memory();
        info.cpu = sys
            .cpus()
            .first()
            .map(|c| c.brand().trim().to_string())
            .filter(|b| !b.is_empty());
        info.cpu_cores = sys.cpus().len();
        info.memory_gb = Some(gb(sys.total_memory())).filter(|g| *g > 0.0);
    }
    if let Ok(gpus) = Gpus::new_with_refreshed_list() {
        // Prefer the card with the most memory, which is the discrete GPU on laptops.
        if let Some(gpu) = gpus.iter().max_by_key(|g| g.total_memory().unwrap_or(0)) {
            info.gpu = gpu.model().map(str::to_string);
            info.gpu_memory_gb = gpu.total_memory().map(gb);
        }
    }
    info
}
