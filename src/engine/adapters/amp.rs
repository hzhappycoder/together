//! Amp streams JSON through --execute. It shares Claude's message format and manages its own
//! permissions.
use super::{Bridge, Rpc, claude};
use crate::{
    domain::Job,
    engine::{instructions::inline, rpc::Interrupt},
};
use anyhow::{Result, ensure};
use serde_json::json;
use std::{process::Command, time::Instant};

pub(super) fn prepare(cmd: &mut Command, job: Option<&Job>, bridge: Option<&Bridge>) -> Result<()> {
    let Some(job) = job else {
        // Avoid opening a browser for login or issuing a billable request during discovery.
        cmd.args(["account", "list", "--json"]);
        return Ok(());
    };
    if let Some(id) = &job.session {
        ensure!(
            valid_thread(id),
            tr!("Engine returned a different session.")
        );
        cmd.args(["threads", "continue", id]);
    } else {
        cmd.args(["--visibility", "private"]);
        if !job.agent.model.is_empty() {
            cmd.arg("--model").arg(&job.agent.model);
        }
    }
    cmd.args([
        "--no-ide",
        "--execute",
        "--stream-json",
        "--stream-json-input",
    ]);
    if let Some(b) = bridge {
        cmd.arg("--mcp-config").arg(
            json!({"together":{"command":b.spec["command"],"args":b.spec["args"]}}).to_string(),
        );
    }
    Ok(())
}

pub(super) fn probe(rpc: &mut Rpc) -> Result<()> {
    rpc.finish_input();
    let output = rpc.collect_text(Some(Instant::now()))?;
    let v: serde_json::Value = serde_json::from_str(&output)?;
    ensure!(
        v["accounts"].is_array()
            && (v["accounts"].as_array().is_some_and(|a| !a.is_empty())
                || std::env::var_os("AMP_API_KEY").is_some_and(|s| !s.is_empty())),
        tr!("Sign in to Amp in the terminal first.")
    );
    Ok(())
}

pub(super) fn valid_thread(id: &str) -> bool {
    id.strip_prefix("T-").is_some_and(|part| {
        !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    })
}

pub(super) fn run(rpc: &mut Rpc, job: &Job) -> Result<String> {
    let text = inline(job);
    let content = json!([{"type":"text","text":text}]);
    rpc.send(json!({"type":"user","message":{"role":"user","content":content}}))?;
    rpc.finish_input();
    rpc.interrupt = Some(Interrupt::Process);
    claude::read_stream(rpc, job)
}
