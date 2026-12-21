//! Saving the app's own JSON files so a crash can't leave a half-written one,
//! and reading them so a damaged one never stops the app from starting.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::Result;

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

/// The previous good version of a file, kept by [`save`].
fn backup_path(path: &Path) -> PathBuf {
    sibling(path, ".bak")
}

/// Writes `value` to a temp file, flushes it to disk and renames it over
/// `path`, so `path` always holds either the old or the new version. The old
/// version stays next to it as a backup.
pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(value)?;
    let tmp = sibling(path, ".tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    drop(f);
    if path.is_file() {
        // Best effort: a missing backup is no reason to refuse the save.
        let _ = std::fs::copy(path, backup_path(path));
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// What [`load`] found.
#[derive(Debug)]
pub struct Loaded<T> {
    pub value: T,
    /// Set when the file was damaged: where the damaged copy was moved.
    pub damaged: Option<PathBuf>,
}

/// Reads a file written by [`save`]. A missing file gives the default. A
/// damaged one is set aside, never deleted, and the backup is used, or the
/// default when there is no readable backup.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> Result<Loaded<T>> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Loaded {
                value: T::default(),
                damaged: None,
            })
        }
        Err(e) => return Err(e.into()),
    };
    if let Ok(value) = serde_json::from_slice(&bytes) {
        return Ok(Loaded {
            value,
            damaged: None,
        });
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let aside = sibling(path, &format!(".damaged-{now}"));
    std::fs::rename(path, &aside)?;
    let value = std::fs::read(backup_path(path))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    Ok(Loaded {
        value,
        damaged: Some(aside),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_file_falls_back_to_the_backup_and_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.json");
        assert_eq!(load::<Vec<u32>>(&path).unwrap().value, Vec::<u32>::new());
        save(&path, &vec![1u32]).unwrap();
        save(&path, &vec![1u32, 2]).unwrap();
        assert_eq!(load::<Vec<u32>>(&path).unwrap().value, [1, 2]);

        std::fs::write(&path, "[1, 2, ").unwrap();
        let l = load::<Vec<u32>>(&path).unwrap();
        assert_eq!(l.value, [1]);
        assert_eq!(
            std::fs::read_to_string(l.damaged.unwrap()).unwrap(),
            "[1, 2, "
        );
    }

    #[test]
    fn a_damaged_file_without_a_backup_gives_the_default() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.json");
        std::fs::write(&path, [0xff, 0x00]).unwrap();
        let l = load::<Vec<u32>>(&path).unwrap();
        assert!(l.value.is_empty() && l.damaged.is_some());
    }
}
