//! Pi's native JSONL RPC. A temporary extension registers tools for this turn without changing
//! the user's Pi configuration.
use super::{Bridge, Model, Rpc, field};
use crate::{
    domain::{Activity, InstructionMode, Job, Status, TurnPhase},
    engine::{
        Signal,
        collaboration::tools,
        instructions::{self, Choice, Finding},
        redact,
        rpc::Interrupt,
    },
};
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::{process::Command, time::Instant};

pub(super) fn prepare(
    cmd: &mut Command,
    _job: Option<&Job>,
    bridge: Option<&Bridge>,
) -> Result<()> {
    if let Some(b) = bridge {
        let path = b.directory().join("together.mjs");
        let config = format!(
            "const endpoint = {};\nconst tools = {};\nconst permissionDenied = {};\n",
            b.spec["args"][1],
            json!(tools()),
            json!(tr!("Permission denied"))
        );
        std::fs::write(&path, config + include_str!("pi-tools.mjs"))?;
        cmd.arg("--extension").arg(path);
    } else {
        cmd.args(["--no-session", "--no-tools"]);
    }
    Ok(())
}

fn ui(rpc: &mut Rpc, v: &Value) -> Result<()> {
    let id = &v["id"];
    let response = match v["method"].as_str() {
        Some("confirm") => {
            let allowed = matches!(rpc.interrupt, Some(Interrupt::Pi))
                && rpc.ask(tr!("Use tool"), v) == Some(true);
            json!({"type":"extension_ui_response","id":id,"confirmed":allowed})
        }
        Some("select" | "input" | "editor") => {
            json!({"type":"extension_ui_response","id":id,"cancelled":true})
        }
        _ => return Ok(()),
    };
    rpc.send(response)
}

fn result(v: &Value) -> Result<Value> {
    ensure!(
        v["success"] == true,
        "{}",
        redact(v["error"].as_str().unwrap_or(tr!("Engine request failed")))
    );
    Ok(v["data"].clone())
}

fn call(rpc: &mut Rpc, mut command: Value) -> Result<Value> {
    rpc.id += 1;
    let id = rpc.id.to_string();
    command["id"] = json!(id);
    rpc.send(command)?;
    let start = Instant::now();
    loop {
        let v = rpc.read(Some(start))?;
        if v["type"] == "extension_ui_request" {
            ui(rpc, &v)?;
        }
        if v["type"] == "response" && v["id"] == id {
            return result(&v);
        }
    }
}

pub(super) fn probe(rpc: &mut Rpc) -> Result<()> {
    let state = call(rpc, json!({"type":"get_state"}))?;
    field(&state, "sessionId")?;
    ensure!(
        state["model"]["id"]
            .as_str()
            .is_some_and(|id| id != "unknown" && !id.is_empty()),
        tr!("Configure a model in Pi first.")
    );
    Ok(())
}

pub(super) fn models(rpc: &mut Rpc) -> Result<Vec<Model>> {
    let data = call(rpc, json!({"type":"get_available_models"}))?;
    let state = call(rpc, json!({"type":"get_state"})).unwrap_or_default();
    Ok(data["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let name = format!("{}/{}", v["provider"].as_str()?, v["id"].as_str()?);
            let efforts = if v["reasoning"] == true {
                ["off", "minimal", "low", "medium", "high", "xhigh", "max"]
                    .into_iter()
                    .filter(|level| {
                        v["thinkingLevelMap"]
                            .get(level)
                            .map_or(!matches!(*level, "xhigh" | "max"), Value::is_string)
                    })
                    .map(String::from)
                    .collect()
            } else {
                vec![]
            };
            let is_default =
                state["model"]["provider"] == v["provider"] && state["model"]["id"] == v["id"];
            Some(Model {
                name,
                efforts,
                is_default,
                default_effort: state["thinkingLevel"]
                    .as_str()
                    .filter(|_| is_default)
                    .map(String::from),
            })
        })
        .collect())
}

fn prompt_confirmed(bridge: &Bridge, state: &Value) -> Option<bool> {
    let report = instructions::read_result(&bridge.directory().join("instruction-count"), 4096)?;
    let value: Value = serde_json::from_str(&report).ok()?;
    if value["id"].as_str()? != state["sessionId"].as_str()? {
        return None;
    }
    Some(value["count"].as_u64()? == 1)
}

fn configure(rpc: &mut Rpc, job: &Job) -> Result<bool> {
    if let Some(path) = &job.session {
        let file = std::path::Path::new(path);
        if !file.is_absolute() || !file.is_file() || file.extension().is_none_or(|e| e != "jsonl") {
            rpc.forget_session();
            bail!(tr!(
                "Could not resume the previous session. This turn did not run. Send a new message in the same chat."
            ));
        }
        let response = call(rpc, json!({"type":"switch_session","sessionPath":path}))?;
        ensure!(response["cancelled"] != true, tr!("Canceled"));
    }
    let a = &job.agent;
    if !a.model.is_empty() {
        let Some((provider, id)) = a.model.split_once('/') else {
            bail!(tr!("Use provider/model for Pi."))
        };
        call(
            rpc,
            json!({"type":"set_model","provider":provider,"modelId":id}),
        )?;
    }
    if !a.effort.is_empty() {
        call(rpc, json!({"type":"set_thinking_level","level":a.effort}))?;
    }
    let state = call(rpc, json!({"type":"get_state"}))?;
    ensure!(
        a.effort.is_empty() || state["thinkingLevel"] == a.effort,
        tr!("Engine did not confirm the selected reasoning effort")
    );
    let model = &state["model"];
    ensure!(
        model["id"] != "unknown",
        tr!("Configure a model in Pi first.")
    );
    let model = format!("{}/{}", field(model, "provider")?, field(model, "id")?);
    ensure!(
        a.model.is_empty() || model == a.model,
        tr!("Engine did not apply the selected model")
    );
    if let Some(link) = &rpc.link {
        ensure!(
            rpc.bridge.as_ref().is_some_and(Bridge::connected),
            tr!("No connection to collaboration tools")
        );
        let path = field(&state, "sessionFile")?;
        ensure!(
            job.session.as_deref().is_none_or(|s| s == path),
            tr!("Engine returned a different session.")
        );
        if rpc.instructions.mode == InstructionMode::AppendFile
            && let Some(verified) = rpc
                .bridge
                .as_ref()
                .and_then(|b| prompt_confirmed(b, &state))
        {
            if !verified {
                return Ok(false);
            }
            rpc.instructions.finding = Some(Finding::CurrentPrompt);
        }
        link.emit(Signal::Session(path.into()));
        link.run_info(
            tr!("Model · {}", model),
            tr!("Workspace: {}", a.cwd.display()),
        );
    }
    Ok(true)
}

pub(super) fn run(rpc: &mut Rpc, job: &Job) -> Result<String> {
    if !rpc.initialize_with_options(job, |rpc| configure(rpc, job))? {
        // Drop the file option before switching channels. No prompt has been sent.
        rpc.restart(
            job,
            Choice {
                mode: InstructionMode::Inline,
                finding: Some(Finding::PromptMismatch),
            },
        )?;
        configure(rpc, job)?;
    }
    let text = rpc.turn_input(job);
    rpc.send(json!({"id":"turn","type":"prompt","message":text}))?;
    rpc.interrupt = Some(Interrupt::Pi);
    let mut last = Value::Null;
    let mut arguments = std::collections::HashMap::new();
    let mut accepted = false;
    let mut settled = false;
    let mut phase = super::phase_reporter(rpc);
    let start = Instant::now();
    while !accepted || !settled {
        let v = rpc.read((!accepted).then_some(start))?;
        match v["type"].as_str() {
            Some("response") if v["id"] == "turn" => {
                let data = result(&v)?;
                ensure!(
                    data["disposition"] != "handled",
                    tr!("Engine request failed")
                );
                accepted = true;
            }
            Some("extension_ui_request") => ui(rpc, &v)?,
            Some("message_update") => match v["assistantMessageEvent"]["type"].as_str() {
                Some("thinking_start" | "thinking_delta") => phase(TurnPhase::Thinking),
                Some("text_start" | "text_delta") => phase(TurnPhase::Writing),
                Some("thinking_end" | "text_end" | "toolcall_start") => phase(TurnPhase::Working),
                _ => {}
            },
            Some("message_end") if v["message"]["role"] == "assistant" => {
                phase(TurnPhase::Working);
                last = v["message"].clone();
                if let Some(link) = &rpc.link
                    && let Some(parts) = last["content"].as_array()
                    && parts.iter().any(|b| b["type"] == "toolCall")
                {
                    for text in parts
                        .iter()
                        .filter(|b| b["type"] == "text")
                        .filter_map(|b| b["text"].as_str())
                    {
                        link.progress(text);
                    }
                }
            }
            Some("tool_execution_start" | "tool_execution_end") => {
                phase(TurnPhase::Working);
                if let Some(link) = &rpc.link {
                    let key = field(&v, "toolCallId")?.to_owned();
                    let (detail, status) = if v["type"] == "tool_execution_start" {
                        let input = redact(&v["args"].to_string());
                        arguments.insert(key.clone(), input.clone());
                        (input, Status::Running)
                    } else {
                        (
                            redact(&format!(
                                "{}\n{}",
                                arguments.remove(&key).unwrap_or_default(),
                                v["result"]["content"]
                            )),
                            if v["isError"] == true {
                                Status::Failed
                            } else {
                                Status::Success
                            },
                        )
                    };
                    let name = field(&v, "toolName")?;
                    link.emit(Signal::Work(Activity {
                        kind: super::named_tool(name),
                        key,
                        title: redact(name),
                        detail,
                        status,
                    }));
                }
            }
            Some("agent_settled") => {
                ensure!(v["aborted"] != true, tr!("Canceled"));
                settled = true;
            }
            // Older versions omit agent_settled and willRetry.
            Some("agent_end") if v.get("willRetry").is_none() => settled = true,
            _ => {}
        }
    }
    rpc.interrupt = None;
    ensure!(
        !last.is_null() && !matches!(last["stopReason"].as_str(), Some("error" | "aborted")),
        "{}",
        redact(
            last["errorMessage"]
                .as_str()
                .unwrap_or(tr!("Engine request failed"))
        )
    );
    Ok(last["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["type"] == "text")
        .filter_map(|b| b["text"].as_str())
        .collect())
}
