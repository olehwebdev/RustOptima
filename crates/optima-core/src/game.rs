//! Finding the game and checking whether it is running. Read-only.

use std::path::{Path, PathBuf};

use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System};

#[cfg(not(windows))]
use crate::Error;
use crate::Result;

/// Process name of the Rust game client on Windows.
pub const CLIENT_PROCESS: &str = "RustClient.exe";

/// Steam app id of Rust.
pub const STEAM_APP_ID: u32 = 252490;

pub fn is_game_running() -> bool {
    is_process_running(CLIENT_PROCESS)
}

/// Whether the game window is in the foreground. `None` where this can't
/// be checked (not on Windows, or no foreground window).
pub fn game_has_focus() -> Option<bool> {
    #[cfg(windows)]
    {
        use sysinfo::{Pid, ProcessesToUpdate};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetForegroundWindow, GetWindowThreadProcessId,
        };
        // SAFETY: plain Win32 calls; `pid` is a valid out pointer.
        let pid = unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return None;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            pid
        };
        let pid = Pid::from_u32(pid);
        let mut sys = System::new_with_specifics(
            RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing()),
        )
        .ok()?;
        sys.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
        Some(
            sys.process(pid)
                .is_some_and(|p| p.name().eq_ignore_ascii_case(CLIENT_PROCESS)),
        )
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// The system performance counter in milliseconds, the clock PresentMon
/// writes with `--qpc_time_ms`. `None` off Windows.
pub fn qpc_ms() -> Option<f64> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Performance::{
            QueryPerformanceCounter, QueryPerformanceFrequency,
        };
        let (mut count, mut freq) = (0i64, 0i64);
        // SAFETY: both are valid out pointers.
        let ok = unsafe {
            QueryPerformanceCounter(&mut count) != 0 && QueryPerformanceFrequency(&mut freq) != 0
        };
        (ok && freq > 0).then(|| count as f64 * 1000.0 / freq as f64)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Asks the game to close the way its window's close button does, so it
/// exits normally and saves its config. Returns false when no game window
/// was found. Does not wait.
pub fn request_close() -> Result<bool> {
    #[cfg(windows)]
    {
        use windows_sys::core::BOOL;
        use windows_sys::Win32::Foundation::{HWND, LPARAM};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
        };
        let pids = game_pids();
        if pids.is_empty() {
            return Ok(false);
        }
        struct Search {
            pids: Vec<u32>,
            found: Vec<HWND>,
        }
        unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
            // SAFETY: `data` is the `Search` passed to EnumWindows below,
            // alive for the whole call.
            let search = unsafe { &mut *(data as *mut Search) };
            let mut pid = 0u32;
            // SAFETY: valid window handle from EnumWindows, valid out pointer.
            unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
            // SAFETY: valid window handle.
            if search.pids.contains(&pid) && unsafe { IsWindowVisible(hwnd) } != 0 {
                search.found.push(hwnd);
            }
            1
        }
        let mut search = Search {
            pids,
            found: Vec::new(),
        };
        // SAFETY: the callback only touches `search` through the pointer.
        unsafe { EnumWindows(Some(each), &mut search as *mut Search as LPARAM) };
        for hwnd in &search.found {
            // SAFETY: valid window handle; WM_CLOSE takes no parameters.
            unsafe { PostMessageW(*hwnd, WM_CLOSE, 0, 0) };
        }
        Ok(!search.found.is_empty())
    }
    #[cfg(not(windows))]
    {
        Err(Error::Invalid("closing the game needs Windows".into()))
    }
}

/// Starts the game through Steam, as the Play button does. Does not wait.
pub fn launch() -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let url = format!("steam://rungameid/{STEAM_APP_ID}");
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &url])
            .creation_flags(CREATE_NO_WINDOW)
            .status()?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        Err(Error::Invalid("starting the game needs Windows".into()))
    }
}

#[cfg(windows)]
fn game_pids() -> Vec<u32> {
    let Ok(mut sys) = System::new_with_specifics(
        RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing()),
    ) else {
        return Vec::new();
    };
    sys.refresh_processes(ProcessesToUpdate::All, true);
    sys.processes()
        .values()
        .filter(|p| p.name().eq_ignore_ascii_case(CLIENT_PROCESS))
        .map(|p| p.pid().as_u32())
        .collect()
}

/// Steam rewrites its user config on exit, so launch options are only
/// written while it is closed.
pub fn is_steam_running() -> bool {
    is_process_running("steam.exe") || is_process_running("steam")
}

fn is_process_running(name: &str) -> bool {
    let Ok(mut sys) = System::new_with_specifics(
        RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing()),
    ) else {
        return false;
    };
    sys.refresh_processes(ProcessesToUpdate::All, true);
    sys.processes()
        .values()
        .any(|p| p.name().eq_ignore_ascii_case(name))
}

/// Steam folders to look in: the path Steam records in the registry, then
/// the default install locations.
pub fn default_steam_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        let hkcu = winreg::RegKey::predef(HKEY_CURRENT_USER);
        if let Ok(path) = hkcu
            .open_subkey(r"Software\Valve\Steam")
            .and_then(|k| k.get_value::<String, _>("SteamPath"))
        {
            roots.push(PathBuf::from(path));
        }
    }
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Ok(base) = std::env::var(var) {
            roots.push(PathBuf::from(base).join("Steam"));
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        roots.push(PathBuf::from(home).join(".local/share/Steam"));
    }
    roots
}

/// Library folders listed in `steamapps/libraryfolders.vdf`, plus the root itself.
pub fn library_folders(steam_root: &Path) -> Vec<PathBuf> {
    let mut out = vec![steam_root.to_path_buf()];
    let vdf = steam_root.join("steamapps").join("libraryfolders.vdf");
    if let Ok(text) = std::fs::read_to_string(vdf) {
        for path in parse_library_paths(&text) {
            let p = PathBuf::from(path);
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// Extracts every `"path" "..."` value from a libraryfolders.vdf file.
pub fn parse_library_paths(vdf: &str) -> Vec<String> {
    vdf.lines()
        .filter_map(|line| {
            let mut parts = line.split('"').filter(|s| !s.trim().is_empty());
            match (parts.next(), parts.next()) {
                (Some(k), Some(v)) if k.eq_ignore_ascii_case("path") => {
                    Some(v.replace("\\\\", "\\"))
                }
                _ => None,
            }
        })
        .collect()
}

/// Looks for `steamapps/common/Rust` in every library of every Steam root.
pub fn find_install(steam_roots: &[PathBuf]) -> Option<PathBuf> {
    steam_roots
        .iter()
        .flat_map(|root| library_folders(root))
        .map(|lib| lib.join("steamapps").join("common").join("Rust"))
        .find(|p| p.is_dir())
}

/// The game's executable inside an install folder.
pub fn client_exe(install: &Path) -> PathBuf {
    install.join(CLIENT_PROCESS)
}

/// The client config file inside an install folder.
pub fn client_cfg(install: &Path) -> PathBuf {
    install.join("cfg").join("client.cfg")
}

#[cfg(test)]
mod tests {
    use super::*;

    const VDF: &str = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"apps" { "228980" "1" }
	}
	"1"
	{
		"path"		"D:\\SteamLibrary"
		"apps" { "252490" "1" }
	}
}"#;

    #[test]
    fn parses_library_paths() {
        assert_eq!(
            parse_library_paths(VDF),
            vec!["C:\\Program Files (x86)\\Steam", "D:\\SteamLibrary"]
        );
    }

    #[test]
    fn finds_install_in_a_secondary_library() {
        let steam = tempfile::tempdir().unwrap();
        let lib = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(steam.path().join("steamapps")).unwrap();
        std::fs::write(
            steam.path().join("steamapps/libraryfolders.vdf"),
            format!("\"path\" \"{}\"", lib.path().display()),
        )
        .unwrap();
        let rust = lib.path().join("steamapps/common/Rust");
        std::fs::create_dir_all(&rust).unwrap();
        assert_eq!(find_install(&[steam.path().to_path_buf()]), Some(rust));
    }
}
