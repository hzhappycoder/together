//! Claude Code's bidirectional stream-json protocol. Pass prompts through stdin to keep
//! conversations out of process arguments.
use super::{Bridge, Model, Rpc, field};
use crate::{
    domain::{Activity, Job, Kind, Status, TurnPhase},
    engine::{Signal, collaboration::tools, redact, rpc::Interrupt},
};
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::{collections::HashMap, process::Command, time::Instant};

pub(super) fn prepare(cmd: &mut Command, job: Option<&Job>, bridge: Option<&Bridge>) {
    cmd.args([
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--permission-prompt-tool",
        "stdio",
    ])
    .env("DISABLE_AUTOUPDATER", "1");
    if let Some(b) = bridge {
        let server = json!({"command":b.spec["command"],"args":b.spec["args"]});
        cmd.arg("--mcp-config")
            .arg(json!({"mcpServers":{"together":server}}).to_string());
    } else {
        cmd.args([
            "--no-session-persistence",
            "--tools",
            "",
            "--strict-mcp-config",
        ]);
    }
    if let Some(job) = job {
        if let Some(id) = &job.session {
            cmd.arg("--resume").arg(id);
        }
        if !job.agent.model.is_empty() && job.agent.model != "default" {
            cmd.arg("--model").arg(&job.agent.model);
        }
        if !job.agent.effort.is_empty() {
            cmd.arg("--effort").arg(&job.agent.effort);
        }
    }
}

fn initialize(rpc: &mut Rpc) -> Result<Value> {
    rpc.send(
        json!({"type":"control_request","request_id":"init","request":{"subtype":"initialize"}}),
    )?;
    let start = Instant::now();
    loop {
        let v = rpc.read(Some(start))?;
        if v["type"] == "control_request" {
            respond(rpc, &v)?;
        }
        let response = &v["response"];
        if v["type"] == "control_response" && response["request_id"] == "init" {
            ensure!(
                response["subtype"] == "success" && response["response"].is_object(),
                "{}",
                redact(&response["error"].to_string())
            );
            return Ok(response["response"].clone());
        }
        if v["type"] == "result" {
            bail!("{}", failure(&v));
        }
    }
}

pub(super) fn probe(rpc: &mut Rpc) -> Result<()> {
    let init = initialize(rpc)?;
    let account = &init["account"];
    ensure!(
        account["tokenSource"] != "none"
            || account["apiKeySource"]
                .as_str()
                .is_some_and(|s| !s.is_empty() && s != "none")
            || account["email"].is_string()
            || account["apiProvider"]
                .as_str()
                .is_some_and(|s| s != "firstParty"),
        tr!("Sign in to Claude Code or configure a provider in the terminal first.")
    );
    Ok(())
}

pub(super) fn models(rpc: &mut Rpc) -> Result<Vec<Model>> {
    let init = initialize(rpc)?;
    Ok(init["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let name = m["value"].as_str()?.to_owned();
            let efforts = m["supportedEffortLevels"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(String::from))
                .collect();
            Some(Model {
                is_default: name == "default",
                name,
                efforts,
                ..Default::default()
            })
        })
        .collect())
}

fn respond(rpc: &mut Rpc, v: &Value) -> Result<()> {
    let id = field(v, "request_id")?;
    let r = &v["request"];
    if r["subtype"] != "can_use_tool" {
        return rpc.send(json!({
            "type":"control_response",
            "response":{"request_id":id,"subtype":"error","error":tr!("Unsupported host request")}
        }));
    }
    let name = r["tool_name"].as_str().unwrap_or("");
    let input = &r["input"];
    let scoped = rpc.bridge.as_ref().is_some_and(Bridge::connected)
        && name
            .strip_prefix("mcp__together__")
            .is_some_and(|n| tools().iter().any(|t| t["name"] == n));
    let allowed = matches!(rpc.interrupt, Some(Interrupt::Claude { .. }))
        && !name.is_empty()
        && input.is_object()
        && (scoped || rpc.ask(tr!("Use tool"), r) == Some(true));
    let decision = if allowed {
        json!({"behavior":"allow","updatedInput":input})
    } else {
        json!({"behavior":"deny","message":tr!("Permission denied")})
    };
    rpc.send(json!({"type":"control_response","response":{"subtype":"success","request_id":id,"response":decision}}))
}

fn failure(v: &Value) -> String {
    redact(
        &v["result"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| {
                if v["errors"].is_array() {
                    v["errors"].to_string()
                } else {
                    tr!("Engine request failed").into()
                }
            }),
    )
}

pub(super) fn run(rpc: &mut Rpc, job: &Job) -> Result<String> {
    let result = turn(rpc, job);
    if let Err(e) = &result
        && job.session.is_some()
        && e.to_string()
            .to_lowercase()
            .contains("no conversation found")
    {
        rpc.forget_session();
    }
    result
}

fn turn(rpc: &mut Rpc, job: &Job) -> Result<String> {
    rpc.initialize_with_options(job, initialize)?;
    let text = rpc.turn_input(job);
    rpc.send(json!({"type":"user","message":{"role":"user","content":text},"parent_tool_use_id":null,"session_id":job.session.as_deref().unwrap_or("")}))?;
    rpc.interrupt = Some(Interrupt::Claude {
        session: job.session.clone(),
    });
    read_stream(rpc, job)
}

pub(super) fn read_stream(rpc: &mut Rpc, job: &Job) -> Result<String> {
    let mut calls = HashMap::<String, Activity>::new();
    let mut phase = super::phase_reporter(rpc);
    let mut session = job.session.clone();
    loop {
        let v = rpc.read(None)?;
        if v["type"] == "control_request" {
            respond(rpc, &v)?;
            continue;
        }
        if !v["parent_tool_use_id"].is_null() {
            continue;
        }
        if v["type"] == "stream_event" && session.as_deref() == v["session_id"].as_str() {
            let event = &v["event"];
            match event["type"].as_str() {
                Some("content_block_start") => {
                    phase(match event["content_block"]["type"].as_str() {
                        Some("thinking") => TurnPhase::Thinking,
                        Some("text") => TurnPhase::Writing,
                        _ => TurnPhase::Working,
                    })
                }
                Some("content_block_stop" | "message_stop") => phase(TurnPhase::Working),
                _ => {}
            }
            continue;
        }
        if v["type"] == "system" && v["subtype"] == "init" || v["type"] == "result" {
            if let Some(id) = v["session_id"].as_str().filter(|s| !s.is_empty()) {
                ensure!(
                    session.as_deref().is_none_or(|s| s == id)
                        && (rpc.engine != Kind::Amp || super::amp::valid_thread(id)),
                    tr!("Engine returned a different session.")
                );
                if session.is_none()
                    && let Some(link) = &rpc.link
                {
                    session = Some(id.into());
                    if let Some(Interrupt::Claude { session: expected }) = &mut rpc.interrupt {
                        expected.clone_from(&session);
                    }
                    link.emit(Signal::Session(id.into()));
                }
            }
            if v["type"] == "result" {
                rpc.interrupt = None;
                ensure!(
                    v["subtype"] == "success" && v["is_error"] != true,
                    "{}",
                    failure(&v)
                );
                return Ok(v["result"].as_str().unwrap_or("").to_owned());
            }
            if let (Some(l), Some(model)) = (&rpc.link, v["model"].as_str()) {
                l.run_info(
                    tr!("Model · {}", model),
                    tr!("Workspace: {}", job.agent.cwd.display()),
                );
            }
        }
        let Some(link) = &rpc.link else { continue };
        if v["type"] == "assistant" {
            phase(TurnPhase::Working);
        }
        let blocks = v["message"]["content"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        let has_tool = v["type"] == "assistant" && blocks.iter().any(|b| b["type"] == "tool_use");
        for b in blocks {
            if has_tool
                && b["type"] == "text"
                && let Some(text) = b["text"].as_str()
            {
                link.progress(text);
            }
            if v["type"] == "assistant" && b["type"] == "tool_use" {
                let key = field(b, "id")?.to_owned();
                let name = field(b, "name")?;
                let a = Activity {
                    kind: super::named_tool(name),
                    key: key.clone(),
                    title: redact(name),
                    detail: redact(&b["input"].to_string()),
                    status: Status::Running,
                };
                link.emit(Signal::Work(a.clone()));
                calls.insert(key, a);
            } else if v["type"] == "user"
                && b["type"] == "tool_result"
                && let Some(mut a) = b["tool_use_id"].as_str().and_then(|key| calls.remove(key))
            {
                a.status = if b["is_error"] == true {
                    Status::Failed
                } else {
                    Status::Success
                };
                a.detail = redact(&format!("{}\n{}", a.detail, b["content"]));
                link.emit(Signal::Work(a));
            }
        }
    }
}
