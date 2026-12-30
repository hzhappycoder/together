use std::{
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
};
use tempfile::TempDir;

pub(super) struct Listener(UnixListener);

impl Listener {
    pub fn bind() -> io::Result<(Self, TempDir, PathBuf)> {
        // A long TMPDIR (especially on Darwin) can exceed sockaddr_un.sun_path.
        let dir = crate::platform::private_dir(Path::new("/tmp"), None)?;
        let path = dir.path().join("t");
        let socket = UnixListener::bind(&path)?;
        socket.set_nonblocking(true)?;
        Ok((Self(socket), dir, path))
    }

    pub fn serve(&mut self, handle: impl FnOnce(&str) -> Option<String>) -> io::Result<()> {
        let (mut stream, _) = self.0.accept()?;
        // Accepted sockets on Darwin may inherit O_NONBLOCK.
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(super::TIMEOUT))?;
        stream.set_write_timeout(Some(super::TIMEOUT))?;
        let mut line = String::new();
        BufReader::new((&stream).take(super::MAX_REQUEST)).read_line(&mut line)?;
        if let Some(reply) = handle(&line) {
            writeln!(stream, "{reply}")?;
        }
        Ok(())
    }
}

pub(super) fn connect(path: &Path) -> io::Result<UnixStream> {
    UnixStream::connect(path)
}
