//! Negotiate capabilities and establish a session before submitting a prompt.
use super::{field, initialize_params};
use crate::{
    domain::{InstructionMode as Mode, Job, Kind},
    engine::{collaboration::instructions, instructions, rpc::Rpc},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::Path;

fn init(rpc: &mut Rpc) -> Result<Value> {
    let v = rpc.call("initialize", initialize_params())?;
    ensure!(
        v["protocolVersion"] == 1,
        tr!("Unsupported ACP protocol version")
    );
    // Cursor's cursor_login reuses the CLI login. Never start interactive login or write
    // credentials automatically.
    if rpc.engine == Kind::Cursor
        && v["authMethods"]
            .as_array()
            .is_some_and(|a| a.iter().any(|m| m["id"] == "cursor_login"))
    {
        rpc.call("authenticate", json!({"methodId":"cursor_login"}))?;
    }
    Ok(v)
}

pub(super) fn new_session(rpc: &mut Rpc, cwd: &Path) -> Result<Value> {
    init(rpc)?;
    let session = rpc.call("session/new", json!({"cwd":cwd,"mcpServers":[]}))?;
    field(&session, "sessionId")?;
    Ok(session)
}
pub(in crate::engine::adapters) fn probe(rpc: &mut Rpc, cwd: &Path) -> Result<()> {
    new_session(rpc, cwd)?;
    Ok(())
}
fn resume_method(rpc: &Rpc, hello: &Value) -> Option<&'static str> {
    let caps = &hello["agentCapabilities"];
    if rpc.engine.single_turn_chat() {
        None
    } else if caps["loadSession"] == true {
        Some("session/load")
    } else if caps["sessionCapabilities"]["resume"].is_object() {
        Some("session/resume")
    } else {
        None
    }
}

fn supports_prompt(hello: &Value) -> bool {
    hello["agentCapabilities"]["sessionCapabilities"]["systemPrompt"].is_object()
}

fn rejects_prompt(error: &Value) -> bool {
    instructions::rejected_field(error, &["systemprompt", "system_prompt", "system prompt"])
}

fn vendor_setup(rpc: &mut Rpc, job: &Job, hello: &Value) -> Result<Value> {
    let choice = instructions::vendor(job, &hello["agentInfo"], &rpc.cancel)?;
    if !matches!(
        choice.mode,
        Mode::OpenCode | Mode::AppendFile | Mode::KimiAgent
    ) {
        rpc.instructions = choice;
        return Ok(hello.clone());
    }
    // Environment and flags must be ready at spawn. The first process has only
    // negotiated capabilities; it has no session, user input or MCP client yet.
    rpc.restart(job, choice)?;
    let configured = rpc.initialize_with_options(job, init)?;
    ensure!(
        configured["agentInfo"] == hello["agentInfo"]
            && supports_prompt(&configured) == supports_prompt(hello),
        tr!("The engine changed during startup. Try again.")
    );
    Ok(configured)
}

pub(super) fn setup(rpc: &mut Rpc, job: &Job) -> Result<(String, Value, bool)> {
    let mut hello = init(rpc)?;
    // A bound Kimi agent is restored with the session. Appending the same instructions
    // again after an upgrade would duplicate them.
    let bound = rpc.engine == Kind::Kimi
        && job.session.is_some()
        && job.previous_instructions == Some(Mode::KimiAgent)
        && resume_method(rpc, &hello).is_some();
    let mut standard = !bound && supports_prompt(&hello);
    loop {
        if bound {
            rpc.instructions.mode = Mode::KimiAgent;
        } else if standard {
            rpc.instructions.mode = Mode::Acp;
        } else {
            hello = vendor_setup(rpc, job, &hello)?;
        }
        let resume = resume_method(rpc, &hello);
        let servers: Vec<_> = rpc.bridge.iter().map(|b| &b.spec).collect();
        let mut params = json!({"cwd":job.agent.cwd,"mcpServers":servers});
        if standard {
            params["systemPrompt"] =
                json!({"mode":"append","content":[{"type":"text","text":instructions(job)}]});
        }
        let previous = job.session.as_deref().zip(resume);
        let method = if let Some((sid, method)) = previous {
            params["sessionId"] = json!(sid);
            method
        } else {
            "session/new"
        };
        let response = rpc.call_optional(method, params, |error| standard && rejects_prompt(error));
        let response = if previous.is_some() {
            response.context(tr!("Could not resume the previous session. This turn did not run. Send a new message in the same chat."))?
        } else {
            response?
        };
        let Some(session) = response else {
            // The agent explicitly rejected systemPrompt before creating/loading
            // the session. Never retry a prompt, a timeout or an ambiguous failure.
            ensure!(standard, tr!("Engine request failed"));
            standard = false;
            continue;
        };
        let sid = if let Some((sid, _)) = previous {
            ensure!(
                session["sessionId"].as_str().is_none_or(|id| id == sid),
                tr!("Engine returned a different session.")
            );
            sid.to_owned()
        } else {
            if job.session.is_some() {
                rpc.forget_session();
            }
            field(&session, "sessionId")?.to_owned()
        };
        if rpc.instructions.mode == Mode::Goose {
            let result = rpc.call_optional(
                "_goose/unstable/session/system-prompt/set",
                json!({"sessionId":sid,"mode":"append","key":"together","text":instructions(job)}),
                |error| error["code"] == -32601,
            )?;
            if result.is_none() {
                rpc.rejected_instructions(job);
            }
        }
        return Ok((sid, session, resume.is_some()));
    }
}
