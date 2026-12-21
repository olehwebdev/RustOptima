//! Snapshots, change history and undo.
//!
//! Applying a tweak always follows the same four steps:
//! 1. refuse if the game is running,
//! 2. snapshot the current value into the history,
//! 3. write the new value,
//! 4. read it back; on a mismatch restore the snapshot and fail.
//!
//! Each change records which [`TargetKind`] it wrote to, so undo goes back
//! to the same place: the game config, Steam launch options or Windows.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::config_file::ConfigFile;
use crate::launch_options::split_option;
use crate::tweaks::{Action, Tweak};
use crate::windows::setting_key_value;
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TargetKind {
    #[default]
    GameConfig,
    LaunchOptions,
    Windows,
}

/// Where a tweak writes, and the key and value it writes there.
pub fn resolve(action: &Action) -> Result<(TargetKind, &'static str, &'static str)> {
    match action {
        Action::ConfigValue { key, value } => Ok((TargetKind::GameConfig, key, value)),
        Action::LaunchOption { option } => {
            let (flag, value) = split_option(option);
            Ok((TargetKind::LaunchOptions, flag, value))
        }
        Action::Windows { setting } => {
            let (key, value) = setting_key_value(*setting)?;
            Ok((TargetKind::Windows, key, value))
        }
    }
}

/// Hands out the target for each kind. The app builds the real ones lazily,
/// so a missing Steam config only fails launch-option tweaks.
pub trait Targets {
    fn get(&self, kind: TargetKind) -> Result<&dyn Target>;
}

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
    #[serde(default)]
    pub target_kind: TargetKind,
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

    /// The value a tweak's key has right now, for the before/after preview.
    pub fn current(tweak: &Tweak, targets: &dyn Targets) -> Result<Option<String>> {
        let (kind, key, _) = resolve(&tweak.action)?;
        targets.get(kind)?.read(key)
    }

    /// Applies a tweak and records it. Returns `None`, recording nothing,
    /// when the target already holds the tweak's value.
    pub fn apply(
        &mut self,
        tweak: &Tweak,
        targets: &dyn Targets,
        game_running: bool,
    ) -> Result<Option<Change>> {
        let (kind, key, value) = resolve(&tweak.action)?;
        self.apply_value(tweak.id, kind, key, value, targets, game_running)
    }

    /// Writes one value with the same snapshot, read-back and record steps
    /// as a tweak. `source_id` names what made the change, such as a tweak
    /// id or `graphics:<setting>`.
    pub fn apply_value(
        &mut self,
        source_id: &str,
        kind: TargetKind,
        key: &str,
        value: &str,
        targets: &dyn Targets,
        game_running: bool,
    ) -> Result<Option<Change>> {
        if game_running {
            return Err(Error::GameRunning);
        }
        let target = targets.get(kind)?;
        let before = target.read(key)?;
        if before
            .as_deref()
            .is_some_and(|b| b.eq_ignore_ascii_case(value))
        {
            // Already set: nothing to change, so nothing to undo later.
            return Ok(None);
        }
        target.write(key, Some(value))?;
        let found = target.read(key)?;
        if found.as_deref() != Some(value) {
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
            tweak_id: source_id.to_string(),
            target_kind: kind,
            target: target.name(),
            key: key.to_string(),
            before,
            after: value.to_string(),
            applied_at: now(),
            status: ChangeStatus::Active,
        };
        self.changes.push(change.clone());
        self.persist()?;
        Ok(Some(change))
    }

    /// Applies several values as one step: if any write fails, the ones
    /// already written in this call are undone before the error is returned.
    pub fn apply_values(
        &mut self,
        values: &[(String, TargetKind, String, String)],
        targets: &dyn Targets,
        game_running: bool,
    ) -> Result<Vec<Change>> {
        if game_running {
            return Err(Error::GameRunning);
        }
        let mut done: Vec<Change> = Vec::new();
        for (source, kind, key, value) in values {
            match self.apply_value(source, *kind, key, value, targets, false) {
                Ok(Some(c)) => done.push(c),
                Ok(None) => {}
                Err(e) => {
                    for c in done.iter().rev() {
                        // Best effort: the original error is the one to report.
                        let _ = self.undo(c.id, targets, false);
                    }
                    return Err(e);
                }
            }
        }
        Ok(done)
    }

    pub fn undo(&mut self, id: u64, targets: &dyn Targets, game_running: bool) -> Result<Change> {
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
        targets
            .get(change.target_kind)?
            .write(&change.key, change.before.as_deref())?;
        change.status = ChangeStatus::Undone;
        let out = change.clone();
        self.persist()?;
        Ok(out)
    }

    /// Undoes every active change, newest first, so stacked changes to the
    /// same key unwind to the original value.
    pub fn undo_all(&mut self, targets: &dyn Targets, game_running: bool) -> Result<Vec<Change>> {
        let ids: Vec<u64> = self
            .changes()
            .filter(|c| c.status == ChangeStatus::Active)
            .map(|c| c.id)
            .collect();
        ids.into_iter()
            .map(|id| self.undo(id, targets, game_running))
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
    use crate::launch_options::SteamLaunchOptions;
    use crate::tweaks;
    use crate::windows::fake::FakeBackend;
    use crate::windows::{WindowsTarget, HIGH_PERFORMANCE_SCHEME};

    const BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";

    struct TestTargets {
        _dir: tempfile::TempDir,
        game: GameConfig,
        steam: SteamLaunchOptions,
        windows: WindowsTarget<FakeBackend>,
    }

    impl Targets for TestTargets {
        fn get(&self, kind: TargetKind) -> Result<&dyn Target> {
            Ok(match kind {
                TargetKind::GameConfig => &self.game,
                TargetKind::LaunchOptions => &self.steam,
                TargetKind::Windows => &self.windows,
            })
        }
    }

    fn setup(initial_cfg: &str) -> (TestTargets, History) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cfg/client.cfg");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, initial_cfg).unwrap();
        let vdf = dir.path().join("localconfig.vdf");
        std::fs::write(&vdf, "\"UserLocalConfigStore\"\n{\n}\n").unwrap();
        let backend = FakeBackend::default();
        *backend.scheme.lock().unwrap() = BALANCED.into();
        let history = History::load(&dir.path().join("history.json")).unwrap();
        let targets = TestTargets {
            game: GameConfig { path },
            steam: SteamLaunchOptions {
                path: vdf,
                steam_running: false,
            },
            windows: WindowsTarget {
                backend,
                game_exe: Some(dir.path().join("RustClient.exe")),
            },
            _dir: dir,
        };
        (targets, history)
    }

    fn tweak(id: &str) -> Tweak {
        tweaks::find(id).unwrap()
    }

    #[test]
    fn apply_then_undo_restores_the_file() {
        let original = "// mine\ngrass.distance \"100\"\n";
        let (t, mut history) = setup(original);
        let change = history
            .apply(&tweak("grass-distance"), &t, false)
            .unwrap()
            .unwrap();
        assert_eq!(change.before.as_deref(), Some("100"));
        assert_eq!(
            t.game.read("grass.distance").unwrap().as_deref(),
            Some("60")
        );

        history.undo(change.id, &t, false).unwrap();
        assert_eq!(std::fs::read_to_string(&t.game.path).unwrap(), original);
        assert!(matches!(
            history.undo(change.id, &t, false),
            Err(Error::AlreadyUndone(_))
        ));
    }

    #[test]
    fn undo_removes_a_key_that_did_not_exist() {
        let (t, mut history) = setup("");
        let change = history
            .apply(&tweak("motion-blur"), &t, false)
            .unwrap()
            .unwrap();
        assert_eq!(change.before, None);
        history.undo_all(&t, false).unwrap();
        assert_eq!(t.game.read("effects.motionblur").unwrap(), None);
    }

    #[test]
    fn refuses_while_the_game_runs() {
        let (t, mut history) = setup("");
        assert!(matches!(
            history.apply(&tweak("grass-distance"), &t, true),
            Err(Error::GameRunning)
        ));
    }

    #[test]
    fn history_survives_a_restart() {
        let (t, mut history) = setup("");
        history
            .apply(&tweak("grass-distance"), &t, false)
            .unwrap()
            .unwrap();
        let reloaded = History::load(&t._dir.path().join("history.json")).unwrap();
        assert_eq!(reloaded.changes().count(), 1);
    }

    #[test]
    fn applying_a_value_that_is_already_set_records_nothing() {
        let (t, mut history) = setup("");
        *t.windows.backend.scheme.lock().unwrap() = HIGH_PERFORMANCE_SCHEME.to_uppercase();
        assert!(history
            .apply(&tweak("power-plan"), &t, false)
            .unwrap()
            .is_none());
        assert_eq!(history.changes().count(), 0);
    }

    #[test]
    fn a_failed_batch_undoes_what_it_already_wrote() {
        let original = "grass.quality \"0\"\r\n";
        let (mut t, mut history) = setup(original);
        t.steam.steam_running = true;
        let batch = vec![
            (
                "graphics:grass-quality".to_string(),
                TargetKind::GameConfig,
                "grass.quality".to_string(),
                "50".to_string(),
            ),
            (
                "x".to_string(),
                TargetKind::LaunchOptions,
                "-gc.buffer".to_string(),
                "4096".to_string(),
            ),
        ];
        assert!(matches!(
            history.apply_values(&batch, &t, false),
            Err(Error::SteamRunning)
        ));
        assert_eq!(std::fs::read_to_string(&t.game.path).unwrap(), original);
        assert!(history.changes().all(|c| c.status == ChangeStatus::Undone));
        // Without the failing value the batch goes through and records it.
        let ok = history.apply_values(&batch[..1], &t, false).unwrap();
        assert_eq!(ok.len(), 1);
        assert_eq!(ok[0].tweak_id, "graphics:grass-quality");
        assert!(matches!(
            history.apply_values(&batch[..1], &t, true),
            Err(Error::GameRunning)
        ));
    }

    #[test]
    fn launch_option_apply_and_undo() {
        let (t, mut history) = setup("");
        let gc = tweak("gc-buffer");
        assert_eq!(History::current(&gc, &t).unwrap(), None);
        let change = history.apply(&gc, &t, false).unwrap().unwrap();
        assert_eq!(change.target_kind, TargetKind::LaunchOptions);
        assert_eq!(History::current(&gc, &t).unwrap().as_deref(), Some("4096"));
        history.undo(change.id, &t, false).unwrap();
        assert_eq!(History::current(&gc, &t).unwrap(), None);
    }

    #[test]
    fn windows_settings_apply_and_undo() {
        let (t, mut history) = setup("");
        let plan = history
            .apply(&tweak("power-plan"), &t, false)
            .unwrap()
            .unwrap();
        assert_eq!(plan.before.as_deref(), Some(BALANCED));
        assert_eq!(
            *t.windows.backend.scheme.lock().unwrap(),
            HIGH_PERFORMANCE_SCHEME
        );
        history
            .apply(&tweak("game-mode"), &t, false)
            .unwrap()
            .unwrap();
        history
            .apply(&tweak("fullscreen-opt"), &t, false)
            .unwrap()
            .unwrap();

        history.undo_all(&t, false).unwrap();
        assert_eq!(*t.windows.backend.scheme.lock().unwrap(), BALANCED);
        assert!(t.windows.backend.reg.lock().unwrap().is_empty());
    }

    #[test]
    fn affinity_is_not_supported_yet() {
        let (t, mut history) = setup("");
        assert!(matches!(
            history.apply(&tweak("cache-cores"), &t, false),
            Err(Error::Unsupported(_))
        ));
    }

    #[test]
    fn old_history_files_default_to_game_config() {
        let json = r#"{"next_id":1,"changes":[{"id":1,"tweakId":"grass-distance","target":"x","key":"grass.distance","before":null,"after":"60","appliedAt":0,"status":"active"}]}"#;
        let h: History = serde_json::from_str(json).unwrap();
        assert_eq!(
            h.changes().next().unwrap().target_kind,
            TargetKind::GameConfig
        );
    }
}
