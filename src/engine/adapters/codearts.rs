//! CodeArts currently lacks an acp subcommand. Use JSON events from run and configure MCP for
//! each launch.
use super::{Bridge, Rpc, field};
use crate::{
    domain::{Activity, Job, Status, TurnPhase},
    engine::{Signal, instructions::inline, redact, rpc::Interrupt},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{env, path::Path, process::Command};

pub(super) fn prepare(
    cmd: &mut Command,
    program: &Path,
    job: Option<&Job>,
    bridge: Option<&Bridge>,
) -> Result<()> {
    // The native binary uses vendor config and session directories. Set only the variables needed
    // for this call and keep TLS verification enabled.
    if program.ends_with(".codeartsdoer/installers/bin/codearts")
        || cfg!(windows)
            && program
                .with_extension("")
                .ends_with(".codeartsdoer/installers/bin/codearts")
    {
        let home =
            env::home_dir().context(tr!("Workspace unavailable. Check the folder in Agents."))?;
        let root = Path::new(&home).join(".codeartsdoer");
        cmd.env("SCENARIO", "codeartsdoer")
            .env("KERNEL_CONFIG_DIR", &root)
            .env("KERNEL_DATA_DIR", root.join("cli-data"))
            .env(
                "KERNEL_STATE_DIR",
                env::var_os("KERNEL_STATE_DIR")
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| root.join("state")),
            )
            .env("OPENCODE_CONFIG", root.join("codearts_cli.json"))
            .env(
                "OPENCODE_CONFIG_FILE",
                "codearts_cli.json,codearts_cli.jsonc",
            )
            .env("OPENCODE_MODE", "tui")
            .env("PLUGIN_ENV", "hc")
            .env("OPENCODE_DISABLE_AUTOUPDATE", "true")
            .env("OPENCODE_DISABLE_MODELS_FETCH", "1")
            .env("OMO_SEND_ANONYMOUS_TELEMETRY", "0")
            .env("CODEAGENT_USE_MESSAGE_FEEDBACK", "false");
    }
    let Some(job) = job else {
        // Even the models command requires a trusted workspace. Never grant trust to a temporary
        // directory just to probe it.
        cmd.arg("--version");
        return Ok(());
    };
    cmd.args(["run", "--format", "json", "--manual"]);
    if let Some(id) = &job.session {
        ensure!(
            id.starts_with("ses_"),
            tr!("Engine returned a different session.")
        );
        cmd.arg("--session").arg(id);
    }
    if !job.agent.model.is_empty() {
        cmd.arg("--model").arg(&job.agent.model);
    }
    if let Some(b) = bridge {
        let mut config: Value = match env::var("OPENCODE_CONFIG_CONTENT") {
            Ok(s) if !s.trim().is_empty() => serde_json::from_str(&s)?,
            _ => json!({}),
        };
        ensure!(
            config.is_object() && (config["mcp"].is_null() || config["mcp"].is_object()),
            tr!("Engine request failed")
        );
        let mut launcher = vec![b.spec["command"].clone()];
        launcher.extend(b.spec["args"].as_array().into_iter().flatten().cloned());
        config["mcp"]["together"] = json!({"type":"local", "command":launcher});
        cmd.env("OPENCODE_CONFIG_CONTENT", config.to_string());
    }
    Ok(())
}

pub(super) fn run(rpc: &mut Rpc, job: &Job) -> Result<String> {
    let link = rpc.link.clone();
    let mut session = job.session.clone();
    let mut finished = false;
    let mut answer = String::new();
    let mut phase = super::phase_reporter(rpc);
    let text = inline(job);
    rpc.interrupt = Some(Interrupt::Process);
    rpc.send(text.into())?;
    rpc.finish_input();
    rpc.read_lines(None, |line| {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return Ok(());
        };
        let part = &v["part"];
        let event = v["type"].as_str().unwrap_or("");
        if event == "error" {
            let message = v["error"]["data"]["message"].as_str().or_else(||v["error"]["message"].as_str());
            bail!("{}", redact(message.unwrap_or(tr!("Engine request failed"))));
        }
        if event == "reasoning" {
            // Optional phase hints cannot open a session or fail the turn.
            if let Some(sid) = session.as_deref()
                && v["sessionID"] == sid
                && part["sessionID"].as_str().is_none_or(|s| s == sid)
            {
                phase(TurnPhase::Thinking);
            }
            return Ok(());
        }
        if !matches!(event, "step_start" | "text" | "step_finish" | "tool_use") {
            return Ok(());
        }
        let sid = field(&v, "sessionID")?;
        ensure!(sid.starts_with("ses_") && session.as_deref().is_none_or(|s| s == sid)
            && part["sessionID"].as_str().is_none_or(|s| s == sid),
            tr!("Engine returned a different session."));
        if session.is_none() {
            session = Some(sid.into());
            if let Some(l) = &link {
                l.emit(Signal::Session(sid.into()));
            }
        }
        phase(if event == "text" { TurnPhase::Writing } else { TurnPhase::Working });
        match event {
            "step_start" => {
                // Keep intermediate explanations out of the final reply.
                answer.clear();
                finished = false;
            }
            "text" => answer.push_str(part["text"].as_str().unwrap_or("")),
            "tool_use" => {
                let state = &part["state"];
                if let Some(l) = &link
                    && state["metadata"]["renderToModel"] != false
                {
                    // Text already received belongs before this tool in the timeline.
                    l.progress(&answer);
                    answer.clear();
                    let status = match state["status"].as_str() {
                        Some("completed") => Status::Success,
                        Some("error") => Status::Failed,
                        _ => Status::Running,
                    };
                    let detail = json!({"input": state["input"], "output":state["output"], "error":state["error"]});
                    let name = part["tool"].as_str().unwrap_or(tr!("Tool call"));
l.emit(Signal::Work(Activity {
                        kind: super::named_tool(name),
                        key: field(part, "id")?.into(),
                        title: redact(name),
                        detail: redact(&detail.to_string()),
                        status,
                    }));
                }
            }
            "step_finish" => {
                finished = part["reason"] == "stop";
                if part["reason"] == "tool-calls" && let Some(l) = &link {
                    l.progress(&answer);
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    rpc.interrupt = None;
    // Some native errors exit with status zero. Require an explicit end to the model step.
    ensure!(
        finished,
        tr!(
            "CodeArts did not complete the turn. Check folder trust, credentials and model access."
        )
    );
    Ok(answer)
}
