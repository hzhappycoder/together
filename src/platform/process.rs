use std::process::Child;
#[cfg(unix)]
use std::{io, process::Command};

/// Each invocation owns one process tree, including CLI wrappers and MCP helpers.
pub(crate) struct Process {
    pub child: Child,
    #[cfg(windows)]
    job: std::os::windows::io::OwnedHandle,
}

#[cfg(unix)]
impl Process {
    pub fn spawn(cmd: &mut Command) -> io::Result<Self> {
        use std::os::unix::process::CommandExt;
        Ok(Self {
            child: cmd.process_group(0).spawn()?,
        })
    }

    pub fn terminate(&mut self, force: bool) {
        let signal = if force { libc::SIGKILL } else { libc::SIGTERM };
        // SAFETY: the child was started as the leader of its own group.
        unsafe {
            libc::kill(-(self.child.id() as i32), signal);
        }
    }
}

#[cfg(windows)]
mod job;
