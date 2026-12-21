//! Snapshots, change history and undo.
//!
//! Applying a tweak always follows the same four steps:
//! 1. refuse if the game is running,
//! 2. snapshot the current value into the history,
//! 3. write the new value,
//! 4. read it back; on a mismatch restore the snapshot and fail.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::config_file::ConfigFile;
use crate::tweaks::{Action, Tweak};
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeStatus {
    Active,
    Undone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub id: u64,
    pub tweak_id: String,
    pub target: String,
    pub key: String,
    /// Value before the change; `None` if the key was not set.
    pub before: Option<String>,
    pub after: String,
    /// Unix time in seconds.
    pub applied_at: u64,
    pub status: ChangeStatus,
}

/// Where changes are written. Game config files are handled here; launch
/// options and Windows settings come with the Steam config writer and the
/// elevated helper.
pub trait Target {
    fn read(&self, key: &str) -> Result<Option<String>>;
    fn write(&self, key: &str, value: Option<&str>) -> Result<()>;
    fn name(&self) -> String;
}

pub struct GameConfig {
    pub path: PathBuf,
}

impl Target for GameConfig {
    fn read(&self, key: &str) -> Result<Option<String>> {
        Ok(ConfigFile::load(&self.path)?.get(key).map(str::to_string))
    }

    fn write(&self, key: &str, value: Option<&str>) -> Result<()> {
        let mut cfg = ConfigFile::load(&self.path)?;
        match value {
            Some(v) => cfg.set(key, v),
            None => cfg.remove(key),
        }
        cfg.save(&self.path)
    }

    fn name(&self) -> String {
        self.path.display().to_string()
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct History {
    next_id: u64,
    changes: Vec<Change>,
    #[serde(skip)]
    path: Option<PathBuf>,
}

impl History {
    pub fn load(path: &Path) -> Result<Self> {
        let mut h = match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e.into()),
        };
        h.path = Some(path.to_path_buf());
        Ok(h)
    }

    fn persist(&self) -> Result<()> {
        if let Some(path) = &self.path {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(path, serde_json::to_string_pretty(self)?)?;
        }
        Ok(())
    }

    /// Newest first.
    pub fn changes(&self) -> impl Iterator<Item = &Change> {
        self.changes.iter().rev()
    }

    pub fn apply(
        &mut self,
        tweak: &Tweak,
        target: &dyn Target,
        game_running: bool,
    ) -> Result<Change> {
        if game_running {
            return Err(Error::GameRunning);
        }
        let Action::ConfigValue { key, value } = &tweak.action else {
            return Err(Error::Unsupported(
                "launch options and Windows settings need the helper",
            ));
        };
        let before = target.read(key)?;
        target.write(key, Some(value))?;
        let found = target.read(key)?;
        if found.as_deref() != Some(*value) {
            target.write(key, before.as_deref())?;
            return Err(Error::VerifyFailed {
                key: key.to_string(),
                expected: value.to_string(),
                found,
            });
        }
        self.next_id += 1;
        let change = Change {
            id: self.next_id,
            tweak_id: tweak.id.to_string(),
            target: target.name(),
            key: key.to_string(),
            before,
            after: value.to_string(),
            applied_at: now(),
            status: ChangeStatus::Active,
        };
        self.changes.push(change.clone());
        self.persist()?;
        Ok(change)
    }

    pub fn undo(&mut self, id: u64, target: &dyn Target, game_running: bool) -> Result<Change> {
        if game_running {
            return Err(Error::GameRunning);
        }
        let change = self
            .changes
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or(Error::UnknownChange(id))?;
        if change.status == ChangeStatus::Undone {
            return Err(Error::AlreadyUndone(id));
        }
        target.write(&change.key, change.before.as_deref())?;
        change.status = ChangeStatus::Undone;
        let out = change.clone();
        self.persist()?;
        Ok(out)
    }

    /// Undoes every active change, newest first, so stacked changes to the
    /// same key unwind to the original value.
    pub fn undo_all(&mut self, target: &dyn Target, game_running: bool) -> Result<Vec<Change>> {
        let ids: Vec<u64> = self
            .changes()
            .filter(|c| c.status == ChangeStatus::Active)
            .map(|c| c.id)
            .collect();
        ids.into_iter()
            .map(|id| self.undo(id, target, game_running))
            .collect()
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tweaks;

    fn setup(initial: &str) -> (tempfile::TempDir, GameConfig, History) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cfg/client.cfg");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, initial).unwrap();
        let history = History::load(&dir.path().join("history.json")).unwrap();
        (dir, GameConfig { path }, history)
    }

    #[test]
    fn apply_then_undo_restores_the_file() {
        let original = "// mine\ngrass.distance \"100\"\n";
        let (_dir, target, mut history) = setup(original);
        let tweak = tweaks::find("grass-distance").unwrap();

        let change = history.apply(&tweak, &target, false).unwrap();
        assert_eq!(change.before.as_deref(), Some("100"));
        assert_eq!(
            target.read("grass.distance").unwrap().as_deref(),
            Some("60")
        );

        history.undo(change.id, &target, false).unwrap();
        assert_eq!(std::fs::read_to_string(&target.path).unwrap(), original);
        assert!(matches!(
            history.undo(change.id, &target, false),
            Err(Error::AlreadyUndone(_))
        ));
    }

    #[test]
    fn undo_removes_a_key_that_did_not_exist() {
        let (_dir, target, mut history) = setup("");
        let tweak = tweaks::find("motion-blur").unwrap();
        let change = history.apply(&tweak, &target, false).unwrap();
        assert_eq!(change.before, None);
        history.undo_all(&target, false).unwrap();
        assert_eq!(target.read("effects.motionblur").unwrap(), None);
    }

    #[test]
    fn refuses_while_the_game_runs() {
        let (_dir, target, mut history) = setup("");
        let tweak = tweaks::find("grass-distance").unwrap();
        assert!(matches!(
            history.apply(&tweak, &target, true),
            Err(Error::GameRunning)
        ));
    }

    #[test]
    fn history_survives_a_restart() {
        let (dir, target, mut history) = setup("");
        history
            .apply(&tweaks::find("grass-distance").unwrap(), &target, false)
            .unwrap();
        let reloaded = History::load(&dir.path().join("history.json")).unwrap();
        assert_eq!(reloaded.changes().count(), 1);
    }

    #[test]
    fn windows_tweaks_are_not_supported_yet() {
        let (_dir, target, mut history) = setup("");
        let tweak = tweaks::find("power-plan").unwrap();
        assert!(matches!(
            history.apply(&tweak, &target, false),
            Err(Error::Unsupported(_))
        ));
    }
}
