//! Only capability observations are cached. A job, session, workspace or
//! instruction body must never be retained here.
use super::Finding;
use crate::{
    domain::{Engine, Kind},
    engine::Cancel,
};
use anyhow::{Result, ensure};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, TryLockError},
    thread,
    time::{Duration, Instant},
};

#[derive(PartialEq)]
struct FileId {
    target: PathBuf,
    device: u64,
    inode: u64,
    len: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

#[cfg(unix)]
fn file_id(path: &Path) -> Option<FileId> {
    use std::os::unix::fs::MetadataExt;
    let target = path.canonicalize().ok()?;
    let meta = target.metadata().ok()?;
    Some(FileId {
        target,
        device: meta.dev(),
        inode: meta.ino(),
        len: meta.len(),
        modified: (meta.mtime(), meta.mtime_nsec()),
        changed: (meta.ctime(), meta.ctime_nsec()),
    })
}

#[cfg(windows)]
fn file_id(path: &Path) -> Option<FileId> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_BASIC_INFO, FileBasicInfo, GetFileInformationByHandle,
        GetFileInformationByHandleEx,
    };
    let target = path.canonicalize().ok()?;
    let file = std::fs::File::open(&target).ok()?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let mut times = FILE_BASIC_INFO::default();
    // SAFETY: both buffers match the requested information and the handle stays open.
    unsafe {
        if GetFileInformationByHandle(file.as_raw_handle(), &mut info) == 0
            || GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileBasicInfo,
                (&mut times as *mut FILE_BASIC_INFO).cast(),
                std::mem::size_of::<FILE_BASIC_INFO>() as u32,
            ) == 0
        {
            return None;
        }
    }
    Some(FileId {
        target,
        device: info.dwVolumeSerialNumber.into(),
        inode: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        len: file.metadata().ok()?.len(),
        modified: (times.LastWriteTime, 0),
        changed: (times.ChangeTime, times.CreationTime),
    })
}

#[derive(PartialEq)]
struct Fingerprint {
    program: FileId,
    #[cfg(windows)]
    entry: Option<FileId>,
    package: Option<FileId>,
}

fn fingerprint(path: &Path) -> Option<Fingerprint> {
    let program = file_id(path)?;
    // npm can keep an unchanged JS launcher when updating its package.
    // Inspect metadata only, never run a version command on each turn.
    #[cfg(windows)]
    let entry = crate::platform::npm_entry(path).and_then(|p| file_id(&p));
    #[cfg(windows)]
    let source = entry.as_ref().unwrap_or(&program);
    #[cfg(unix)]
    let source = &program;
    let package = source
        .target
        .ancestors()
        .skip(1)
        .take(3)
        .find_map(|p| file_id(&p.join("package.json")));
    Some(Fingerprint {
        program,
        package,
        #[cfg(windows)]
        entry,
    })
}

struct Observation {
    program: Fingerprint,
    version: String,
    finding: Finding,
    when: Instant,
}

type Slot = Arc<Mutex<Option<Observation>>>;
static CACHE: Mutex<BTreeMap<(Kind, PathBuf), Slot>> = Mutex::new(BTreeMap::new());

// A real launch can disagree with a previous isolated check, for example
// when a shim selects a different backend. Don't interrupt a newer check.
pub(super) fn invalidate(engine: &Engine) {
    let cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(slot) = cache.get(&(engine.kind, engine.path.clone()))
        && let Ok(mut last) = slot.try_lock()
    {
        *last = None;
    }
}

pub(super) fn check(
    engine: &Engine,
    version: &str,
    cancel: &Cancel,
    detect: impl FnOnce() -> Finding,
) -> Result<Finding> {
    let slot = {
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= 128 {
            cache.retain(|_, slot| Arc::strong_count(slot) > 1);
        }
        cache
            .entry((engine.kind, engine.path.clone()))
            .or_default()
            .clone()
    };
    // Serialize checks of the same executable only. Waiting for a concurrent
    // check must not prevent the user from stopping this turn.
    let mut last = loop {
        ensure!(!cancel.stopped(), tr!("Canceled"));
        match slot.try_lock() {
            Ok(guard) => break guard,
            Err(TryLockError::Poisoned(err)) => break err.into_inner(),
            Err(TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(15)),
        }
    };
    let Some(program) = fingerprint(&engine.path) else {
        return Ok(Finding::Unknown);
    };
    if let Some(previous) = last.as_ref()
        && previous.program == program
        && previous.version == version
    {
        // A launcher can update the binary it delegates to without changing
        // itself. Keep observations without an advertised version short lived.
        let seconds = match previous.finding {
            Finding::Unknown => 5,
            _ if !version.bytes().any(|c| c.is_ascii_digit()) => 300,
            _ => 3600,
        };
        if previous.when.elapsed() < Duration::from_secs(seconds) {
            return Ok(previous.finding);
        }
    }
    let finding = detect();
    ensure!(!cancel.stopped(), tr!("Canceled"));
    ensure!(
        fingerprint(&engine.path).as_ref() == Some(&program),
        tr!("The engine changed during startup. Try again.")
    );
    *last = Some(Observation {
        program,
        version: version.to_owned(),
        finding,
        when: Instant::now(),
    });
    Ok(finding)
}
