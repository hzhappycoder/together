//! Baidu Comate Zulu uses Ask mode and local credentials. Disable the CLI's default automatic
//! approvals.
use super::{Rpc, field};
use crate::{
    domain::Job,
    engine::{Signal, instructions::inline, rpc::Interrupt},
};
use anyhow::{Result, ensure};
use serde_json::Value;
use std::{process::Command, time::Instant};
use tempfile::TempDir;

pub(super) fn prepare(cmd: &mut Command, job: Option<&Job>) -> Result<Option<TempDir>> {
    let Some(job) = job else {
        cmd.arg("status");
        return Ok(None);
    };
    // Other processes can see --query. Send user content only through a private temporary
    // attachment for this turn.
    let dir = super::private_dir()?;
    let request = dir.path().join("request.txt");
    std::fs::write(&request, inline(job))?;
    cmd.args([
        "run",
        "--mode",
        "Ask",
        "--display",
        "task-json",
        "--disable-auto-approve",
        "--disable-hooks",
        "--disable-built-in-skills",
        "--on-requires-action",
        "fail",
        "--query",
        tr!("Read the attached request.txt and respond to the request in it. Follow its output format."),
        "--attach-file",
    ])
    .arg(request);
    if let Some(s) = &job.session {
        cmd.arg("--conversation").arg(s);
    }
    if !job.agent.model.is_empty() {
        cmd.arg("--model").arg(&job.agent.model);
    }
    Ok(Some(dir))
}

pub(super) fn probe(rpc: &mut Rpc) -> Result<()> {
    rpc.finish_input();
    let status = rpc.collect_text(Some(Instant::now()))?.to_lowercase();
    ensure!(
        status.contains("已登录")
            || status.contains("logged in") && !status.contains("not logged in"),
        tr!("Sign in with zulu login in a terminal first.")
    );
    Ok(())
}

pub(super) fn run(rpc: &mut Rpc, job: &Job) -> Result<String> {
    rpc.interrupt = Some(Interrupt::Process);
    rpc.finish_input();
    let output = rpc.collect_text(None)?;
    rpc.interrupt = None;
    let v: Value = serde_json::from_str(&output)?;
    ensure!(
        matches!(v["status"].as_str(), Some("ok" | "success")) && v["error"].is_null(),
        tr!("No answer returned. Check the model and sign-in in the terminal.")
    );
    let id = field(&v, "conversationId")?;
    ensure!(
        job.session.as_deref().is_none_or(|s| s == id),
        tr!("Engine returned a different session.")
    );
    let answer = field(&v, "content")?;
    if job.session.is_none()
        && let Some(link) = &rpc.link
    {
        link.emit(Signal::Session(id.into()));
    }
    Ok(answer.to_owned())
}
