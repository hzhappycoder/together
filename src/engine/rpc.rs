//! Launch engine subprocesses, exchange JSON-RPC messages, and handle session errors.
mod permissions;
mod shutdown;
mod transport;
use transport::Transport;

use super::{Cancel, Link, Signal, adapters, bridge::Bridge, instructions, paths, redact};
use crate::{
    domain::{Engine, InstructionMode as Mode, Job, Kind, Protocol},
    platform::{Process, executable},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    env,
    path::{Path, PathBuf},
    process::Stdio,
    sync::mpsc,
    time::{Duration, Instant},
};

fn is_auth_error(e: &Value) -> bool {
    let message = e["message"].as_str().unwrap_or("").to_ascii_lowercase();
    e["code"] == -32000 && message.contains("auth")
        || [
            "authenticat",
            "unauthorized",
            "not logged in",
            "sign in",
            "login required",
            "invalid api key",
            "未登录",
        ]
        .iter()
        .any(|s| message.contains(s))
}

pub(super) enum Interrupt {
    Process,
    Claude { session: Option<String> },
    Pi,
    Codex(adapters::CodexTurn),
    Acp { session: String, prompt: u64 },
}
pub(super) struct Rpc {
    process: Process,
    transport: Transport,
    pub cancel: Cancel,
    closed: bool,
    pub link: Option<Link>,
    pub id: u64,
    pub interrupt: Option<Interrupt>,
    cwd: PathBuf,
    pub engine: Kind,
    pub instructions: instructions::Choice,
    pub bridge: Option<Bridge>,
    pub adapter: adapters::Launch,
    _instructions_dir: Option<tempfile::TempDir>,
}

impl Rpc {
    /// Some engines accept messages before MCP tool discovery finishes.
    pub fn wait_for_bridge(&self, timeout: Duration) -> Result<()> {
        let start = Instant::now();
        while self.bridge.as_ref().is_some_and(|b| !b.connected()) && start.elapsed() < timeout {
            ensure!(!self.cancel.stopped(), tr!("Canceled"));
            std::thread::sleep(Duration::from_millis(15));
        }
        if matches!(self.engine, Kind::Kimi | Kind::Vibe | Kind::CodexAcp)
            && self.bridge.as_ref().is_some_and(|b| b.connected())
        {
            // After listing tools, the engine may still be registering them with the model or
            // search index.
            std::thread::sleep(Duration::from_millis(100));
            ensure!(!self.cancel.stopped(), tr!("Canceled"));
        }
        Ok(())
    }

    pub fn open(
        engine: &Engine,
        cwd: &Path,
        cancel: Cancel,
        link: Option<Link>,
        job: Option<&Job>,
    ) -> Result<Self> {
        let instructions = job
            .map(|j| instructions::native(j, &cancel))
            .transpose()?
            .unwrap_or_default();
        Self::launch(engine, cwd, cancel, link, job, instructions)
    }

    /// Reconfigure launch-only options before creating a session or sending any input.
    pub fn restart(&mut self, job: &Job, choice: instructions::Choice) -> Result<()> {
        self.shutdown();
        *self = Self::launch(
            &job.agent.engine,
            &job.agent.cwd,
            self.cancel.clone(),
            self.link.clone(),
            Some(job),
            choice,
        )?;
        Ok(())
    }

    /// Only retry startup on an explicit CLI syntax error, before any prompt.
    /// Stderr and the protocol pipe can reach EOF in either order.
    pub fn initialize_with_options<T>(
        &mut self,
        job: &Job,
        init: impl Fn(&mut Self) -> Result<T>,
    ) -> Result<T> {
        match init(self) {
            Err(error)
                if matches!(self.instructions.mode, Mode::AppendFile | Mode::KimiAgent)
                    && !self.cancel.stopped()
                    && (instructions::rejected_option(self.engine, &format!("{error:#}"))
                        || self.transport.rejected()) =>
            {
                self.rejected_instructions(job);
                self.restart(job, self.instructions)?;
                init(self)
            }
            result => result,
        }
    }

    fn launch(
        engine: &Engine,
        cwd: &Path,
        cancel: Cancel,
        link: Option<Link>,
        job: Option<&Job>,
        mut instructions: instructions::Choice,
    ) -> Result<Self> {
        ensure!(
            executable(&engine.path),
            tr!(
                "Cannot find the {} executable. Check your settings.",
                engine.title()
            )
        );
        ensure!(!cancel.stopped(), tr!("Canceled"));
        let mut cmd = crate::platform::command(&engine.path)
            .with_context(|| tr!("Could not start {}", engine.title()))?;
        let bridge = if engine.kind.protocol() == Protocol::AppServer || engine.kind.chat_only() {
            None
        } else {
            link.clone().map(Bridge::new).transpose()?
        };
        // Amp returns one possibly multiline JSON document for account probes. Only task
        // execution uses JSON Lines.
        let text_mode = matches!(
            engine.kind.protocol(),
            Protocol::Ask | Protocol::CodeArts | Protocol::Oz | Protocol::Zulu
        ) || (engine.kind == Kind::Amp && job.is_none());
        let mut scratch = None;
        if let Some(job) = job
            && matches!(
                instructions.mode,
                Mode::OpenCode | Mode::AppendFile | Mode::KimiAgent
            )
        {
            let dir = instructions::private_dir(instructions.mode, link.as_ref()).context(tr!(
                "Could not create a private directory for work instructions."
            ))?;
            if instructions::prepare(&mut cmd, job, instructions.mode, dir.path())? {
                scratch = Some(dir);
            } else {
                instructions.mode = Mode::Inline;
                instructions.finding = Some(instructions::Finding::ConfigConflict);
            }
        }
        let adapter = adapters::prepare(&mut cmd, engine, job, bridge.as_ref(), link.as_ref())?;
        ensure!(!cancel.stopped(), tr!("Canceled"));
        cmd.env("PATH", env::join_paths(paths())?)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut process =
            Process::spawn(&mut cmd).with_context(|| tr!("Could not start {}", engine.title()))?;
        let transport = Transport::start(
            &mut process.child,
            engine.kind,
            instructions.mode,
            text_mode,
        );
        Ok(Self {
            process,
            transport,
            cancel,
            closed: false,
            link,
            id: 0,
            interrupt: None,
            cwd: cwd.to_owned(),
            engine: engine.kind,
            instructions,
            bridge,
            adapter,
            _instructions_dir: scratch,
        })
    }

    pub fn check_service(&mut self) -> Result<()> {
        ensure!(!self.cancel.stopped(), tr!("Canceled"));
        ensure!(
            self.process.child.try_wait()?.is_none(),
            tr!("Engine connection closed. {}", self.transport.error())
        );
        Ok(())
    }

    pub fn collect_text(&mut self, start: Option<Instant>) -> Result<String> {
        let mut text = String::new();
        self.read_lines(start, |line| {
            ensure!(
                text.len() + line.len() < 8 * 1024 * 1024,
                tr!("Engine request failed")
            );
            text.push_str(line);
            text.push('\n');
            Ok(())
        })?;
        Ok(text)
    }

    pub fn read_lines(
        &mut self,
        start: Option<Instant>,
        mut consume: impl FnMut(&str) -> Result<()>,
    ) -> Result<()> {
        loop {
            ensure!(!self.cancel.stopped(), tr!("Canceled"));
            ensure!(
                start.is_none_or(|s| s.elapsed() < Duration::from_secs(45)),
                tr!("Engine connection timed out. Check your sign-in and network.")
            );
            match self.transport.inbox.recv_timeout(Duration::from_millis(40)) {
                Ok(Ok(Value::String(line))) => consume(&line)?,
                Ok(Err(e)) => return Err(e),
                Err(mpsc::RecvTimeoutError::Timeout) => self.check_probe_exit()?,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if let Some(exit) = self.process.child.try_wait()? {
                        ensure!(
                            exit.success(),
                            tr!("Engine connection closed. {}", self.transport.error())
                        );
                        return Ok(());
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                _ => {}
            }
        }
    }

    fn check_probe_exit(&mut self) -> Result<()> {
        // A helper may still be holding stdout after the launcher has exited.
        if self.link.is_none() && !self.closed && self.process.child.try_wait()?.is_some() {
            self.shutdown();
        }
        Ok(())
    }

    pub fn finish_input(&mut self) {
        self.transport.finish_input();
    }

    pub fn send(&mut self, v: Value) -> Result<()> {
        self.transport.send(v)
    }

    pub fn request(&mut self, m: &str, p: Value) -> Result<u64> {
        self.id += 1;
        self.send(json!({"jsonrpc":"2.0","id":self.id,"method":m,"params":p}))?;
        Ok(self.id)
    }

    pub fn call(&mut self, m: &str, p: Value) -> Result<Value> {
        self.call_optional(m, p, |_| false)?
            .context(tr!("Engine request failed"))
    }

    /// Only a definitive rejection of the optional instruction field or extension is
    /// recoverable. Unknown session, authentication and transport errors keep their semantics.
    pub fn call_optional(
        &mut self,
        m: &str,
        p: Value,
        unsupported: impl Fn(&Value) -> bool,
    ) -> Result<Option<Value>> {
        let id = self.request(m, p)?;
        let start = Instant::now();
        loop {
            let v = self.read(Some(start))?;
            if self.respond(&v)? {
                continue;
            }
            if v["id"] == id {
                if let Some(error) = v.get("error")
                    && !is_auth_error(error)
                    && unsupported(error)
                {
                    return Ok(None);
                }
                // A negative resume response is different from losing transport
                // during startup. Preserve the saved ID on timeouts and stops.
                if matches!(m, "thread/resume" | "session/load" | "session/resume")
                    && v.get("error").is_some()
                    && !is_auth_error(&v["error"])
                {
                    self.forget_session();
                }
                return Self::result(v)
                    .map(Some)
                    .with_context(|| tr!("Call to {} failed", m));
            }
        }
    }

    pub fn forget_session(&self) {
        if let Some(link) = &self.link {
            link.emit(Signal::SessionLost);
        }
    }

    pub fn result(mut v: Value) -> Result<Value> {
        if let Some(error) = v.get("error") {
            bail!(
                "{}",
                redact(
                    error["message"]
                        .as_str()
                        .unwrap_or(tr!("Engine request failed"))
                )
            )
        }
        Ok(v["result"].take())
    }

    // A steering request is advisory. Do not interrupt, retry or block on its response.
    fn steer_wrap_up(&mut self) {
        if let Some(Interrupt::Codex(active)) = &mut self.interrupt
            && active.steer_id.is_none()
            && active.operations.is_empty()
        {
            self.id += 1;
            active.steer_id = Some(self.id);
            let params = json!({"threadId":active.thread,"expectedTurnId":active.turn,
                "input":[{"type":"text","text":crate::domain::finish_notice(),"text_elements":[]}]});
            if self
                .send(json!({"jsonrpc":"2.0","id":self.id,"method":"turn/steer","params":params}))
                .is_err()
                && let Some(link) = &self.link
            {
                link.note(
                    tr!("Wrap-up request not confirmed"),
                    tr!("Waiting for the current turn to end normally."),
                    crate::domain::Status::Info,
                );
            }
        }
    }

    pub fn read(&mut self, start: Option<Instant>) -> Result<Value> {
        loop {
            ensure!(!self.cancel.stopped(), tr!("Canceled"));
            if self.cancel.wrapping_up() {
                self.steer_wrap_up();
            }
            ensure!(
                start.is_none_or(|s| s.elapsed() < Duration::from_secs(45)),
                tr!("Engine connection timed out. Check your sign-in and network.")
            );
            match self.transport.inbox.recv_timeout(Duration::from_millis(40)) {
                Ok(v) => return v,
                Err(mpsc::RecvTimeoutError::Timeout) => self.check_probe_exit()?,
                Err(_) => bail!(tr!("Engine connection closed. {}", self.transport.error())),
            }
        }
    }
}
