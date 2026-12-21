use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("the game is running; close Rust before applying this change")]
    GameRunning,
    #[error(
        "Steam is running; close Steam first, or it will overwrite launch options when it exits"
    )]
    SteamRunning,
    #[error("Steam's user config (localconfig.vdf) was not found")]
    SteamConfigNotFound,
    #[error("{0}")]
    Invalid(String),
    #[error("the Rust install folder was not found")]
    GameNotFound,
    #[error("unknown tweak: {0}")]
    UnknownTweak(String),
    #[error("unknown change: {0}")]
    UnknownChange(u64),
    #[error("change {0} was already undone")]
    AlreadyUndone(u64),
    #[error("this kind of tweak is not supported yet: {0}")]
    Unsupported(&'static str),
    #[error("value check failed after writing {key}: expected {expected:?}, found {found:?}")]
    VerifyFailed {
        key: String,
        expected: String,
        found: Option<String>,
    },
    #[error("auto-optimize or a benchmark is running; wait for it to finish or stop it first")]
    Busy,
    #[error("Rust was in the background for most of the recording")]
    NotFocused,
    #[error("FPS is held at {0:.0}, so a gain can't be measured; raise or remove the FPS limit and turn off V-Sync")]
    FpsCapped(f64),
    #[error("stopped")]
    Cancelled,
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

impl serde::Serialize for Error {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}
