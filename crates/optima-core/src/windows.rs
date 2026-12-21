//! Windows settings that a normal (non-elevated) user can change:
//! Game Mode and fullscreen optimizations live under HKCU, and switching
//! the active power plan with `powercfg` needs no admin rights.
//!
//! Settings that need admin rights (HKLM, services) will go through the
//! elevated helper; none of those are in the catalog yet.
//!
//! All system access goes through [`Backend`], so the logic is tested on
//! any OS with a fake, and only [`SystemBackend`] touches Windows.

use std::path::PathBuf;

use crate::history::Target;
use crate::tweaks::WindowsSetting;
use crate::{Error, Result};

/// Built-in "High performance" power scheme.
pub const HIGH_PERFORMANCE_SCHEME: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";

pub const GAME_BAR_KEY: &str = r"Software\Microsoft\GameBar";
pub const GAME_MODE_VALUE: &str = "AutoGameModeEnabled";
pub const LAYERS_KEY: &str = r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers";
/// Compatibility layer that turns fullscreen optimizations off for one exe.
pub const DISABLE_FSO_LAYER: &str = "~ DISABLEDXMAXIMIZEDWINDOWEDMODE";

/// Access to the parts of Windows these tweaks touch.
pub trait Backend: Send + Sync {
    /// Reads a value under HKEY_CURRENT_USER as a string (DWORDs as decimal).
    fn hkcu_get(&self, key: &str, name: &str) -> Result<Option<String>>;
    /// Writes (`Some`) or deletes (`None`) a value under HKEY_CURRENT_USER.
    /// `dword` writes a REG_DWORD, otherwise a REG_SZ.
    fn hkcu_set(&self, key: &str, name: &str, value: Option<&str>, dword: bool) -> Result<()>;
    fn active_power_scheme(&self) -> Result<String>;
    fn set_power_scheme(&self, guid: &str) -> Result<()>;
}

/// The key and value a setting writes, as stored in the change history.
pub fn setting_key_value(setting: WindowsSetting) -> Result<(&'static str, &'static str)> {
    match setting {
        WindowsSetting::HighPerformancePowerPlan => Ok(("powerPlan", HIGH_PERFORMANCE_SCHEME)),
        WindowsSetting::GameMode => Ok(("gameMode", "1")),
        WindowsSetting::DisableFullscreenOptimizations => {
            Ok(("fullscreenOptimizations", DISABLE_FSO_LAYER))
        }
        WindowsSetting::PinToCacheCores => Err(Error::Unsupported(
            "CPU affinity is set while the game runs; coming with the helper",
        )),
    }
}

pub struct WindowsTarget<B: Backend> {
    pub backend: B,
    /// RustClient.exe, needed for per-exe compatibility flags.
    pub game_exe: Option<PathBuf>,
}

impl<B: Backend> WindowsTarget<B> {
    fn exe(&self) -> Result<String> {
        self.game_exe
            .as_ref()
            .map(|p| p.display().to_string())
            .ok_or(Error::GameNotFound)
    }
}

impl<B: Backend> Target for WindowsTarget<B> {
    fn read(&self, key: &str) -> Result<Option<String>> {
        match key {
            "powerPlan" => self.backend.active_power_scheme().map(Some),
            "gameMode" => self.backend.hkcu_get(GAME_BAR_KEY, GAME_MODE_VALUE),
            "fullscreenOptimizations" => self.backend.hkcu_get(LAYERS_KEY, &self.exe()?),
            _ => Err(Error::Invalid(format!("unknown Windows setting {key}"))),
        }
    }

    fn write(&self, key: &str, value: Option<&str>) -> Result<()> {
        match key {
            // There is always an active scheme, so undo restores the old GUID.
            "powerPlan" => self.backend.set_power_scheme(
                value.ok_or(Error::Invalid("no power scheme to restore".into()))?,
            ),
            "gameMode" => self
                .backend
                .hkcu_set(GAME_BAR_KEY, GAME_MODE_VALUE, value, true),
            "fullscreenOptimizations" => {
                self.backend
                    .hkcu_set(LAYERS_KEY, &self.exe()?, value, false)
            }
            _ => Err(Error::Invalid(format!("unknown Windows setting {key}"))),
        }
    }

    fn name(&self) -> String {
        "Windows".into()
    }
}

/// The real backend. Off Windows every call reports "unsupported".
#[derive(Default)]
pub struct SystemBackend;

#[cfg(windows)]
impl Backend for SystemBackend {
    fn hkcu_get(&self, key: &str, name: &str) -> Result<Option<String>> {
        use winreg::enums::{RegType, HKEY_CURRENT_USER};
        let hkcu = winreg::RegKey::predef(HKEY_CURRENT_USER);
        let Ok(k) = hkcu.open_subkey(key) else {
            return Ok(None);
        };
        match k.get_raw_value(name) {
            Ok(raw) if raw.vtype == RegType::REG_DWORD => {
                let v: u32 = k.get_value(name)?;
                Ok(Some(v.to_string()))
            }
            Ok(_) => Ok(Some(k.get_value::<String, _>(name)?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn hkcu_set(&self, key: &str, name: &str, value: Option<&str>, dword: bool) -> Result<()> {
        use winreg::enums::HKEY_CURRENT_USER;
        let hkcu = winreg::RegKey::predef(HKEY_CURRENT_USER);
        let (k, _) = hkcu.create_subkey(key)?;
        match value {
            None => match k.delete_value(name) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
                _ => Ok(()),
            },
            Some(v) if dword => {
                let n: u32 = v
                    .parse()
                    .map_err(|_| Error::Invalid(format!("not a number: {v}")))?;
                Ok(k.set_value(name, &n)?)
            }
            Some(v) => Ok(k.set_value(name, &v)?),
        }
    }

    fn active_power_scheme(&self) -> Result<String> {
        let out = powercfg(&["/getactivescheme"])?;
        parse_scheme_guid(&out)
            .ok_or_else(|| Error::Invalid(format!("unexpected powercfg output: {out}")))
    }

    fn set_power_scheme(&self, guid: &str) -> Result<()> {
        powercfg(&["/setactive", guid]).map(|_| ())
    }
}

#[cfg(windows)]
fn powercfg(args: &[&str]) -> Result<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("powercfg")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    if !out.status.success() {
        return Err(Error::Invalid(format!(
            "powercfg failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(not(windows))]
impl Backend for SystemBackend {
    fn hkcu_get(&self, _: &str, _: &str) -> Result<Option<String>> {
        Err(Error::Unsupported("Windows settings need Windows"))
    }
    fn hkcu_set(&self, _: &str, _: &str, _: Option<&str>, _: bool) -> Result<()> {
        Err(Error::Unsupported("Windows settings need Windows"))
    }
    fn active_power_scheme(&self) -> Result<String> {
        Err(Error::Unsupported("Windows settings need Windows"))
    }
    fn set_power_scheme(&self, _: &str) -> Result<()> {
        Err(Error::Unsupported("Windows settings need Windows"))
    }
}

/// Finds the GUID in `powercfg /getactivescheme` output, which is localized
/// except for the GUID itself.
pub fn parse_scheme_guid(output: &str) -> Option<String> {
    output
        .split(|c: char| !(c.is_ascii_hexdigit() || c == '-'))
        .find(|w| w.len() == 36 && w.matches('-').count() == 4)
        .map(str::to_ascii_lowercase)
}

#[cfg(test)]
pub mod fake {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    pub struct FakeBackend {
        pub reg: Mutex<HashMap<(String, String), String>>,
        pub scheme: Mutex<String>,
    }

    impl Backend for FakeBackend {
        fn hkcu_get(&self, key: &str, name: &str) -> Result<Option<String>> {
            Ok(self
                .reg
                .lock()
                .unwrap()
                .get(&(key.into(), name.into()))
                .cloned())
        }
        fn hkcu_set(&self, key: &str, name: &str, value: Option<&str>, _: bool) -> Result<()> {
            let mut reg = self.reg.lock().unwrap();
            match value {
                Some(v) => reg.insert((key.into(), name.into()), v.into()),
                None => reg.remove(&(key.into(), name.into())),
            };
            Ok(())
        }
        fn active_power_scheme(&self) -> Result<String> {
            Ok(self.scheme.lock().unwrap().clone())
        }
        fn set_power_scheme(&self, guid: &str) -> Result<()> {
            *self.scheme.lock().unwrap() = guid.into();
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::FakeBackend;
    use super::*;

    #[test]
    fn parses_localized_powercfg_output() {
        let en = "Power Scheme GUID: 381b4222-f694-41f0-9685-ff5bb260df2e  (Balanced)";
        let ru = "GUID схемы питания: 381B4222-F694-41F0-9685-FF5BB260DF2E  (Сбалансированная)";
        assert_eq!(
            parse_scheme_guid(en).as_deref(),
            Some("381b4222-f694-41f0-9685-ff5bb260df2e")
        );
        assert_eq!(
            parse_scheme_guid(ru).as_deref(),
            Some("381b4222-f694-41f0-9685-ff5bb260df2e")
        );
    }

    #[test]
    fn fullscreen_flag_is_per_exe_and_needs_the_game() {
        let t = WindowsTarget {
            backend: FakeBackend::default(),
            game_exe: Some(r"D:\Rust\RustClient.exe".into()),
        };
        t.write("fullscreenOptimizations", Some(DISABLE_FSO_LAYER))
            .unwrap();
        let reg = t.backend.reg.lock().unwrap();
        assert_eq!(
            reg.get(&(LAYERS_KEY.into(), r"D:\Rust\RustClient.exe".into()))
                .map(String::as_str),
            Some(DISABLE_FSO_LAYER)
        );
        drop(reg);
        let no_game = WindowsTarget {
            backend: FakeBackend::default(),
            game_exe: None,
        };
        assert!(matches!(
            no_game.read("fullscreenOptimizations"),
            Err(Error::GameNotFound)
        ));
    }
}
