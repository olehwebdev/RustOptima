//! The tweak catalog.
//!
//! This is a small built-in starter catalog so the app works offline. The
//! plan is to ship the real catalog remotely, versioned against game builds,
//! because convar names can change in any wipe update. Every config key
//! below must be checked against the current game build before release.
//!
//! Names and descriptions are not stored here: the UI looks them up by id
//! in its EN/RU/UK translation files.

use serde::Serialize;

/// Where a tweak makes its change. Shown on every tweak card so players can
/// see whether we are only flipping a setting the game already has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    GameConfig,
    LaunchOption,
    Windows,
    InGame,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Action {
    /// A console variable in the game's client config file.
    ConfigValue {
        key: &'static str,
        value: &'static str,
    },
    /// A Steam launch option for the game.
    LaunchOption { option: &'static str },
    /// A Windows setting changed through the elevated helper.
    Windows { setting: WindowsSetting },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WindowsSetting {
    HighPerformancePowerPlan,
    GameMode,
    DisableFullscreenOptimizations,
    PinToCacheCores,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tweak {
    pub id: &'static str,
    pub source: Source,
    pub action: Action,
    pub recommended: bool,
    /// False for quality-of-life tweaks that do not change FPS.
    pub affects_fps: bool,
}

const fn cfg(key: &'static str, value: &'static str) -> Action {
    Action::ConfigValue { key, value }
}

pub fn catalog() -> Vec<Tweak> {
    use Source::*;
    use WindowsSetting::*;
    vec![
        Tweak {
            id: "grass-distance",
            source: GameConfig,
            action: cfg("grass.distance", "60"),
            recommended: true,
            affects_fps: true,
        },
        Tweak {
            id: "gc-buffer",
            source: LaunchOption,
            action: Action::LaunchOption {
                option: "-gc.buffer 4096",
            },
            recommended: true,
            affects_fps: true,
        },
        Tweak {
            id: "power-plan",
            source: Windows,
            action: Action::Windows {
                setting: HighPerformancePowerPlan,
            },
            recommended: true,
            affects_fps: true,
        },
        Tweak {
            id: "cache-cores",
            source: Windows,
            action: Action::Windows {
                setting: PinToCacheCores,
            },
            recommended: false,
            affects_fps: true,
        },
        Tweak {
            id: "motion-blur",
            source: GameConfig,
            action: cfg("effects.motionblur", "False"),
            recommended: false,
            affects_fps: true,
        },
        Tweak {
            id: "server-hitmarker",
            source: InGame,
            action: cfg("client.hitmarker_server", "True"),
            recommended: false,
            affects_fps: false,
        },
        Tweak {
            id: "fullscreen-opt",
            source: Windows,
            action: Action::Windows {
                setting: DisableFullscreenOptimizations,
            },
            recommended: false,
            affects_fps: true,
        },
        Tweak {
            id: "game-mode",
            source: Windows,
            action: Action::Windows { setting: GameMode },
            recommended: false,
            affects_fps: true,
        },
    ]
}

pub fn find(id: &str) -> Option<Tweak> {
    catalog().into_iter().find(|t| t.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique() {
        let mut ids: Vec<_> = catalog().iter().map(|t| t.id).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n);
    }
}
