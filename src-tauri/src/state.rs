use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use optima_core::activity::Activity;
use optima_core::history::{Change, GameConfig, History, Target, TargetKind, Targets, UndoReport};
use optima_core::launch_options::{find_localconfig, SteamLaunchOptions};
use optima_core::session::Control;
use optima_core::settings::Settings;
use optima_core::windows::{SystemBackend, WindowsTarget};
use optima_core::{game, Error, Result};
use serde::Serialize;

/// What happened while the app started that the player should know about.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupNotice {
    /// Changes an auto-optimize run was testing when the app closed.
    pub interrupted: UndoReport,
    /// Where a damaged history file was moved.
    pub damaged_history: Option<String>,
}

pub struct AppState {
    pub data_dir: PathBuf,
    pub settings: Mutex<Settings>,
    pub history: Mutex<History>,
    pub optimizer: Arc<Control>,
    /// Claimed by whatever records or changes settings right now.
    pub activity: Activity,
    pub notice: Mutex<StartupNotice>,
}

impl AppState {
    pub fn load(data_dir: PathBuf) -> Result<Self> {
        let settings = Settings::load(&data_dir.join("settings.json"))?;
        let history = History::load(&data_dir.join("history.json"))?;
        let notice = StartupNotice {
            damaged_history: history.damaged.as_ref().map(|p| p.display().to_string()),
            ..Default::default()
        };
        let state = Self {
            data_dir,
            settings: Mutex::new(settings),
            history: Mutex::new(history),
            optimizer: Arc::default(),
            activity: Activity::default(),
            notice: Mutex::new(notice),
        };
        state.undo_interrupted();
        Ok(state)
    }

    /// Undoes changes that an auto-optimize run was still testing when the
    /// app closed. Ones that can't be undone now, because Rust is running,
    /// stay in the history and are tried again at the next start.
    fn undo_interrupted(&self) {
        let mut history = self.history.lock().unwrap();
        if !history.changes().any(|c| c.trial) {
            return;
        }
        let targets = self.targets();
        self.notice.lock().unwrap().interrupted =
            history.undo_trials(&targets, game::is_game_running());
    }

    pub fn settings_path(&self) -> PathBuf {
        self.data_dir.join("settings.json")
    }

    fn steam_roots(&self) -> Vec<PathBuf> {
        let settings = self.settings.lock().unwrap();
        let mut roots: Vec<PathBuf> = settings.steam_root.iter().map(PathBuf::from).collect();
        roots.extend(game::default_steam_roots());
        roots
    }

    pub fn install_dir(&self) -> Option<PathBuf> {
        game::find_install(&self.steam_roots())
    }

    /// Builds the write targets for one command. A missing game or Steam
    /// config only fails the tweaks that need it.
    pub fn targets(&self) -> AppTargets {
        let install = self.install_dir();
        let localconfig = self
            .steam_roots()
            .iter()
            .find_map(|root| find_localconfig(root));
        AppTargets {
            game: install.as_ref().map(|i| GameConfig {
                path: game::client_cfg(i),
            }),
            steam: localconfig.map(|path| SteamLaunchOptions {
                path,
                steam_running: game::is_steam_running(),
            }),
            windows: WindowsTarget {
                backend: SystemBackend,
                game_exe: install.as_ref().map(|i| game::client_exe(i)),
            },
        }
    }
}

pub struct AppTargets {
    game: Option<GameConfig>,
    steam: Option<SteamLaunchOptions>,
    windows: WindowsTarget<SystemBackend>,
}

impl Targets for AppTargets {
    fn get(&self, kind: TargetKind) -> Result<&dyn Target> {
        match kind {
            TargetKind::GameConfig => self
                .game
                .as_ref()
                .map(|t| t as &dyn Target)
                .ok_or(Error::GameNotFound),
            TargetKind::LaunchOptions => self
                .steam
                .as_ref()
                .map(|t| t as &dyn Target)
                .ok_or(Error::SteamConfigNotFound),
            TargetKind::Windows => Ok(&self.windows),
        }
    }

    /// The file the change was made in. After a switch to another Steam
    /// account that is not the current one. A game that was moved to
    /// another library took its config along, so that falls back to where
    /// the game is now.
    fn for_change<'a>(&'a self, change: &Change) -> Result<Box<dyn Target + 'a>> {
        let path = PathBuf::from(&change.target);
        match change.target_kind {
            TargetKind::GameConfig if path.is_file() => Ok(Box::new(GameConfig { path })),
            TargetKind::LaunchOptions if path.is_file() => Ok(Box::new(SteamLaunchOptions {
                path,
                steam_running: game::is_steam_running(),
            })),
            TargetKind::LaunchOptions => Err(Error::SteamConfigNotFound),
            kind => Ok(Box::new(self.get(kind)?)),
        }
    }
}
