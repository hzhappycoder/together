//! The launch directory holds one atomic pointer. A move never chains pointers or
//! opens a missing destination as a new, empty profile.
use super::{Profile, Store};
use crate::{domain::Id, platform};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

const LOCATION: &str = "data-location.json";
const FOLDER: &str = "Together";

fn active_dir(home: &Path) -> Result<PathBuf> {
    let location = home.join(LOCATION);
    let bytes = match fs::read(&location) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(home.into()),
        Err(e) => {
            return Err(e).with_context(|| {
                tr!("Could not read the data location at {}", location.display())
            });
        }
    };
    let path: PathBuf = serde_json::from_slice(&bytes)
        .with_context(|| tr!("Could not read the data location at {}", location.display()))?;
    ensure!(
        path.is_absolute() && path.join("profile.json").is_file() && path.join("tasks").is_dir(),
        tr!(
            "The saved data folder is unavailable. Check the drive and folder, then reopen Together: {}",
            path.display()
        )
    );
    Ok(path)
}

// The candidate owns its lock until the main thread commits or discards it.
// Drop the lock before TempDir tries to remove an incomplete copy on Windows.
pub(crate) struct Migration {
    store: Store,
    directory: tempfile::TempDir,
    source: PathBuf,
    profile: Profile,
}

fn migration_target(source: &Path, parent: &Path) -> Result<PathBuf> {
    let parent = platform::canonicalize(parent)?;
    let target = parent.join(FOLDER);
    ensure!(
        parent.is_dir() && !target.starts_with(source),
        tr!("Choose a location outside the current data folder.")
    );
    ensure!(
        target.to_str().is_some(),
        tr!("Choose a folder with a valid Unicode path.")
    );
    ensure!(
        matches!(target.symlink_metadata(), Err(e) if e.kind() == io::ErrorKind::NotFound),
        tr!(
            "Together needs a new folder. Choose another location because this path already exists or cannot be checked: {}",
            target.display()
        )
    );
    Ok(target)
}

impl Store {
    pub(crate) fn open_active(home: &Path) -> Result<Self> {
        let path = active_dir(home)?;
        let store = if path == home {
            Self::open(home)?
        } else {
            // Never recreate a missing custom folder when its drive is disconnected.
            Self::lock(&path)?
        };
        // Another instance may have switched directories just before we acquired the lock.
        store.check_active(home)?;
        Ok(store)
    }

    fn check_active(&self, home: &Path) -> Result<()> {
        ensure!(
            platform::canonicalize(&active_dir(home)?)? == self.root,
            tr!("The data location changed. Choose the folder again.")
        );
        Ok(())
    }

    pub fn migration_target(&self, parent: &Path) -> Result<PathBuf> {
        migration_target(&self.root, parent)
    }

    pub(crate) fn activate(&mut self, home: &Path, copy: Migration) -> Result<Profile> {
        self.check_active(home)?;
        ensure!(
            self.root == copy.source
                && copy.store.root.join("profile.json").is_file()
                && copy.store.root.join("tasks").is_dir(),
            tr!("The data location changed. Choose the folder again.")
        );
        // Keep both locks until the atomic pointer update succeeds. No fallible
        // operations may separate publication from the in-process switch.
        self.write(home.join(LOCATION), &copy.store.root)?;
        let _ = copy.directory.keep();
        *self = copy.store;
        Ok(copy.profile)
    }
}

impl Migration {
    pub(crate) fn copy(
        source: PathBuf,
        target: PathBuf,
        mut profile: Profile,
        chats: Vec<Id>,
    ) -> Result<Self> {
        let parent = target.parent().context(tr!("Choose folder"))?;
        ensure!(
            migration_target(&source, parent)? == target,
            tr!("The data location changed. Choose the folder again.")
        );
        let new_dir = platform::private_dir(parent, Some(FOLDER))?;
        let copy = Store::lock(new_dir.path())?;
        for pass in [Pass::Copy, Pass::Verify] {
            for name in ["profile.json", "tasks", "workspaces"] {
                let from = source.join(name);
                let to = target.join(name);
                if name == "workspaces"
                    && matches!(from.symlink_metadata(), Err(e) if e.kind() == io::ErrorKind::NotFound)
                    && !to.try_exists()?
                {
                    continue;
                }
                transfer(&from, &to, pass)
                    .with_context(|| tr!("Could not copy and verify {}", from.display()))?;
            }
        }

        for agent in &mut profile.agents {
            if let Ok(relative) = agent.cwd.strip_prefix(source.join("workspaces")) {
                let cwd = copy.root.join("workspaces").join(relative);
                ensure!(
                    cwd.is_dir()
                        && platform::canonicalize(&cwd)?.starts_with(copy.root.join("workspaces")),
                    tr!("Workspace unavailable: {}", cwd.display())
                );
                agent.cwd = cwd;
                // Never resume a CLI session in the old copy of a managed workspace.
                agent.revision = agent
                    .revision
                    .checked_add(1)
                    .context(tr!("Invalid agent revision"))?;
            }
        }
        copy.profile(&profile)?;
        let (saved, tasks) = copy.load()?;
        ensure!(
            saved == profile && tasks.keys().copied().eq(chats),
            tr!("Could not verify the copied settings and chat history.")
        );
        Ok(Self {
            store: copy,
            directory: new_dir,
            source,
            profile,
        })
    }
}

#[derive(Clone, Copy)]
enum Pass {
    Copy,
    Verify,
}

fn transfer(from: &Path, to: &Path, pass: Pass) -> Result<()> {
    let meta = from.symlink_metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // A directory junction may point out of the workspace.
        ensure!(
            meta.file_attributes()
                & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
                == 0,
            tr!(
                "Cannot safely copy a link or special file: {}",
                from.display()
            )
        );
    }
    if meta.is_dir() {
        if matches!(pass, Pass::Copy) {
            fs::create_dir(to)?;
        }
        let mut count = 0usize;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            transfer(&entry.path(), &to.join(entry.file_name()), pass)?;
            count += 1;
        }
        if matches!(pass, Pass::Verify) {
            ensure!(
                fs::read_dir(to)?.try_fold(0, |n, entry| entry.map(|_| n + 1))? == count,
                tr!(
                    "Folder contents changed during the copy: {}",
                    from.display()
                )
            );
        }
        return Ok(());
    }
    ensure!(
        meta.is_file(),
        tr!(
            "Cannot safely copy a link or special file: {}",
            from.display()
        )
    );
    let mut input = File::open(from)?;
    match pass {
        Pass::Copy => {
            let mut output = File::create_new(to)?;
            io::copy(&mut input, &mut output)?;
            output.set_permissions(meta.permissions())?;
            output.sync_all()?;
        }
        Pass::Verify => {
            let mut output = File::open(to)?;
            ensure!(
                same_bytes(&mut input, &mut output)?,
                tr!("File verification failed: {}", from.display())
            );
        }
    }
    Ok(())
}

fn same_bytes(a: &mut File, b: &mut File) -> io::Result<bool> {
    if a.metadata()?.len() != b.metadata()?.len() {
        return Ok(false);
    }
    let mut left = [0; 32768];
    let mut right = [0; 32768];
    loop {
        let n = a.read(&mut left)?;
        if n == 0 {
            return Ok(b.read(&mut right)? == 0);
        }
        b.read_exact(&mut right[..n])?;
        if left[..n] != right[..n] {
            return Ok(false);
        }
    }
}
