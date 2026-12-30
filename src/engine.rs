//! A short-lived process owns a single turn. Native session IDs, never process
//! handles, survive turns. All service calls return through the owning ticket.
mod adapters;
mod bridge;
mod collaboration;
mod diagnostics;
mod direct_reply;
mod discovery;
mod instructions;
mod link;
mod routing;
mod rpc;

pub use bridge::serve_stdio;
pub use diagnostics::redact;
pub use discovery::{paths, scan, scan_programs};
pub use link::{Cancel, Link, Signal};
pub use routing::{Product, candidates, connect, products, select_for_session};

use crate::domain::{Engine, Job};
use anyhow::{Result, ensure};
use rpc::Rpc;
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Model {
    pub name: String,
    pub efforts: Vec<String>,
    // Defaults are display hints. Leaving a setting unset keeps the CLI in control.
    pub is_default: bool,
    pub default_effort: Option<String>,
}

pub fn models(engine: &Engine, cancel: Cancel) -> Result<Vec<Model>> {
    models_for(engine, "", cancel)
}

pub fn models_for(engine: &Engine, chosen: &str, cancel: Cancel) -> Result<Vec<Model>> {
    let temp = tempfile::tempdir()?;
    let mut rpc = Rpc::open(engine, temp.path(), cancel, None, None)?;
    let list = adapters::models(&mut rpc, temp.path(), chosen)?;
    ensure!(
        !list.is_empty(),
        tr!("The engine returned no models. You can use the default.")
    );
    Ok(list)
}

pub fn probe(engine: &Engine, cancel: Cancel) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut rpc = Rpc::open(engine, dir.path(), cancel, None, None)?;
    adapters::probe(&mut rpc, dir.path())
}

pub(crate) fn run_selected(mut job: Job, routes: Vec<Engine>, link: Link) -> Result<String> {
    if job.session.is_some() {
        ensure!(
            crate::platform::executable(&job.agent.engine.path),
            tr!(
                "This chat uses {} via {}. Restore its original program or start a new chat.",
                job.agent.engine.title(),
                job.agent.engine.kind.protocol_label()
            )
        );
    } else if let Some(first) = routes.first() {
        let selected = select_for_session(&routes, link.cancel.clone())?;
        if selected != job.agent.engine {
            link.emit(Signal::Connected(selected.clone()));
            job.agent.engine = selected;
        }
        if job.agent.engine.kind.has_alternatives() {
            let e = &job.agent.engine;
            let detail = if e != first {
                tr!(
                    "{} did not connect. Switched before sending any messages.",
                    first.kind.protocol_label()
                )
            } else if job.agent.auto_select() {
                tr!("Automatic").into()
            } else if job.agent.connection == crate::domain::Connection::Automatic {
                tr!("Using {} for this model", e.kind.protocol_label())
            } else {
                tr!("Fixed connection").into()
            };
            link.note(
                format!("{} · {}", e.title(), e.kind.protocol_label()),
                detail,
                crate::domain::Status::Info,
            );
        }
    }
    run(&job, link)
}

pub fn run(job: &Job, link: Link) -> Result<String> {
    check_dir(&job.agent.cwd)?;
    let mut rpc = Rpc::open(
        &job.agent.engine,
        &job.agent.cwd,
        link.cancel.clone(),
        Some(link),
        Some(job),
    )?;
    if job.agent.engine.kind.single_turn_chat()
        && let Some(l) = &rpc.link
    {
        let detail = tr!(
            "Only the current messages are sent. This engine can reply to direct messages, but cannot initiate chats or restore previous turns."
        );
        l.note(tr!("Single-turn chat"), detail, crate::domain::Status::Info);
    }
    let result = adapters::run(&mut rpc, job);
    if result.is_ok()
        && rpc.bridge.as_ref().is_some_and(|b| !b.connected())
        && let Some(link) = &rpc.link
    {
        let detail = tr!(
            "Together received no tool list request this turn. If teammates are unreachable, open this workspace in a terminal and check engine sign-in, folder trust and MCP support."
        );
        link.note(
            tr!("No connection to collaboration tools"),
            detail,
            crate::domain::Status::Failed,
        );
    }
    rpc.shutdown();
    let text = result?;
    if let Some(link) = &rpc.link {
        direct_reply::deliver(job, link, text)
    } else {
        Ok(text)
    }
}

fn check_dir(dir: &Path) -> Result<()> {
    ensure!(
        dir.is_absolute() && dir.is_dir(),
        tr!("Workspace unavailable. Check the folder in Agents.")
    );
    Ok(())
}
