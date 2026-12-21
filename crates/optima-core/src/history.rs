//! Snapshots, change history and undo.
//!
//! Applying a tweak always follows the same four steps:
//! 1. refuse if the game is running,
//! 2. snapshot the current value and save it to the history file,
//! 3. write the new value,
//! 4. read it back; on a mismatch restore the snapshot and fail.
//!
//! The snapshot is on disk before anything is written, so a crash at any
//! point leaves a change that can still be undone.
//!
//! Each change records which [`TargetKind`] and file it wrote to, so undo
//! goes back to the same place, even after a switch to another Steam account.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::config_file::ConfigFile;
use crate::launch_options::split_option;
use crate::store;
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

    /// The place `change` was written to, for undo. The default is the
    /// current target of that kind; the app returns the recorded file.
    fn for_change<'a>(&'a self, change: &Change) -> Result<Box<dyn Target + 'a>> {
        Ok(Box::new(self.get(change.target_kind)?))
    }
}

impl<T: Target + ?Sized> Target for &T {
    fn read(&self, key: &str) -> Result<Option<String>> {
        (**self).read(key)
    }
    fn write(&self, key: &str, value: Option<&str>) -> Result<()> {
        (**self).write(key, value)
    }
    fn name(&self) -> String {
        (**self).name()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeStatus {
    /// Saved to the history, but the write is not confirmed yet. Only seen
    /// in the file after a crash; loading turns it into `Active`, because
    /// the value may have been written and undoing it is safe either way.
    Pending,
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
    /// Applied by auto-optimize and not judged yet. Left set by a run that
    /// was cut short, so the next start of the app undoes the change.
    #[serde(default)]
    pub trial: bool,
}

impl Change {
    /// Whether both changes wrote the same setting in the same place.
    fn same_setting(&self, other: &Change) -> bool {
        self.target_kind == other.target_kind
            && self.target == other.target
            && self.key.eq_ignore_ascii_case(&other.key)
    }
}

/// A change that could not be undone, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoFailure {
    pub change: Change,
    pub error: String,
}

/// Result of undoing several changes: one failure doesn't stop the rest.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoReport {
    pub undone: Vec<Change>,
    pub failed: Vec<UndoFailure>,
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

/// One value to write: what asked for it, where, the key and the value.
pub type Write = (String, TargetKind, String, String);

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct History {
    next_id: u64,
    changes: Vec<Change>,
    #[serde(skip)]
    path: Option<PathBuf>,
    /// Where a damaged history file was moved on load, if there was one.
    #[serde(skip)]
    pub damaged: Option<PathBuf>,
}

impl History {
    pub fn load(path: &Path) -> Result<Self> {
        let loaded = store::load::<Self>(path)?;
        let mut h = loaded.value;
        for c in &mut h.changes {
            if c.status == ChangeStatus::Pending {
                c.status = ChangeStatus::Active;
            }
        }
        h.path = Some(path.to_path_buf());
        h.damaged = loaded.damaged;
        Ok(h)
    }

    fn persist(&self) -> Result<()> {
        match &self.path {
            Some(path) => store::save(path, self),
            None => Ok(()),
        }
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
        self.write_value(source_id, kind, key, value, targets, game_running, false)
    }

    #[allow(clippy::too_many_arguments)]
    fn write_value(
        &mut self,
        source_id: &str,
        kind: TargetKind,
        key: &str,
        value: &str,
        targets: &dyn Targets,
        game_running: bool,
        trial: bool,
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
        // Save the snapshot first. If that fails, nothing has been written.
        self.next_id += 1;
        let id = self.next_id;
        self.changes.push(Change {
            id,
            tweak_id: source_id.to_string(),
            target_kind: kind,
            target: target.name(),
            key: key.to_string(),
            before: before.clone(),
            after: value.to_string(),
            applied_at: now(),
            status: ChangeStatus::Pending,
            trial,
        });
        if let Err(e) = self.persist() {
            self.changes.pop();
            return Err(e);
        }

        let written = target.write(key, Some(value)).and_then(|_| {
            let found = target.read(key)?;
            if found.as_deref() == Some(value) {
                return Ok(());
            }
            Err(Error::VerifyFailed {
                key: key.to_string(),
                expected: value.to_string(),
                found,
            })
        });
        if let Err(e) = written {
            // Drop the record only once the old value is known to be back;
            // otherwise keep it, so the change can be undone from History.
            let restored = match target.read(key) {
                Ok(now) if now == before => true,
                _ => target.write(key, before.as_deref()).is_ok(),
            };
            if restored {
                self.changes.pop();
            } else if let Some(c) = self.changes.last_mut() {
                c.status = ChangeStatus::Active;
            }
            let _ = self.persist();
            return Err(e);
        }
        let last = self.changes.len() - 1;
        self.changes[last].status = ChangeStatus::Active;
        // If this save fails the file still says `Pending`, which loads as
        // `Active`, so the change is applied and undoable either way.
        let _ = self.persist();
        Ok(Some(self.changes[last].clone()))
    }

    /// Applies several values as one step: if any write fails, the ones
    /// already written in this call are undone before the error is returned.
    pub fn apply_values(
        &mut self,
        values: &[Write],
        targets: &dyn Targets,
        game_running: bool,
    ) -> Result<Vec<Change>> {
        self.write_values(values, targets, game_running, false)
    }

    /// Like [`Self::apply_values`], but marks the changes as being tested
    /// until [`Self::set_trial`] clears it.
    pub fn apply_trial(
        &mut self,
        values: &[Write],
        targets: &dyn Targets,
        game_running: bool,
    ) -> Result<Vec<Change>> {
        self.write_values(values, targets, game_running, true)
    }

    fn write_values(
        &mut self,
        values: &[Write],
        targets: &dyn Targets,
        game_running: bool,
        trial: bool,
    ) -> Result<Vec<Change>> {
        if game_running {
            return Err(Error::GameRunning);
        }
        let mut done: Vec<Change> = Vec::new();
        for (source, kind, key, value) in values {
            match self.write_value(source, *kind, key, value, targets, false, trial) {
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

    /// Undoes one change. When a newer change to the same setting is still
    /// active, its value stays in place and it takes over the older
    /// snapshot, so undoing it later goes back to the original.
    ///
    /// Only Windows settings can be undone while the game runs: Rust
    /// rewrites its config when it exits.
    pub fn undo(&mut self, id: u64, targets: &dyn Targets, game_running: bool) -> Result<Change> {
        let i = self
            .changes
            .iter()
            .position(|c| c.id == id)
            .ok_or(Error::UnknownChange(id))?;
        let change = self.changes[i].clone();
        if change.status == ChangeStatus::Undone {
            return Err(Error::AlreadyUndone(id));
        }
        let newer = (i + 1..self.changes.len()).find(|&j| {
            self.changes[j].status != ChangeStatus::Undone && self.changes[j].same_setting(&change)
        });
        match newer {
            Some(j) => self.changes[j].before = change.before.clone(),
            None => {
                if game_running && change.target_kind != TargetKind::Windows {
                    return Err(Error::GameRunning);
                }
                targets
                    .for_change(&change)?
                    .write(&change.key, change.before.as_deref())?;
            }
        }
        self.changes[i].status = ChangeStatus::Undone;
        self.changes[i].trial = false;
        let out = self.changes[i].clone();
        self.persist()?;
        Ok(out)
    }

    /// Undoes the given changes, newest first. Ones that are already undone
    /// are skipped, and one that fails doesn't stop the others.
    pub fn undo_many(
        &mut self,
        ids: &[u64],
        targets: &dyn Targets,
        game_running: bool,
    ) -> UndoReport {
        let changes: Vec<Change> = self
            .changes()
            .filter(|c| c.status != ChangeStatus::Undone && ids.contains(&c.id))
            .cloned()
            .collect();
        let mut out = UndoReport::default();
        for change in changes {
            match self.undo(change.id, targets, game_running) {
                Ok(c) => out.undone.push(c),
                Err(e) => out.failed.push(UndoFailure {
                    change,
                    error: e.to_string(),
                }),
            }
        }
        out
    }

    /// Undoes every active change.
    pub fn undo_all(&mut self, targets: &dyn Targets, game_running: bool) -> UndoReport {
        let ids: Vec<u64> = self.changes.iter().map(|c| c.id).collect();
        self.undo_many(&ids, targets, game_running)
    }

    /// Marks changes as being tested (`true`) or kept (`false`).
    pub fn set_trial(&mut self, ids: &[u64], trial: bool) -> Result<()> {
        for c in &mut self.changes {
            if ids.contains(&c.id) {
                c.trial = trial;
            }
        }
        self.persist()
    }

    /// Undoes changes a cut-short auto-optimize run was still testing.
    pub fn undo_trials(&mut self, targets: &dyn Targets, game_running: bool) -> UndoReport {
        let ids: Vec<u64> = self
            .changes
            .iter()
            .filter(|c| c.trial)
            .map(|c| c.id)
            .collect();
        self.undo_many(&ids, targets, game_running)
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
        assert!(history.undo_all(&t, false).failed.is_empty());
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

        assert!(history.undo_all(&t, false).failed.is_empty());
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

    const GRASS: &str = "grass.quality";

    fn set(h: &mut History, t: &TestTargets, value: &str) -> u64 {
        h.apply_value("t", TargetKind::GameConfig, GRASS, value, t, false)
            .unwrap()
            .unwrap()
            .id
    }

    #[test]
    fn undoing_in_any_order_ends_at_the_original() {
        for order in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ] {
            let (t, mut h) = setup("grass.quality \"100\"\n");
            let ids = [
                set(&mut h, &t, "50"),
                set(&mut h, &t, "20"),
                set(&mut h, &t, "0"),
            ];
            for i in order {
                h.undo(ids[i], &t, false).unwrap();
            }
            assert_eq!(
                t.game.read(GRASS).unwrap().as_deref(),
                Some("100"),
                "{order:?}"
            );
        }
    }

    #[test]
    fn undoing_an_older_change_keeps_the_newer_value() {
        let (t, mut h) = setup("grass.quality \"100\"\n");
        let first = set(&mut h, &t, "50");
        set(&mut h, &t, "0");
        h.undo(first, &t, false).unwrap();
        assert_eq!(t.game.read(GRASS).unwrap().as_deref(), Some("0"));
    }

    #[test]
    fn undo_all_carries_on_past_a_change_it_cannot_undo() {
        let (mut t, mut h) = setup("grass.distance \"100\"\n");
        h.apply(&tweak("grass-distance"), &t, false).unwrap();
        h.apply(&tweak("power-plan"), &t, false).unwrap();
        h.apply(&tweak("gc-buffer"), &t, false).unwrap();
        t.steam.steam_running = true;
        let r = h.undo_all(&t, false);
        assert_eq!(r.undone.len(), 2);
        assert_eq!(r.failed.len(), 1);
        assert_eq!(r.failed[0].change.tweak_id, "gc-buffer");
        assert_eq!(
            t.game.read("grass.distance").unwrap().as_deref(),
            Some("100")
        );
        // With Steam closed, a second try undoes what is left.
        t.steam.steam_running = false;
        assert_eq!(h.undo_all(&t, false).undone.len(), 1);
    }

    #[test]
    fn windows_settings_can_be_undone_while_the_game_runs() {
        let (t, mut h) = setup("grass.distance \"100\"\n");
        h.apply(&tweak("grass-distance"), &t, false).unwrap();
        h.apply(&tweak("power-plan"), &t, false).unwrap();
        let r = h.undo_all(&t, true);
        assert_eq!(r.undone[0].tweak_id, "power-plan");
        assert_eq!(r.failed[0].change.tweak_id, "grass-distance");
    }

    /// Fails or lies about writes, and looks at the history file while a
    /// write is going on.
    struct Probe {
        value: std::cell::RefCell<Option<String>>,
        history_file: PathBuf,
        seen: std::cell::RefCell<String>,
        drops_writes: bool,
    }

    impl Target for Probe {
        fn read(&self, _: &str) -> Result<Option<String>> {
            Ok(self.value.borrow().clone())
        }
        fn write(&self, _: &str, value: Option<&str>) -> Result<()> {
            *self.seen.borrow_mut() =
                std::fs::read_to_string(&self.history_file).unwrap_or_default();
            if !self.drops_writes {
                *self.value.borrow_mut() = value.map(str::to_string);
            }
            Ok(())
        }
        fn name(&self) -> String {
            "probe".into()
        }
    }

    impl Targets for Probe {
        fn get(&self, _: TargetKind) -> Result<&dyn Target> {
            Ok(self)
        }
    }

    fn probe(dir: &Path, drops_writes: bool) -> (Probe, History) {
        let file = dir.join("history.json");
        let h = History::load(&file).unwrap();
        let p = Probe {
            value: std::cell::RefCell::new(Some("old".into())),
            history_file: file,
            seen: Default::default(),
            drops_writes,
        };
        (p, h)
    }

    #[test]
    fn the_snapshot_is_saved_before_the_write_and_survives_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        let (p, mut h) = probe(dir.path(), false);
        h.apply_value("t", TargetKind::GameConfig, "k", "new", &p, false)
            .unwrap();
        let during = p.seen.borrow().clone();
        assert!(during.contains("\"pending\"") && during.contains("\"old\""));

        // A crash right after the write leaves that file; it can be undone.
        std::fs::write(&p.history_file, during).unwrap();
        let mut h = History::load(&p.history_file).unwrap();
        assert_eq!(h.undo_all(&p, false).undone.len(), 1);
        assert_eq!(p.value.borrow().as_deref(), Some("old"));
    }

    #[test]
    fn a_write_that_does_not_stick_leaves_no_record() {
        let dir = tempfile::tempdir().unwrap();
        let (p, mut h) = probe(dir.path(), true);
        assert!(matches!(
            h.apply_value("t", TargetKind::GameConfig, "k", "new", &p, false),
            Err(Error::VerifyFailed { .. })
        ));
        assert_eq!(h.changes().count(), 0);
        assert_eq!(History::load(&p.history_file).unwrap().changes().count(), 0);
    }

    #[test]
    fn a_damaged_history_file_does_not_stop_loading() {
        let (t, mut h) = setup("grass.quality \"100\"\n");
        set(&mut h, &t, "50");
        let file = t._dir.path().join("history.json");
        std::fs::write(&file, "{\"next_id\": 3, \"chan").unwrap();
        let mut h = History::load(&file).unwrap();
        assert!(h.damaged.is_some());
        // The backup still knows about the change.
        assert_eq!(h.undo_all(&t, false).undone.len(), 1);
        assert_eq!(t.game.read(GRASS).unwrap().as_deref(), Some("100"));
    }

    #[test]
    fn only_changes_still_on_trial_are_undone_after_a_cut_short_run() {
        let (t, mut h) = setup("grass.quality \"100\"\ntree.quality \"200\"\n");
        let kept = set(&mut h, &t, "50");
        let tested = h
            .apply_value("t", TargetKind::GameConfig, "tree.quality", "50", &t, false)
            .unwrap()
            .unwrap()
            .id;
        h.set_trial(&[kept, tested], true).unwrap();
        h.set_trial(&[kept], false).unwrap();
        let mut h = History::load(&t._dir.path().join("history.json")).unwrap();
        let r = h.undo_trials(&t, false);
        assert_eq!(r.undone.iter().map(|c| c.id).collect::<Vec<_>>(), [tested]);
        assert_eq!(t.game.read(GRASS).unwrap().as_deref(), Some("50"));
        assert!(h.undo_trials(&t, false).undone.is_empty());
    }
}
