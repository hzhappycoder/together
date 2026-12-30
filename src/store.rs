//! Per-task snapshots keep unrelated conversations out of the write path.
mod agents;
mod migration;
mod profile;
mod snapshots;

pub use crate::platform::executable;
pub(crate) use migration::Migration;
pub use profile::{AgentDefaults, Layout, Profile};

use anyhow::{Context, Result};
#[cfg(unix)]
use std::os::unix::fs::DirBuilderExt;
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};

pub struct Store {
    pub root: PathBuf,
    guard: File,
    #[cfg(test)]
    pub(crate) writes: snapshots::WriteProbe,
}

impl Drop for Store {
    fn drop(&mut self) {
        // A child may briefly inherit the descriptor at startup. Explicitly release this
        // instance's lock when the store closes.
        let _ = self.guard.unlock();
    }
}

pub fn data_dir() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("TOGETHER_HOME") {
        return Ok(PathBuf::from(p));
    }
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        return Ok(root.join("Together-Rust"));
    }
    let home = std::env::home_dir().context(tr!("Could not locate the home folder"))?;
    #[cfg(windows)]
    return Ok(home.join("AppData").join("Local").join("Together-Rust"));
    #[cfg(target_os = "macos")]
    return Ok(home.join("Library/Application Support/Together-Rust"));
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let legacy = home.join(".local/share/together-rust");
        // Never silently hide an existing profile when XDG_DATA_HOME changes.
        if !legacy.join("profile.json").exists()
            && let Some(root) = std::env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
        {
            return Ok(root.join("together-rust"));
        }
        Ok(legacy)
    }
}

fn mkdir(path: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    builder.mode(0o700);
    builder.recursive(true).create(path)?;
    Ok(())
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        mkdir(&path.join("tasks"))?;
        Self::lock(path)
    }

    fn lock(path: &Path) -> Result<Self> {
        let guard = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path.join("instance.lock"))?;
        guard.try_lock().context(tr!(
            "Data folder in use. Check whether Together is already running."
        ))?;
        Ok(Self {
            root: crate::platform::canonicalize(path)?,
            guard,
            #[cfg(test)]
            writes: Default::default(),
        })
    }
}

#[cfg(test)]
#[test]
fn reopening_after_shutdown_does_not_wait_for_inherited_handles() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open(temp.path()).unwrap();
    let inherited = store.guard.try_clone().unwrap();
    assert!(Store::open(temp.path()).is_err());
    drop(store);
    let reopened = Store::open(temp.path()).unwrap();
    drop(inherited);
    assert!(Store::open(temp.path()).is_err());
    drop(reopened);
}
