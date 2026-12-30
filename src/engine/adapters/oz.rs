//! Local Warp Oz tasks. Explain native permissions before activation and read only structured
//! terminal replies.
use super::{Bridge, Rpc, field};
use crate::{
    domain::{Activity, ActivityKind, Job, Status, TurnPhase},
    engine::{Link, Signal, instructions::inline, redact, rpc::Interrupt},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{collections::HashMap, process::Command, time::Instant};
use tempfile::TempDir;

pub(super) fn prepare(
    cmd: &mut Command,
    job: Option<&Job>,
    bridge: Option<&Bridge>,
    link: Option<&Link>,
) -> Result<Option<TempDir>> {
    let Some(job) = job else {
        cmd.args(["whoami", "--output-format", "json"]);
        return Ok(None);
    };
    let link = link.context(tr!("Warp Oz requires approval for every task."))?;
    let profile = std::env::var("TOGETHER_OZ_PROFILE")
        .ok()
        .filter(|s| !s.trim().is_empty());
    ensure!(link.ask_once(
        tr!("Start a Warp Oz task").to_string(),
        tr!("Oz can modify files, run commands and use tools without further prompts. This approval covers one local task.\n\nWorkspace\n{}\n\nWarp profile\n{}",
            job.agent.cwd.display(), profile.as_deref().unwrap_or(tr!("Default")))
    ), tr!("Warp Oz was not started."));
    let mut config = json!({"base_prompt":inline(job)});
    if let Some(b) = bridge {
        config["mcp_servers"] =
            json!({"together":{"command":b.spec["command"],"args":b.spec["args"]}});
    }
    if !job.agent.model.is_empty() {
        config["model_id"] = json!(job.agent.model);
    }
    let dir = super::private_dir()?;
    let path = dir.path().join("request.json");
    std::fs::write(&path, serde_json::to_vec(&config)?)?;
    // Oz requires --prompt. Pass the task in a private file for this turn to keep user text out
    // of process arguments.
    cmd.args([
        "agent",
        "run",
        "--output-format",
        "ndjson",
        "--prompt",
        tr!("Respond to the request above, following its output format."),
        "--file",
    ])
    .arg(path);
    if let Some(id) = profile {
        cmd.arg("--profile").arg(id);
    }
    Ok(Some(dir))
}

pub(super) fn probe(rpc: &mut Rpc) -> Result<()> {
    rpc.finish_input();
    let account: Value = serde_json::from_str(&rpc.collect_text(Some(Instant::now()))?)?;
    field(&account, "uid")?;
    Ok(())
}

pub(super) fn run(rpc: &mut Rpc, job: &Job) -> Result<String> {
    if job.session.is_some() {
        rpc.forget_session();
    }
    rpc.interrupt = Some(Interrupt::Process);
    rpc.finish_input();
    let link = rpc.link.clone();
    let mut calls: HashMap<String, Activity> = HashMap::new();
    let mut answer = String::new();
    let mut phase = super::phase_reporter(rpc);
    rpc.read_lines(None, |line| {
        if line.trim().is_empty() {
            return Ok(());
        }
        let event: Value = serde_json::from_str(line)?;
        // Oz emits whole paragraphs. Treat text before tool calls as progress and keep reasoning
        // and tool results out of the reply.
        match event["type"].as_str() {
            Some("agent_reasoning") => phase(TurnPhase::Thinking),
            Some("agent") => {
                phase(TurnPhase::Writing);
                let text = field(&event, "text")?;
                ensure!(
                    answer.len() + text.len() < 8 * 1024 * 1024,
                    tr!("Engine request failed")
                );
                if !answer.is_empty() {
                    answer.push_str("\n\n");
                }
                answer.push_str(text);
            }
            Some(kind @ ("tool_call" | "tool_error" | "tool_canceled" | "tool_result")) => {
                phase(TurnPhase::Working);
                if let Some(l) = &link {
                    if kind == "tool_call" {
                        l.progress(&answer);
                    }
                    // Without a call ID we cannot safely pair concurrent invocations.
                    let key = event["tool_call_id"].as_str().unwrap_or_default();
                    let status = match kind {
                        "tool_error" => Status::Failed,
                        "tool_canceled" => Status::Stopped,
                        "tool_call" if key.is_empty() => Status::Info,
                        "tool_call" => Status::Running,
                        _ => Status::Success,
                    };
                    let mut action = calls.remove(key).unwrap_or_else(|| Activity {
                        kind: ActivityKind::Tool,
                        key: key.to_owned(),
                        ..Activity::new(tr!("Tool call"), "", Status::Info)
                    });
                    action.status = status;
                    if let Some(name) = event["tool"].as_str() {
                        action.kind = super::named_tool(name);
                        action.title = redact(name);
                    }
                    if !event["arguments"].is_null() {
                        action.detail = redact(&event["arguments"].to_string());
                    }
                    for value in [&event["result"], &event["error"]] {
                        if !value.is_null() {
                            action.detail = redact(format!("{}\n{value}", action.detail).trim());
                        }
                    }
                    if action.status == Status::Running {
                        calls.insert(key.to_owned(), action.clone());
                    }
                    l.emit(Signal::Work(action));
                }
                answer.clear();
            }
            Some("error") => anyhow::bail!(tr!("Engine request failed")),
            _ => {}
        }
        Ok(())
    })?;
    rpc.interrupt = None;
    ensure!(
        !answer.trim().is_empty(),
        tr!("No answer returned. Check the model and sign-in in the terminal.")
    );
    Ok(answer)
}
