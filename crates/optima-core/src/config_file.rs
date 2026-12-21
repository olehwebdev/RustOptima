//! Reader and writer for the game's console-variable config files
//! (`cfg/client.cfg` and friends), where each line is `name "value"`.
//!
//! Lines we do not change are written back byte for byte, and the file keeps
//! its line endings (CRLF or LF) and its final newline, so applying a tweak
//! and undoing it restores the original file exactly.

use std::fs;
use std::path::Path;

use crate::Result;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Line {
    /// `original` is the line as read and the value it held; the line is
    /// written back as read whenever the value matches it again.
    Entry {
        key: String,
        value: String,
        original: Option<(String, String)>,
    },
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigFile {
    lines: Vec<Line>,
    eol: &'static str,
    final_newline: bool,
}

impl Default for ConfigFile {
    fn default() -> Self {
        Self {
            lines: Vec::new(),
            eol: DEFAULT_EOL,
            final_newline: true,
        }
    }
}

/// Line ending for new files: the game is Windows-only.
const DEFAULT_EOL: &str = "\r\n";

impl ConfigFile {
    pub fn parse(text: &str) -> Self {
        if text.is_empty() {
            return Self::default();
        }
        let eol = if text.contains("\r\n") {
            "\r\n"
        } else if text.contains('\n') {
            "\n"
        } else {
            DEFAULT_EOL
        };
        let lines = text.lines().map(parse_line).collect();
        Self {
            lines,
            eol,
            final_newline: text.ends_with('\n'),
        }
    }

    /// Reads a config file; a missing file is treated as empty.
    pub fn load(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => Ok(Self::parse(&text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        // Write to a temp file first so a crash never leaves a half-written config.
        let tmp = path.with_extension("cfg.rustoptima-tmp");
        fs::write(&tmp, self.to_string())?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Every `key "value"` entry, in file order.
    pub fn entries(&self) -> impl Iterator<Item = (&str, &str)> {
        self.lines.iter().filter_map(|l| match l {
            Line::Entry { key, value, .. } => Some((key.as_str(), value.as_str())),
            Line::Other(_) => None,
        })
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.lines.iter().rev().find_map(|l| match l {
            Line::Entry { key: k, value, .. } if k.eq_ignore_ascii_case(key) => {
                Some(value.as_str())
            }
            _ => None,
        })
    }

    /// Sets `key` to `value`, replacing the last existing entry or appending one.
    pub fn set(&mut self, key: &str, value: &str) {
        for line in self.lines.iter_mut().rev() {
            if let Line::Entry {
                key: k, value: v, ..
            } = line
            {
                if k.eq_ignore_ascii_case(key) {
                    *v = value.to_string();
                    return;
                }
            }
        }
        self.lines.push(Line::Entry {
            key: key.to_string(),
            value: value.to_string(),
            original: None,
        });
    }

    /// Removes every entry for `key`. Used to undo a value that did not exist before.
    pub fn remove(&mut self, key: &str) {
        self.lines
            .retain(|l| !matches!(l, Line::Entry { key: k, .. } if k.eq_ignore_ascii_case(key)));
    }
}

impl std::fmt::Display for ConfigFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let last = self.lines.len().saturating_sub(1);
        for (i, line) in self.lines.iter().enumerate() {
            match line {
                Line::Entry {
                    original: Some((raw, was)),
                    value,
                    ..
                } if value == was => f.write_str(raw)?,
                Line::Other(raw) => f.write_str(raw)?,
                Line::Entry { key, value, .. } => write!(f, "{key} \"{value}\"")?,
            }
            if i < last || self.final_newline {
                f.write_str(self.eol)?;
            }
        }
        Ok(())
    }
}

fn parse_line(raw: &str) -> Line {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with('#') {
        return Line::Other(raw.to_string());
    }
    let Some((key, rest)) = trimmed.split_once(char::is_whitespace) else {
        return Line::Other(raw.to_string());
    };
    let rest = rest.trim();
    let value = rest
        .strip_prefix('"')
        .and_then(|r| r.strip_suffix('"'))
        .unwrap_or(rest);
    Line::Entry {
        key: key.to_string(),
        value: value.to_string(),
        original: Some((raw.to_string(), value.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str =
        "// comment\ngrass.distance \"100\"\ngraphics.vsync \"1\"\n\nfps.limit 144\n";

    #[test]
    fn reads_quoted_and_bare_values() {
        let cfg = ConfigFile::parse(SAMPLE);
        assert_eq!(cfg.get("grass.distance"), Some("100"));
        assert_eq!(cfg.get("FPS.LIMIT"), Some("144"));
        assert_eq!(cfg.get("missing"), None);
    }

    #[test]
    fn set_replaces_in_place_and_keeps_other_lines() {
        let mut cfg = ConfigFile::parse(SAMPLE);
        cfg.set("grass.distance", "60");
        let out = cfg.to_string();
        assert!(out.starts_with("// comment\ngrass.distance \"60\"\n"));
        assert!(out.contains("graphics.vsync \"1\""));
    }

    #[test]
    fn set_appends_and_remove_deletes() {
        let mut cfg = ConfigFile::parse(SAMPLE);
        cfg.set("new.key", "1");
        assert_eq!(cfg.get("new.key"), Some("1"));
        cfg.remove("new.key");
        assert_eq!(cfg.get("new.key"), None);
    }

    #[test]
    fn untouched_files_round_trip_byte_for_byte() {
        for text in [
            SAMPLE,
            "a \"1\"\r\nfps.limit 144\r\n\r\n// x\r\n",
            "a  \"1\"\r\nb 2",
            "",
        ] {
            assert_eq!(ConfigFile::parse(text).to_string(), text);
        }
    }

    #[test]
    fn crlf_is_kept_when_a_value_changes_and_undo_restores_exactly() {
        let original = "grass.distance  100\r\nfps.limit 144\r\n";
        let mut cfg = ConfigFile::parse(original);
        cfg.set("grass.distance", "60");
        cfg.set("new.key", "1");
        assert_eq!(
            cfg.to_string(),
            "grass.distance \"60\"\r\nfps.limit 144\r\nnew.key \"1\"\r\n"
        );
        cfg.set("grass.distance", "100");
        cfg.remove("new.key");
        assert_eq!(cfg.to_string(), original);
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cfg/client.cfg");
        let mut cfg = ConfigFile::load(&path).unwrap();
        cfg.set("grass.distance", "60");
        cfg.save(&path).unwrap();
        assert_eq!(
            ConfigFile::load(&path).unwrap().get("grass.distance"),
            Some("60")
        );
    }
}
