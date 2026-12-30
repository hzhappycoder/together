//! Filesystem and process conventions shared by all CLI adapters.
mod process;
pub(crate) use process::Process;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use std::process::Command;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[cfg(windows)]
pub use windows::executable;
#[cfg(windows)]
pub(crate) use windows::{command, npm_entry, programs, security::OwnerOnly};

#[cfg(unix)]
pub fn executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.is_absolute()
        && path
            .metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(unix)]
pub(crate) fn programs(dir: &Path, name: &str) -> impl Iterator<Item = PathBuf> {
    std::iter::once(dir.join(name))
}

#[cfg(unix)]
pub(crate) fn command(path: &Path) -> io::Result<Command> {
    Ok(Command::new(path))
}

// Keep ordinary drive/UNC paths usable by CLI tools that don't accept verbatim paths.
pub(crate) fn canonicalize(path: &Path) -> io::Result<PathBuf> {
    #[cfg(windows)]
    return dunce::canonicalize(path);
    #[cfg(unix)]
    path.canonicalize()
}

pub(crate) fn private_dir(base: &Path, name: Option<&str>) -> io::Result<tempfile::TempDir> {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    if let Some(prefix) = name {
        builder.prefix(prefix).rand_bytes(0);
    }
    let dir = builder.tempdir_in(base)?;
    #[cfg(windows)]
    windows::restrict(dir.path())?;
    Ok(dir)
}

pub(crate) fn private_file(path: &Path, data: &[u8]) -> io::Result<()> {
    use io::Write;
    let mut options = fs::File::options();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(data)
}
