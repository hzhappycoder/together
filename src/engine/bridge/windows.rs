//! Node's net.createConnection accepts the same local pipe name as the stdio helper.
use std::{
    fs::File,
    io,
    mem::size_of,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tempfile::TempDir;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::windows::named_pipe::{NamedPipeServer, ServerOptions},
    runtime::{Builder, Runtime},
    time::timeout,
};
use windows_sys::Win32::{
    Foundation::ERROR_PIPE_BUSY, Security::SECURITY_ATTRIBUTES,
    Storage::FileSystem::SECURITY_IDENTIFICATION,
};

const PREFIX: &str = r"\\.\pipe\together-";

pub(super) struct Listener {
    runtime: Runtime,
    path: PathBuf,
    server: NamedPipeServer,
}

fn instance(path: &Path, first: bool) -> io::Result<NamedPipeServer> {
    let descriptor = crate::platform::OwnerOnly::new(false)?;
    let mut security = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.as_ptr(),
        bInheritHandle: 0,
    };
    // SAFETY: the security attributes and descriptor outlive CreateNamedPipe.
    unsafe {
        ServerOptions::new()
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(
                path,
                (&mut security as *mut SECURITY_ATTRIBUTES).cast(),
            )
    }
}

impl Listener {
    pub fn bind() -> io::Result<(Self, TempDir, PathBuf)> {
        let dir = crate::platform::private_dir(&std::env::temp_dir(), None)?;
        let path = PathBuf::from(format!("{PREFIX}{}", uuid::Uuid::new_v4()));
        let runtime = Builder::new_current_thread().enable_all().build()?;
        let server = {
            let _guard = runtime.enter();
            instance(&path, true)?
        };
        Ok((
            Self {
                runtime,
                server,
                path: path.clone(),
            },
            dir,
            path,
        ))
    }

    pub fn serve(&mut self, handle: impl FnOnce(&str) -> Option<String>) -> io::Result<()> {
        self.runtime.block_on(async {
            timeout(Duration::from_millis(40), self.server.connect()).await??;
            // Keep a listening instance alive even during a long tool invocation.
            let next = instance(&self.path, false)?;
            let mut stream = std::mem::replace(&mut self.server, next);
            let mut line = String::new();
            timeout(
                super::TIMEOUT,
                BufReader::new((&mut stream).take(super::MAX_REQUEST)).read_line(&mut line),
            )
            .await??;
            if let Some(reply) = handle(&line) {
                timeout(
                    super::TIMEOUT,
                    stream.write_all(format!("{reply}\n").as_bytes()),
                )
                .await??;
            }
            Ok(())
        })
    }
}

pub(super) fn connect(path: &Path) -> io::Result<File> {
    // Never interpret a command-line endpoint as a disk file or a remote share.
    let name = path.to_str().and_then(|s| s.strip_prefix(PREFIX));
    if name.is_none_or(|s| uuid::Uuid::parse_str(s).is_err()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // Two clients may arrive before the next instance is listening. Retry
    // opening only, never a request that could have already changed a task.
    let start = Instant::now();
    loop {
        match File::options()
            .read(true)
            .write(true)
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(path)
        {
            Err(e)
                if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32)
                    && start.elapsed() < super::TIMEOUT =>
            {
                std::thread::sleep(Duration::from_millis(10))
            }
            result => return result,
        }
    }
}

#[test]
fn accepts_only_local_together_pipe_names() {
    for path in [
        r"C:\tmp\example",
        r"\\other\pipe\together-3b242101-8afd-4e3d-b02f-b2d3e3d336c6",
        r"\\.\pipe\other",
        r"\\.\pipe\together-invalid",
    ] {
        assert_eq!(
            connect(Path::new(path)).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }
}
