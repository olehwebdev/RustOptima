//! Steam launch options for the game, stored in
//! `<steam>/userdata/<account>/config/localconfig.vdf`.
//!
//! The options string is treated as a list of flags (`-flag` or `+convar`),
//! each with an optional value, so we can set or remove one flag and leave
//! everything else the player typed untouched.

use std::path::{Path, PathBuf};

use crate::game::STEAM_APP_ID;
use crate::history::Target;
use crate::{vdf, Error, Result};

/// One flag and the words after it, e.g. `-gc.buffer 4096`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Flag {
    name: String,
    value: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchOptions {
    /// Words before the first flag, kept as they are.
    prefix: String,
    flags: Vec<Flag>,
}

fn is_flag(word: &str) -> bool {
    (word.starts_with('-') || word.starts_with('+'))
        && word.len() > 1
        && !word[1..].starts_with(|c: char| c.is_ascii_digit())
}

impl LaunchOptions {
    pub fn parse(s: &str) -> Self {
        let mut out = Self::default();
        let mut prefix = Vec::new();
        for word in s.split_whitespace() {
            if is_flag(word) {
                out.flags.push(Flag {
                    name: word.to_string(),
                    value: String::new(),
                });
            } else if let Some(last) = out.flags.last_mut() {
                if !last.value.is_empty() {
                    last.value.push(' ');
                }
                last.value.push_str(word);
            } else {
                prefix.push(word);
            }
        }
        out.prefix = prefix.join(" ");
        out
    }

    /// The flag's value; `Some("")` for a flag without one.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.flags
            .iter()
            .find(|f| f.name.eq_ignore_ascii_case(name))
            .map(|f| f.value.as_str())
    }

    pub fn set(&mut self, name: &str, value: Option<&str>) {
        match value {
            None => self.flags.retain(|f| !f.name.eq_ignore_ascii_case(name)),
            Some(v) => match self
                .flags
                .iter_mut()
                .find(|f| f.name.eq_ignore_ascii_case(name))
            {
                Some(f) => f.value = v.to_string(),
                None => self.flags.push(Flag {
                    name: name.to_string(),
                    value: v.to_string(),
                }),
            },
        }
    }
}

impl std::fmt::Display for LaunchOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut parts: Vec<String> = Vec::new();
        if !self.prefix.is_empty() {
            parts.push(self.prefix.clone());
        }
        for flag in &self.flags {
            parts.push(if flag.value.is_empty() {
                flag.name.clone()
            } else {
                format!("{} {}", flag.name, flag.value)
            });
        }
        f.write_str(&parts.join(" "))
    }
}

/// Splits a catalog option like `-gc.buffer 4096` into flag and value.
pub fn split_option(option: &str) -> (&str, &str) {
    let option = option.trim();
    match option.split_once(char::is_whitespace) {
        Some((name, value)) => (name, value.trim()),
        None => (option, ""),
    }
}

fn app_path() -> Vec<String> {
    let mut path: Vec<String> = ["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"]
        .map(String::from)
        .to_vec();
    path.push(STEAM_APP_ID.to_string());
    path.push("LaunchOptions".into());
    path
}

/// The most recently used Steam account's `localconfig.vdf`.
pub fn find_localconfig(steam_root: &Path) -> Option<PathBuf> {
    std::fs::read_dir(steam_root.join("userdata"))
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path().join("config").join("localconfig.vdf"))
        .filter(|p| p.is_file())
        .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
}

/// Writes launch options into `localconfig.vdf`. Steam rewrites this file
/// when it exits, so changes are refused while Steam is running.
pub struct SteamLaunchOptions {
    pub path: PathBuf,
    pub steam_running: bool,
}

impl SteamLaunchOptions {
    fn load(&self) -> Result<(vdf::Obj, LaunchOptions)> {
        let text = std::fs::read_to_string(&self.path)?;
        let doc = vdf::parse(&text).map_err(|e| Error::Invalid(e.to_string()))?;
        let path = app_path();
        let refs: Vec<&str> = path.iter().map(String::as_str).collect();
        let opts = LaunchOptions::parse(doc.get_str(&refs).unwrap_or(""));
        Ok((doc, opts))
    }
}

impl Target for SteamLaunchOptions {
    fn read(&self, key: &str) -> Result<Option<String>> {
        Ok(self.load()?.1.get(key).map(str::to_string))
    }

    fn write(&self, key: &str, value: Option<&str>) -> Result<()> {
        if self.steam_running {
            return Err(Error::SteamRunning);
        }
        let (mut doc, mut opts) = self.load()?;
        opts.set(key, value);
        let path = app_path();
        let refs: Vec<&str> = path.iter().map(String::as_str).collect();
        let s = opts.to_string();
        if s.is_empty() {
            // No flags left: drop the key rather than write `"LaunchOptions" ""`.
            doc.remove_and_prune(&refs);
        } else {
            doc.set_str(&refs, Some(&s));
        }
        let tmp = self.path.with_extension("vdf.rustoptima-tmp");
        std::fs::write(&tmp, vdf::to_string(&doc))?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }

    fn name(&self) -> String {
        self.path.display().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flags_and_values() {
        let o = LaunchOptions::parse("-high +fps.limit 144 -gc.buffer 4096 -window-mode exclusive");
        assert_eq!(o.get("-high"), Some(""));
        assert_eq!(o.get("+fps.limit"), Some("144"));
        assert_eq!(o.get("-window-mode"), Some("exclusive"));
        assert_eq!(o.get("-missing"), None);
    }

    #[test]
    fn set_keeps_other_flags_and_order() {
        let mut o = LaunchOptions::parse("%command% -high -gc.buffer 2048");
        o.set("-gc.buffer", Some("4096"));
        o.set("-nolog", Some(""));
        assert_eq!(o.to_string(), "%command% -high -gc.buffer 4096 -nolog");
        o.set("-high", None);
        assert_eq!(o.to_string(), "%command% -gc.buffer 4096 -nolog");
    }

    #[test]
    fn negative_numbers_are_values() {
        let o = LaunchOptions::parse("+cl.offset -5");
        assert_eq!(o.get("+cl.offset"), Some("-5"));
    }

    #[test]
    fn writes_localconfig_and_refuses_while_steam_runs() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path().join("userdata/123/config/localconfig.vdf");
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        std::fs::write(&cfg, "\"UserLocalConfigStore\"\n{\n}\n").unwrap();
        assert_eq!(find_localconfig(dir.path()), Some(cfg.clone()));

        let target = SteamLaunchOptions {
            path: cfg.clone(),
            steam_running: false,
        };
        target.write("-gc.buffer", Some("4096")).unwrap();
        assert_eq!(target.read("-gc.buffer").unwrap().as_deref(), Some("4096"));
        assert!(std::fs::read_to_string(&cfg)
            .unwrap()
            .contains("\"LaunchOptions\"\t\t\"-gc.buffer 4096\""));

        // Removing the only flag removes the key and the objects we created.
        target.write("-gc.buffer", None).unwrap();
        assert_eq!(
            std::fs::read_to_string(&cfg).unwrap(),
            "\"UserLocalConfigStore\"\n{\n}\n"
        );

        let busy = SteamLaunchOptions {
            path: cfg,
            steam_running: true,
        };
        assert!(matches!(
            busy.write("-gc.buffer", None),
            Err(Error::SteamRunning)
        ));
    }
}
