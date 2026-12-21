use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use optima_core::history::{GameConfig, History, Target, TargetKind, Targets};
use optima_core::launch_options::{find_localconfig, SteamLaunchOptions};
use optima_core::settings::Settings;
use optima_core::windows::{SystemBackend, WindowsTarget};
use optima_core::{game, Error, Result};

pub struct AppState {
    pub data_dir: PathBuf,
    pub settings: Mutex<Settings>,
    pub history: Mutex<History>,
    pub optimizer: Arc<crate::optimizer::Optimizer>,
}

impl AppState {
    pub fn load(data_dir: PathBuf) -> Result<Self> {
        let settings = Settings::load(&data_dir.join("settings.json"))?;
        let history = History::load(&data_dir.join("history.json"))?;
        Ok(Self {
            data_dir,
            settings: Mutex::new(settings),
            history: Mutex::new(history),
            optimizer: Arc::default(),
        })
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
}
