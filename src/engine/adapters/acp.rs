mod events;
mod models;
mod session;

use models::configure;
pub(super) use models::models;
pub(super) use session::probe;
use session::setup;

use super::{Model, field};
use crate::{
    domain::{Job, Kind, Status, TurnPhase},
    engine::{
        Signal, redact,
        rpc::{self, Rpc},
    },
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::time::Duration;

const MCP_COLD_START: Duration = Duration::from_secs(5);

pub(super) fn prepare(
    cmd: &mut std::process::Command,
    kind: Kind,
    job: Option<&Job>,
    has_bridge: bool,
) {
    match kind {
        Kind::DeepAgents => {
            if let Some(job) = job.filter(|j| !j.agent.model.is_empty()) {
                cmd.arg("--model").arg(&job.agent.model);
            }
        }
        Kind::Droid => {
            cmd.env("DROID_DISABLE_AUTO_UPDATE", "true")
                .env("FACTORY_DROID_AUTO_UPDATE_ENABLED", "false");
        }
        Kind::Auggie => {
            cmd.env("AUGMENT_DISABLE_AUTO_UPDATE", "1");
        }
        Kind::Kimi => {
            cmd.env("KIMI_CODE_NO_AUTO_UPDATE", "1");
            // Kimi can freeze its initial tool list before ACP receives session/prompt.
            // Waiting on the Together side alone cannot restore those tools.
            let key = "KIMI_MCP_STARTUP_WAIT_MS";
            if has_bridge && std::env::var_os(key).is_none() {
                cmd.env(key, MCP_COLD_START.as_millis().to_string());
            }
        }
        Kind::Cline => {
            cmd.env("CLINE_SESSION_BACKEND_MODE", "local");
        }
        Kind::Gemini => {
            cmd.env("NO_BROWSER", "true");
        }
        Kind::Muse => {
            cmd.env("MUSE_EXPERIMENTAL_ACP", "on");
        }
        Kind::VtCode => {
            cmd.env("VT_ACP_ENABLED", "1")
                .env("VT_ACP_ZED_ENABLED", "1");
        }
        _ => {}
    }
}

pub(in crate::engine) fn initialize_params() -> Value {
    json!({
        "protocolVersion": 1,
        "clientCapabilities": {
            "fs": {"readTextFile": false, "writeTextFile": false},
            "terminal": false
        },
        "clientInfo": {"name":"together", "version":env!("CARGO_PKG_VERSION")}
    })
}

pub(super) fn run(rpc: &mut Rpc, job: &Job) -> Result<String> {
    let (sid, session, resumable) = setup(rpc, job)?;
    let a = &job.agent;
    let selected = if rpc.engine == Kind::DeepAgents {
        // This command reads --model only at startup and lacks session/set_model.
        (!a.model.is_empty()).then(|| a.model.clone())
    } else {
        configure(rpc, &sid, &session, &a.model, &a.effort)?.0
    };
    if let Some(l) = &rpc.link {
        if rpc.engine.chat_only() && !rpc.engine.single_turn_chat() {
            l.note(
                tr!("No connection to collaboration tools"),
                tr!(
                    "{} can chat but cannot use per-session MCP tools.",
                    rpc.engine.title()
                ),
                Status::Info,
            );
        }
        if resumable {
            l.emit(Signal::Session(sid.clone()));
        } else if !rpc.engine.single_turn_chat() {
            l.note(
                tr!("Engine does not support session resumption"),
                tr!("This turn uses a new session. Agents can use collaboration tools to review chats they took part in. Earlier messages will not be resent automatically."),
                Status::Info,
            );
        }
        if let Some(model) = selected {
            l.run_info(
                tr!("Model · {}", model),
                tr!("Workspace: {}", a.cwd.display()),
            )
        }
    }
    match rpc.engine {
        Kind::Kimi | Kind::CodexAcp => rpc.wait_for_bridge(MCP_COLD_START)?,
        Kind::Qwen | Kind::Vibe | Kind::Crush => rpc.wait_for_bridge(Duration::from_secs(2))?,
        _ => {}
    }
    let text = rpc.turn_input(job);
    let id = rpc.request(
        "session/prompt",
        json!({"sessionId":sid,"prompt":[{"type":"text","text":text}]}),
    )?;
    rpc.interrupt = Some(rpc::Interrupt::Acp {
        session: sid.clone(),
        prompt: id,
    });
    // pi-acp can send startup instructions after the first prompt. Skip only the first block if
    // it exactly matches this session's instructions.
    let mut startup = session["_meta"]["piAcp"]["startupInfo"]
        .as_str()
        .filter(|_| rpc.engine == Kind::PiAcp);
    let mut output = String::new();
    // A tool start bounds the preceding public message, even when the
    // engine streamed it in many chunks. Keep the original reply intact.
    let mut reported = 0;
    let mut tools = events::ToolEvents::default();
    let mut phase = super::phase_reporter(rpc);
    loop {
        let mut v = rpc.read(None)?;
        tools.enrich(rpc.engine, &sid, &mut v);
        if rpc.respond(&v)? {
            continue;
        }
        if v["id"] == id {
            rpc.interrupt = None;
            let result = Rpc::result(v)?;
            ensure!(
                result["stopReason"] == "end_turn",
                tr!(
                    "Engine interrupted. Reason: {}. {}",
                    result["stopReason"],
                    redact(&output)
                )
            );
            if let Some(l) = &rpc.link
                && let Some(tokens) = result["usage"]["totalTokens"].as_u64().filter(|&n| n > 0)
            {
                l.run_info(
                    tr!("Tokens this turn: {}", tokens),
                    result["usage"].to_string(),
                );
            }
            return Ok(output);
        }
        if v["method"] != "session/update" || v["params"]["sessionId"] != sid {
            continue;
        }
        let u = &v["params"]["update"];
        match u["sessionUpdate"].as_str().unwrap_or("") {
            "agent_thought_chunk" => phase(TurnPhase::Thinking),
            "agent_message_chunk" if u["content"]["type"] == "text" => {
                let text = u["content"]["text"].as_str().unwrap_or("");
                if startup.take() != Some(text) {
                    phase(TurnPhase::Writing);
                    output.push_str(text);
                }
            }
            "plan" => {
                phase(TurnPhase::Working);
                if let Some(link) = &rpc.link {
                    link.plan(None, &u["entries"], "content");
                }
            }
            "tool_call" | "tool_call_update" => {
                let Some(l) = &rpc.link else { continue };
                if let Some(action) = tools.update(rpc.engine, u) {
                    phase(TurnPhase::Working);
                    if u["sessionUpdate"] == "tool_call" && output.len() > reported {
                        l.progress(&output[reported..]);
                        reported = output.len();
                    }
                    l.emit(Signal::Work(action));
                }
            }
            "usage_update" => {
                if let Some(l) = &rpc.link
                    && let Some(n) = u["used"].as_u64().filter(|&n| n > 0)
                {
                    l.usage(tr!("Context used: {} tokens", n), String::new())
                }
            }
            _ => {}
        }
    }
}
