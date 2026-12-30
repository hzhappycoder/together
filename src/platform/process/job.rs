//! Assign the suspended launcher before it can create descendants. Closing our
//! non-inheritable job handle also cleans up helpers if Together exits.
use super::Process;
use std::{
    io,
    mem::size_of,
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    process::Command,
    ptr,
};
use windows_sys::Win32::{
    Foundation::{HANDLE, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
        },
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject, TerminateJobObject,
        },
        Threading::{
            CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
        },
    },
};

fn owned(handle: HANDLE) -> io::Result<OwnedHandle> {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: each caller transfers a newly created handle closed by CloseHandle.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

fn new_job() -> io::Result<OwnedHandle> {
    // SAFETY: unnamed job, default security, valid buffer for the indicated class.
    unsafe {
        let job = owned(CreateJobObjectW(ptr::null(), ptr::null()))?;
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }
}

// ChildExt::main_thread_handle is unstable on Rust 1.92. A freshly created
// suspended process has just its primary thread.
fn resume(pid: u32) -> io::Result<()> {
    // SAFETY: the snapshot and thread handles stay alive throughout each call.
    unsafe {
        let snapshot = owned(CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0))?;
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut more = Thread32First(snapshot.as_raw_handle(), &mut entry);
        while more != 0 {
            if entry.th32OwnerProcessID == pid {
                let thread = owned(OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID))?;
                if ResumeThread(thread.as_raw_handle()) == u32::MAX {
                    return Err(io::Error::last_os_error());
                }
                return Ok(());
            }
            more = Thread32Next(snapshot.as_raw_handle(), &mut entry);
        }
        Err(io::Error::last_os_error())
    }
}

impl Process {
    pub fn spawn(cmd: &mut Command) -> io::Result<Self> {
        let job = new_job()?;
        // Python-based CLIs (including .exe wrappers) otherwise use the
        // active ANSI code page for redirected pipes and instruction files.
        let mut child = cmd
            .env("PYTHONUTF8", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW)
            .spawn()?;
        // SAFETY: both handles remain live until assignment completes.
        let assigned =
            unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) };
        let started = if assigned == 0 {
            Err(io::Error::last_os_error())
        } else {
            resume(child.id())
        };
        if let Err(error) = started {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        Ok(Self { child, job })
    }

    pub fn terminate(&mut self, _force: bool) {
        // SAFETY: this job belongs exclusively to the current invocation.
        if unsafe { TerminateJobObject(self.job.as_raw_handle(), 1) } == 0 {
            let _ = self.child.kill();
        }
    }
}
