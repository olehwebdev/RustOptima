use std::path::PathBuf;
use std::sync::Mutex;

use optima_core::history::{GameConfig, History};
use optima_core::settings::Settings;
use optima_core::{game, Error, Result};

pub struct AppState {
    pub data_dir: PathBuf,
    pub settings: Mutex<Settings>,
    pub history: Mutex<History>,
}

impl AppState {
    pub fn load(data_dir: PathBuf) -> Result<Self> {
        let settings = Settings::load(&data_dir.join("settings.json"))?;
        let history = History::load(&data_dir.join("history.json"))?;
        Ok(Self {
            data_dir,
            settings: Mutex::new(settings),
            history: Mutex::new(history),
        })
    }

    pub fn settings_path(&self) -> PathBuf {
        self.data_dir.join("settings.json")
    }

    pub fn install_dir(&self) -> Option<PathBuf> {
        let settings = self.settings.lock().unwrap();
        let mut roots: Vec<PathBuf> = settings.steam_root.iter().map(PathBuf::from).collect();
        roots.extend(game::default_steam_roots());
        game::find_install(&roots)
    }

    pub fn game_config(&self) -> Result<GameConfig> {
        let install = self.install_dir().ok_or(Error::GameNotFound)?;
        Ok(GameConfig {
            path: game::client_cfg(&install),
        })
    }
}
