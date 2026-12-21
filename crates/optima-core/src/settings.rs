//! User settings, stored as JSON in the app's data folder.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::Result;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    Ru,
    Uk,
}

/// Labs tools automate input inside the game, which Easy Anti-Cheat may
/// treat as suspicious. They ship built but switched off, and each one
/// shows a ban-risk warning before it can be turned on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Labs {
    pub tattoo_painter: bool,
    pub stream_drops: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub language: Language,
    pub labs: Labs,
    /// Steam root picked by the user, when auto-detection fails.
    pub steam_root: Option<String>,
}

impl Settings {
    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => Ok(serde_json::from_str(&text)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self)?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labs_are_off_by_default() {
        let s = Settings::default();
        assert!(!s.labs.tattoo_painter && !s.labs.stream_drops);
        // An old or partial settings file also keeps them off.
        let s: Settings = serde_json::from_str(r#"{"language":"uk"}"#).unwrap();
        assert_eq!(s.language, Language::Uk);
        assert_eq!(s.labs, Labs::default());
    }
}
