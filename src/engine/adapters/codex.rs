use super::{Model, field};
use crate::{
    domain::{Activity, ActivityKind, InstructionMode, Job, Status, TurnPhase},
    engine::{
        Signal,
        collaboration::{instructions, tools},
        instructions::rejected_field,
        redact,
        rpc::{self, Rpc},
    },
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

/// A file approval may refer only to a live change in this turn.
pub(in crate::engine) struct CodexTurn {
    pub thread: String,
    pub turn: String,
    pub steer_id: Option<u64>,
    pub operations: std::collections::HashSet<String>,
    pub files: std::collections::HashMap<String, Value>,
}

fn init(rpc: &mut Rpc) -> Result<Value> {
    let hello = rpc.call("initialize",json!({"clientInfo":{"name":"together","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":true}}))?;
    rpc.send(json!({"jsonrpc":"2.0","method":"initialized","params":{}}))?;
    Ok(hello)
}
pub(super) fn probe(rpc: &mut Rpc) -> Result<()> {
    init(rpc)?;
    let account = rpc.call("account/read", json!({"refreshToken":false}))?;
    ensure!(
        account["requiresOpenaiAuth"] != true || !account["account"].is_null(),
        tr!("Run codex login in your terminal first")
    );
    Ok(())
}
pub(super) fn models(rpc: &mut Rpc) -> Result<Vec<Model>> {
    init(rpc)?;
    let mut list = vec![];
    let mut cursor = Value::Null;
    loop {
        let result = rpc.call("model/list", json!({"limit":100,"cursor":cursor}))?;
        for model in result["data"].as_array().into_iter().flatten() {
            if model["hidden"] == true {
                continue;
            }
            let name = field(model, "model")?.to_owned();
            let efforts = model["supportedReasoningEfforts"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s["reasoningEffort"].as_str().map(String::from))
                .collect();
            list.push(Model {
                name,
                efforts,
                is_default: model["isDefault"] == true,
                default_effort: model["defaultReasoningEffort"].as_str().map(String::from),
            })
        }
        let next = &result["nextCursor"];
        if !next.is_string() || next == &cursor {
            break;
        }
        cursor = next.clone()
    }
    // A local preference takes precedence over the catalog's suggested default.
    if let Ok(result) = rpc.call("config/read", json!({})) {
        let config = &result["config"];
        for model in &mut list {
            if let Some(name) = config["model"].as_str().filter(|s| !s.is_empty()) {
                model.is_default = name == model.name;
            }
            if let Some(effort) = config["model_reasoning_effort"].as_str() {
                model.default_effort = Some(effort.to_owned());
            }
        }
    }
    Ok(list)
}
pub(super) fn run(rpc: &mut Rpc, job: &Job) -> Result<String> {
    let hello = init(rpc)?;
    let a = &job.agent;
    let mut params = json!({"cwd":a.cwd});
    if !a.model.is_empty() {
        params["model"] = json!(a.model)
    }
    let result = if let Some(sid) = &job.session {
        params["threadId"] = json!(sid);
        params["excludeTurns"] = json!(true);
        rpc.call("thread/resume", params)
            .context(tr!("Could not resume the previous session. This turn did not run. Send a new message in the same chat."))?
    } else {
        rpc.check_codex(job, hello["userAgent"].as_str().unwrap_or_default())?;
        let separate = rpc.instructions.mode == InstructionMode::Developer;
        if separate {
            params["developerInstructions"] = json!(instructions(job));
        }
        if rpc.link.is_some() {
            let mut defs = tools();
            for d in &mut defs {
                d["type"] = json!("function");
                d["deferLoading"] = json!(false)
            }
            params["dynamicTools"] = json!(defs);
        } else {
            params["ephemeral"] = json!(true);
            params["sandbox"] = json!("read-only");
        }
        let result = rpc.call_optional("thread/start", params.clone(), |err| {
            separate && rejected_field(err, &["developerinstructions", "developer_instructions"])
        })?;
        if let Some(thread) = result {
            thread
        } else {
            rpc.rejected_instructions(job);
            params
                .as_object_mut()
                .unwrap()
                .remove("developerInstructions");
            rpc.call("thread/start", params)?
        }
    };
    let sid = field(&result["thread"], "id")?;
    if let Some(link) = &rpc.link {
        link.emit(Signal::Session(sid.to_owned()));
        if let Some(model) = result["model"].as_str() {
            link.run_info(
                tr!("Model · {}", model),
                tr!("Workspace: {}", a.cwd.display()),
            );
        }
    }
    let text = rpc.turn_input(job);
    let mut params =
        json!({"threadId":sid,"input":[{"type":"text","text":text,"text_elements":[]}]});
    if !a.effort.is_empty() {
        params["effort"] = json!(a.effort)
    }
    let start = rpc.call("turn/start", params)?;
    let turn = field(&start["turn"], "id")?;
    rpc.interrupt = Some(rpc::Interrupt::Codex(CodexTurn {
        thread: sid.into(),
        turn: turn.into(),
        steer_id: None,
        operations: Default::default(),
        files: Default::default(),
    }));
    let mut output = vec![];
    let mut phase = super::phase_reporter(rpc);
    loop {
        let v = rpc.read(None)?;
        if let Some(rpc::Interrupt::Codex(active)) = &rpc.interrupt
            && v.get("method").is_none()
            && active.steer_id.is_some_and(|id| v["id"] == id)
        {
            if v["result"]["turnId"] != turn
                && let Some(link) = &rpc.link
            {
                link.note(
                    tr!("Wrap-up request not confirmed"),
                    tr!("Waiting for the current turn to end normally."),
                    Status::Info,
                );
            }
            continue;
        }
        let p = &v["params"];
        if p["threadId"].as_str().is_some_and(|id| id != sid)
            || p["turnId"].as_str().is_some_and(|id| id != turn)
        {
            if let Some(id) = v.get("id") {
                rpc.send(json!({
                    "jsonrpc":"2.0","id":id,
                    "error":{"code":-32602,"message":tr!("This request does not belong to the current thread or turn.")}
                }))?
            }
            continue;
        }
        if rpc.respond(&v)? {
            continue;
        }
        match v["method"].as_str().unwrap_or("") {
            "item/started" | "item/completed" => {
                let done = v["method"] == "item/completed";
                let item = &p["item"];
                match (item["type"].as_str(), done) {
                    (Some("reasoning"), false) => phase(TurnPhase::Thinking),
                    (Some("agentMessage"), false) => phase(TurnPhase::Writing),
                    (Some("reasoning" | "agentMessage"), true) | (_, false) => {
                        phase(TurnPhase::Working)
                    }
                    _ => {}
                }
                // Defer advisory steering while a tool can still be modifying external state.
                if let Some(key) = item["id"].as_str()
                    && let Some(rpc::Interrupt::Codex(active)) = &mut rpc.interrupt
                {
                    if done {
                        active.operations.remove(key);
                    } else if !matches!(
                        item["type"].as_str(),
                        Some("reasoning" | "agentMessage" | "userMessage" | "plan")
                    ) {
                        active.operations.insert(key.to_owned());
                    }
                }
                if item["type"] == "fileChange"
                    && let Some(key) = item["id"].as_str()
                    && let Some(rpc::Interrupt::Codex(active)) = &mut rpc.interrupt
                {
                    if done {
                        active.files.remove(key);
                    } else {
                        active.files.insert(key.to_owned(), item["changes"].clone());
                    }
                }
                if item["type"] == "agentMessage" && done {
                    let text = field(item, "text")?.to_owned();
                    if item["phase"] == "commentary" || item["phase"] == "partial_answer" {
                        if let Some(l) = &rpc.link {
                            l.progress(&text);
                        }
                    } else {
                        output.push(text)
                    }
                } else if let Some(l) = &rpc.link {
                    for action in activities(item, done) {
                        l.emit(Signal::Work(action))
                    }
                }
            }
            "turn/plan/updated" => {
                if let Some(link) = &rpc.link {
                    link.plan(p["explanation"].as_str(), &p["plan"], "step");
                }
            }
            "thread/tokenUsage/updated" => {
                if let Some(l) = &rpc.link
                    && let Some(total) = p["tokenUsage"]["total"]["totalTokens"].as_u64()
                {
                    l.usage(
                        tr!("Session tokens: {}", total),
                        p["tokenUsage"]["total"].to_string(),
                    )
                }
            }
            "error" => {
                phase(TurnPhase::Working);
                if let Some(l) = &rpc.link {
                    let detail = redact(p["error"]["message"].as_str().unwrap_or_default());
                    if p["willRetry"] == true {
                        l.run_info(tr!("Engine retrying"), detail);
                    } else {
                        l.note(tr!("Engine error"), detail, Status::Failed);
                    }
                }
            }
            "turn/completed" if p["turn"]["id"] == turn => {
                rpc.interrupt = None;
                if p["turn"]["status"] != "completed" {
                    bail!(
                        "{}",
                        redact(
                            p["turn"]["error"]["message"]
                                .as_str()
                                .unwrap_or(tr!("Engine interrupted"))
                        )
                    )
                }
                return Ok(output.join("\n\n"));
            }
            _ => {}
        }
    }
}

fn activities(item: &Value, done: bool) -> Vec<Activity> {
    use ActivityKind::*;
    let key = item["id"].as_str().unwrap_or("");
    let status = if !done {
        Status::Running
    } else if matches!(item["status"].as_str(), Some("failed" | "declined"))
        || item["success"] == false
        || item["exitCode"].as_i64().is_some_and(|c| c != 0)
    {
        Status::Failed
    } else {
        Status::Success
    };
    let action = |i: usize, kind, title: String, detail: String| Activity {
        kind,
        key: if key.is_empty() {
            String::new()
        } else {
            format!("{key}/{i}")
        },
        title: redact(&title),
        detail: redact(&detail),
        status: status.clone(),
    };
    let get = |k: &str| item[k].as_str().unwrap_or("");
    let (kind, title, detail) = match get("type") {
        // Only the public summary is displayable. Never fall back to content or raw deltas.
        "reasoning" if done => {
            let summary = item["summary"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .collect::<Vec<_>>()
                .join("\n\n");
            if summary.is_empty() {
                return vec![];
            }
            return vec![Activity {
                status: Status::Info,
                ..action(0, Summary, tr!("Reasoning summary").into(), summary)
            }];
        }
        "commandExecution" => {
            let mut detail = get("command").to_owned();
            if let Some(code) = item["exitCode"].as_i64() {
                detail.push_str(&tr!("\nExit code: {}", code))
            }
            if let Some(s) = item["aggregatedOutput"].as_str() {
                detail.push('\n');
                detail.push_str(s)
            }
            if let Some(actions) = item["commandActions"].as_array().filter(|a| !a.is_empty()) {
                return actions
                    .iter()
                    .enumerate()
                    .map(|(i, a)| {
                        let (kind, label) = match a["type"].as_str() {
                            Some("read") => (
                                Read,
                                tr!("Read {}", a["name"].as_str().unwrap_or(get("command"))),
                            ),
                            Some("search") => (
                                Search,
                                tr!("Search {}", a["query"].as_str().unwrap_or(get("command"))),
                            ),
                            Some("listFiles") => (
                                List,
                                tr!("List folder {}", a["path"].as_str().unwrap_or("")),
                            ),
                            _ => (Command, tr!("Command · {}", get("command"))),
                        };
                        action(i, kind, label, detail.clone())
                    })
                    .collect();
            }
            (Command, tr!("Command · {}", get("command")), detail)
        }
        "fileChange" => {
            return item["changes"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
                .map(|(i, c)| {
                    action(
                        i,
                        Edit,
                        tr!("File changes · {}", c["path"].as_str().unwrap_or("")),
                        c["diff"].as_str().unwrap_or("").to_owned(),
                    )
                })
                .collect();
        }
        "mcpToolCall" => (
            Mcp,
            format!("MCP · {} / {}", get("server"), get("tool")),
            format!(
                "{}\n{}",
                item["arguments"],
                if item["error"].is_null() {
                    &item["result"]
                } else {
                    &item["error"]
                }
            ),
        ),
        "dynamicToolCall" => (
            Tool,
            tr!("Collaboration tool · {}", get("tool")),
            if item["contentItems"].is_null() {
                item["arguments"].to_string()
            } else {
                format!("{}\n{}", item["arguments"], item["contentItems"])
            },
        ),
        "webSearch" => (Tool, tr!("Web search · {}", get("query")), String::new()),
        "imageView" => (Tool, tr!("View image").into(), get("path").into()),
        "contextCompaction" => (Other, tr!("Compact context").into(), String::new()),
        "plan" => (Plan, tr!("Work plan").into(), get("text").to_owned()),
        _ => return vec![],
    };
    vec![action(0, kind, title, detail)]
}
