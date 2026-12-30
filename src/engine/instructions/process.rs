//! Bounded checks outside the workspace. The only ACP requests allowed here
//! initialize a client and create an empty session without MCP servers.
use crate::engine::{Cancel, adapters, paths};
use serde_json::{Value, json};
use std::{
    env,
    fs::File,
    io::{self, Read, Write},
    net::{Ipv4Addr, TcpListener},
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;

pub(super) struct Check<'a> {
    pub dir: TempDir,
    pub marker: String,
    program: &'a Path,
    cancel: &'a Cancel,
    deadline: Instant,
}

pub(super) struct Output {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

struct Worker(crate::platform::Process);

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Exit,
    Initialize,
    Session,
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Also stop helpers that inherited the pipes or outlived the launcher.
        self.0.terminate(true);
        let _ = self.0.child.wait();
    }
}

impl<'a> Check<'a> {
    pub fn new(program: &'a Path, cancel: &'a Cancel) -> anyhow::Result<Self> {
        let dir = adapters::private_dir()?;
        for name in ["home", "work", "tmp"] {
            std::fs::create_dir(dir.path().join(name))?;
        }
        Ok(Self {
            dir,
            program,
            cancel,
            marker: uuid::Uuid::new_v4().to_string(),
            deadline: Instant::now() + Duration::from_secs(8),
        })
    }

    pub fn command(&self) -> Option<Command> {
        let dir = self.dir.path();
        let home = dir.join("home");
        let mut cmd = crate::platform::command(self.program).ok()?;
        cmd.env_clear()
            .env("PATH", env::join_paths(paths()).ok()?)
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .env("XDG_CACHE_HOME", home.join(".cache"))
            .env("XDG_DATA_HOME", home.join(".local/share"))
            .env("XDG_STATE_HOME", home.join(".local/state"))
            .env("TMPDIR", dir.join("tmp"))
            .env("GIT_CEILING_DIRECTORIES", dir)
            // Keep clients that honor proxy settings off remote discovery
            // endpoints. Only the random loopback source needs HTTP access.
            .env("HTTP_PROXY", "http://127.0.0.1:0")
            .env("HTTPS_PROXY", "http://127.0.0.1:0")
            .env("NO_PROXY", "127.0.0.1,localhost")
            .env("CI", "true")
            .env("LANG", "en_US.UTF-8")
            .env("NO_BROWSER", "true")
            // An ACP bootstrapper must not install a second copy in the empty HOME.
            .env("MCODE_ACP_NPM_BIN", dir.join("disabled-npm"))
            .env("npm_config_offline", "true")
            .env("UV_OFFLINE", "1")
            .env("PIP_NO_INDEX", "1")
            .env("DISABLE_AUTOUPDATER", "1")
            .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
            .env("KIMI_CODE_NO_AUTO_UPDATE", "1")
            .env("PI_SKIP_VERSION_CHECK", "1")
            .env("PI_OFFLINE", "1")
            .env("OMP_SKIP_SETUP", "1")
            .env("OPENCODE_DISABLE_MODELS_FETCH", "true")
            .env("OPENCODE_DISABLE_AUTOUPDATE", "true")
            .current_dir(dir.join("work"));
        #[cfg(windows)]
        {
            for key in [
                "SystemRoot",
                "WINDIR",
                "ComSpec",
                "PATHEXT",
                "SystemDrive",
                "ProgramFiles",
                "ProgramFiles(x86)",
            ] {
                if let Some(value) = env::var_os(key) {
                    cmd.env(key, value);
                }
            }
            cmd.env("USERPROFILE", &home)
                .env("APPDATA", home.join("AppData/Roaming"))
                .env("LOCALAPPDATA", home.join("AppData/Local"))
                .env("TEMP", dir.join("tmp"))
                .env("TMP", dir.join("tmp"));
        }
        Some(cmd)
    }

    pub fn run(&self, cmd: &mut Command) -> Option<Output> {
        self.execute(cmd, Stage::Exit, None).ok().flatten()
    }

    pub fn initialize(&self, cmd: &mut Command) -> Option<Output> {
        self.execute(cmd, Stage::Initialize, None).ok().flatten()
    }

    pub fn acp(&self, cmd: &mut Command, source: Option<&mut Source>) -> Option<Output> {
        self.execute(cmd, Stage::Session, source).ok().flatten()
    }

    fn execute(
        &self,
        cmd: &mut Command,
        stage: Stage,
        mut source: Option<&mut Source>,
    ) -> io::Result<Option<Output>> {
        if self.cancel.stopped() || Instant::now() >= self.deadline {
            return Ok(None);
        }
        // Independent reader offsets prevent inspection from moving the CLI's write cursor.
        let out = tempfile::NamedTempFile::new_in(self.dir.path())?;
        let err = tempfile::NamedTempFile::new_in(self.dir.path())?;
        let mut stdout = out.reopen()?;
        let stderr = err.reopen()?;
        cmd.stdin(if stage == Stage::Exit {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .stdout(out.as_file().try_clone()?)
        .stderr(err.as_file().try_clone()?);
        let mut worker = Worker(crate::platform::Process::spawn(cmd)?);
        let child = &mut worker.0.child;
        if let Some(input) = &mut child.stdin {
            // A CLI rejecting a flag can close stdin before its diagnostic
            // arrives. Still collect the exit status and stderr in that case.
            let _ = writeln!(
                input,
                "{}",
                json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":adapters::acp_initialize_params()})
            );
        }
        let mut pending = 1;
        let mut lines = Vec::new();
        loop {
            if self.cancel.stopped() || Instant::now() >= self.deadline {
                return Ok(None);
            }
            if let Some(source) = source.as_deref_mut() {
                source.respond();
            }
            let status = child.try_wait()?;
            if stdout.metadata()?.len() > 1_048_576 || stderr.metadata()?.len() > 131_072 {
                return Ok(None);
            }
            if let Some(input) = &mut child.stdin {
                let mut buffer = [0; 8192];
                let n = stdout.read(&mut buffer)?;
                lines.extend_from_slice(&buffer[..n]);
                while let Some(end) = lines.iter().position(|&b| b == b'\n') {
                    let line: Vec<_> = lines.drain(..=end).collect();
                    let Ok(reply) = serde_json::from_slice::<Value>(&line) else {
                        continue;
                    };
                    if reply["id"] != pending || reply.get("method").is_some() {
                        continue;
                    }
                    if let Some(err) = reply.get("error") {
                        return Ok(Some(Output {
                            success: false,
                            stdout: String::new(),
                            stderr: err.to_string(),
                        }));
                    }
                    let initialized = pending == 1 && reply["result"]["protocolVersion"] == 1;
                    if initialized && stage == Stage::Session {
                        pending = 2;
                        writeln!(
                            input,
                            "{}",
                            json!({"jsonrpc":"2.0","id":2,"method":"session/new",
                            "params":{"cwd":self.dir.path().join("work"),"mcpServers":[]}})
                        )?;
                    } else if initialized
                        || pending == 2
                            && reply["result"]["sessionId"]
                                .as_str()
                                .is_some_and(|id| !id.is_empty())
                    {
                        return Ok(Some(Output {
                            success: true,
                            stdout: String::new(),
                            stderr: String::new(),
                        }));
                    }
                }
            }
            if let Some(status) = status {
                return Ok(Some(Output {
                    success: stage == Stage::Exit && status.success(),
                    stdout: read_output(&stdout, 1_048_576)?,
                    stderr: read_output(&stderr, 131_072)?,
                }));
            }
            thread::sleep(Duration::from_millis(15));
        }
    }
}

fn read_output(mut file: &File, limit: u64) -> io::Result<String> {
    let mut bytes = vec![0; file.metadata()?.len().min(limit) as usize];
    std::io::Seek::rewind(&mut file)?;
    file.read_exact(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Only the isolated OpenCode check sees this URL. Serve a constant, never
/// a workspace file, instruction, or a resource selected by the caller.
pub(super) struct Source {
    listener: TcpListener,
    pub url: String,
    request: String,
    pub fetched: bool,
}

impl Source {
    pub fn bind(marker: &str) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let url = format!("http://{}/{marker}.md", listener.local_addr()?);
        Ok(Self {
            listener,
            url,
            request: format!("GET /{marker}.md HTTP/"),
            fetched: false,
        })
    }

    fn respond(&mut self) {
        let Ok((mut stream, _)) = self.listener.accept() else {
            return;
        };
        let timeout = Duration::from_millis(100);
        if stream.set_nonblocking(false).is_err()
            || stream.set_read_timeout(Some(timeout)).is_err()
            || stream.set_write_timeout(Some(timeout)).is_err()
        {
            return;
        }
        let mut bytes = [0; 4096];
        let mut n = 0;
        let start = Instant::now();
        while !bytes[..n].windows(4).any(|v| v == b"\r\n\r\n") {
            if start.elapsed() >= timeout || n == bytes.len() {
                return;
            }
            let Ok(count) = stream.read(&mut bytes[n..]) else {
                return;
            };
            if count == 0 {
                return;
            }
            n += count;
        }
        if bytes[..n].starts_with(self.request.as_bytes()) && stream.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK"
        ).is_ok() {
            self.fetched = true;
        }
    }
}
