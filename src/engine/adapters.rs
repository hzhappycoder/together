//! Share protocol definitions across probes, model discovery, and chat.
mod acp;
mod amp;
mod ask;
mod claude;
mod codearts;
mod codex;
mod oz;
mod pi;
mod rovo;
mod zulu;

pub(super) use codex::CodexTurn;

pub(super) use acp::initialize_params as acp_initialize_params;

use super::{Model, bridge::Bridge, rpc::Rpc};
use crate::domain::{ActivityKind, Engine, Job, Protocol, TurnPhase};
use anyhow::{Context, Result};
use serde_json::Value;
use std::{path::Path, process::Command};

// A stream can send thousands of chunks in one phase. Only send transitions,
// and never forward a thought payload to the runtime.
fn phase_reporter(rpc: &Rpc) -> impl FnMut(TurnPhase) + use<> {
    let link = rpc.link.clone();
    let mut current = TurnPhase::Working;
    move |phase| {
        if phase != current
            && let Some(link) = &link
        {
            link.emit(super::Signal::Phase(phase));
            current = phase;
        }
    }
}

// These protocols supply a tool name, not a structured operation kind.
// Only classify exact built-in identifiers. Never parse a shell command,
// arbitrary display title or the arguments to a third-party tool.
fn named_tool(name: &str) -> ActivityKind {
    match name {
        "Read" | "read" | "read_file" => ActivityKind::Read,
        "Grep" | "grep" | "Glob" | "glob" | "WebSearch" => ActivityKind::Search,
        "Edit" | "edit" | "Write" | "write" | "MultiEdit" => ActivityKind::Edit,
        "Bash" | "bash" => ActivityKind::Command,
        "ls" | "list_directory" => ActivityKind::List,
        _ => ActivityKind::Tool,
    }
}

pub(super) fn private_dir() -> Result<tempfile::TempDir> {
    Ok(crate::platform::private_dir(&std::env::temp_dir(), None)?)
}

/// Resources whose lifetime follows the launched adapter.
#[derive(Default)]
pub(super) enum Launch {
    #[default]
    Stdio,
    Files(tempfile::TempDir),
    Rovo(Box<rovo::Api>),
}

impl Launch {
    fn files(dir: Option<tempfile::TempDir>) -> Self {
        dir.map_or(Self::Stdio, Self::Files)
    }
}

pub(super) fn prepare(
    cmd: &mut Command,
    engine: &Engine,
    job: Option<&Job>,
    bridge: Option<&Bridge>,
    link: Option<&super::Link>,
) -> Result<Launch> {
    let kind = engine.kind;
    cmd.args(kind.launch_args(&engine.path));
    match kind.protocol() {
        Protocol::Ask => return ask::prepare(cmd, kind, job).map(Launch::files),
        Protocol::Amp => amp::prepare(cmd, job, bridge)?,
        Protocol::AppServer => {}
        Protocol::Rovo => return Ok(Launch::Rovo(Box::new(rovo::Api::prepare(cmd)?))),
        Protocol::Acp => acp::prepare(cmd, kind, job, bridge.is_some()),
        Protocol::CodeArts => codearts::prepare(cmd, &engine.path, job, bridge)?,
        Protocol::Oz => return oz::prepare(cmd, job, bridge, link).map(Launch::files),
        Protocol::Zulu => return zulu::prepare(cmd, job).map(Launch::files),
        Protocol::Claude => claude::prepare(cmd, job, bridge),
        Protocol::Pi => pi::prepare(cmd, job, bridge)?,
    }
    Ok(Launch::Stdio)
}

pub(super) fn probe(rpc: &mut Rpc, cwd: &Path) -> Result<()> {
    match rpc.engine.protocol() {
        Protocol::Ask | Protocol::CodeArts => ask::probe(rpc),
        Protocol::Zulu => zulu::probe(rpc),
        Protocol::Amp => amp::probe(rpc),
        Protocol::Oz => oz::probe(rpc),
        Protocol::AppServer => codex::probe(rpc),
        Protocol::Acp => acp::probe(rpc, cwd),
        Protocol::Claude => claude::probe(rpc),
        Protocol::Pi => pi::probe(rpc),
        Protocol::Rovo => rovo::probe(rpc),
    }
}

pub(super) fn models(rpc: &mut Rpc, cwd: &Path, chosen: &str) -> Result<Vec<Model>> {
    match rpc.engine.protocol() {
        Protocol::Ask | Protocol::Amp | Protocol::CodeArts | Protocol::Oz | Protocol::Zulu => {
            probe(rpc, cwd).map(|_| Vec::new())
        }
        Protocol::AppServer => codex::models(rpc),
        Protocol::Acp => acp::models(rpc, cwd, chosen),
        Protocol::Claude => claude::models(rpc),
        Protocol::Pi => pi::models(rpc),
        Protocol::Rovo => rovo::models(rpc),
    }
}

pub(super) fn run(rpc: &mut Rpc, job: &Job) -> Result<String> {
    if !matches!(
        rpc.engine.protocol(),
        Protocol::Acp | Protocol::Claude | Protocol::Pi | Protocol::AppServer
    ) {
        rpc.record_instructions(job);
    }
    match rpc.engine.protocol() {
        Protocol::Ask => ask::run(rpc, job),
        Protocol::Amp => amp::run(rpc, job),
        Protocol::AppServer => codex::run(rpc, job),
        Protocol::Acp => acp::run(rpc, job),
        Protocol::CodeArts => codearts::run(rpc, job),
        Protocol::Oz => oz::run(rpc, job),
        Protocol::Zulu => zulu::run(rpc, job),
        Protocol::Claude => claude::run(rpc, job),
        Protocol::Pi => pi::run(rpc, job),
        Protocol::Rovo => rovo::run(rpc, job),
    }
}

fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .filter(|s| !s.trim().is_empty())
        .with_context(|| tr!("Engine did not return {}", k))
}
