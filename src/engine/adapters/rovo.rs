//! Rovo Dev's local v3 service. Each turn gets its own process, port, and token. Send user input
//! only in the request body.
use super::{Model, Rpc, field};
use crate::{
    domain::{Job, TurnPhase},
    engine::{Signal, instructions::inline, rpc::Interrupt},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read},
    net::{Ipv4Addr, TcpListener},
    path::Path,
    process::Command,
    sync::mpsc,
    time::{Duration, Instant},
};
use ureq::{
    Agent, Body,
    http::{Request, Response},
};

pub(in crate::engine) struct Api {
    http: Agent,
    base: String,
    bearer: String,
}

impl Api {
    pub(in crate::engine) fn prepare(cmd: &mut Command) -> Result<Self> {
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
            .local_addr()?
            .port();
        let token = uuid::Uuid::new_v4();
        cmd.arg(port.to_string())
            .arg("--respect-configured-permissions")
            .env("ROVODEV_SERVE_SESSION_TOKEN", token.to_string());
        Ok(Self {
            http: Agent::config_builder()
                .proxy(None)
                .max_redirects(0)
                .timeout_global(Some(Duration::from_secs(4)))
                .build()
                .into(),
            base: format!("http://127.0.0.1:{port}"),
            bearer: format!("Bearer {token}"),
        })
    }

    fn request(&self, verb: &str, path: &str, data: Value) -> Result<Response<Body>> {
        let builder = Request::builder()
            .uri(format!("{}{path}", self.base))
            .method(verb)
            .header("Authorization", &self.bearer)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json");
        let response = if data.is_null() && verb == "POST" {
            // Cancel and resume have empty bodies. Set the length explicitly so a fast response
            // cannot race the final empty chunk.
            self.http
                .run(builder.header("Content-Length", "0").body(())?)?
        } else if data.is_null() {
            self.http.run(builder.body(())?)?
        } else {
            self.http.run(builder.body(data.to_string())?)?
        };
        ensure!(response.status().is_success(), tr!("Engine request failed"));
        Ok(response)
    }

    fn json(&self, verb: &str, path: &str, data: Value) -> Result<Value> {
        let mut res = self.request(verb, path, data)?;
        Ok(serde_json::from_str(&res.body_mut().read_to_string()?)?)
    }

    fn ready(rpc: &mut Rpc) -> Result<Self> {
        let super::Launch::Rovo(api) = std::mem::take(&mut rpc.adapter) else {
            bail!(tr!("Engine closed"));
        };
        let start = Instant::now();
        loop {
            rpc.check_service()?;
            if let Ok(health) = api.json("GET", "/healthcheck", Value::Null) {
                match health["status"].as_str() {
                    Some("healthy") => return Ok(*api),
                    Some("unknown") => {}
                    _ => bail!(tr!(
                        "Rovo Dev is not ready. Check acli rovodev auth status and workspace permissions in a terminal."
                    )),
                }
            }
            ensure!(
                start.elapsed() < Duration::from_secs(45),
                tr!("Engine connection timed out. Check your sign-in and network.")
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn session(&self, previous: Option<&str>, cwd: &Path) -> Result<String> {
        let sid = if let Some(id) = previous {
            ensure!(
                !id.is_empty()
                    && id.len() < 160
                    && id
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')),
                tr!("Engine returned a different session.")
            );
            self.request("POST", &format!("/v3/sessions/{id}/restore"), Value::Null)?;
            id.to_owned()
        } else {
            let response = self.request("POST", "/v3/sessions/create", Value::Null)?;
            response
                .headers()
                .get("x-session-id")
                .and_then(|v| v.to_str().ok())
                .filter(|s| !s.is_empty())
                .context(tr!("Engine did not return {}", "x-session-id"))?
                .to_owned()
        };
        let current = self.json("GET", "/v3/sessions/current_session", Value::Null)?;
        ensure!(
            current["id"] == sid
                && Path::new(field(&current, "workspace_path")?).canonicalize()?
                    == cwd.canonicalize()?,
            tr!("Engine returned a different session.")
        );
        Ok(sid)
    }

    fn stream(&self, phase: impl FnMut(TurnPhase)) -> Result<String> {
        let res = self
            .http
            .get(format!(
                "{}/v3/stream_chat?pause_on_call_tools_start=true&enable_deferred_tools=true",
                self.base
            ))
            .header("Authorization", &self.bearer)
            .header("Accept", "text/event-stream")
            .config()
            .timeout_global(None)
            .timeout_recv_response(Some(Duration::from_secs(45)))
            .build()
            .call()?;
        ensure!(res.status().is_success(), tr!("Engine request failed"));
        reply(
            BufReader::new(res.into_body().into_reader().take(8 * 1024 * 1024)),
            phase,
        )
    }
}

pub(super) fn probe(rpc: &mut Rpc) -> Result<()> {
    Api::ready(rpc).map(|_| ())
}

pub(super) fn models(rpc: &mut Rpc) -> Result<Vec<Model>> {
    let data = Api::ready(rpc)?.json("GET", "/v3/agent-models", Value::Null)?;
    Ok(data["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["model_id"].as_str())
        .map(|name| Model {
            name: name.into(),
            ..Default::default()
        })
        .collect())
}

pub(super) fn run(rpc: &mut Rpc, job: &Job) -> Result<String> {
    let api = Api::ready(rpc)?;
    let id = api.session(job.session.as_deref(), &job.agent.cwd)?;
    let mode = api.json("PUT", "/v3/agent-mode", json!({"mode":"ask"}))?;
    ensure!(
        mode["mode"] == "ask",
        tr!("Rovo Dev did not confirm Ask mode. No message was sent.")
    );
    if !job.agent.model.is_empty() {
        let model = &job.agent.model;
        let actual = api.json("PUT", "/v3/agent-model", json!({"model_id":model}))?;
        ensure!(
            actual["model_id"] == *model,
            tr!("Engine did not apply the selected model")
        );
    }
    rpc.check_service()?;
    if let Some(link) = &rpc.link {
        link.emit(Signal::Session(id));
    }
    rpc.interrupt = Some(Interrupt::Process);
    let text = inline(job);
    api.request(
        "POST",
        "/v3/set_chat_message",
        json!({"message":text, "context":[]}),
    )?;
    rpc.check_service()?;
    // Read the stream on a separate thread so cancellation can proceed while the server keeps the
    // response open.
    let (tx, rx) = mpsc::channel();
    let api = std::sync::Arc::new(api);
    let reader = api.clone();
    let phase = super::phase_reporter(rpc);
    crate::i18n::spawn(move || {
        let _ = tx.send(reader.stream(phase));
    });
    loop {
        match rx.recv_timeout(Duration::from_millis(40)) {
            Ok(answer) => {
                rpc.interrupt = None;
                return answer;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => bail!(tr!("Engine closed")),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Err(e) = rpc.check_service() {
                    if api
                        .json("POST", "/v3/cancel", Value::Null)
                        .is_ok_and(|v| v["cancelled"] == true)
                    {
                        rpc.interrupt = None;
                    }
                    return Err(e);
                }
            }
        }
    }
}

// Collect only text chunks. Reject tool waits, errors, and streams that end without a close
// event.
fn reply(reader: impl BufRead, mut phase: impl FnMut(TurnPhase)) -> Result<String> {
    let mut out = String::new();
    let mut event = String::new();
    let mut data = String::new();
    for line in reader.lines() {
        let line = line?;
        if let Some(kind) = line.strip_prefix("event:") {
            event = kind.trim().to_string();
        } else if let Some(raw) = line.strip_prefix("data:") {
            data.push_str(raw.trim());
            data.push('\n');
        } else if line.is_empty() {
            if event == "close" {
                ensure!(
                    !out.trim().is_empty(),
                    tr!("No answer returned. Check the model and sign-in in the terminal.")
                );
                return Ok(out);
            }
            if matches!(event.as_str(), "part_start" | "part_delta" | "text") {
                let v: Value = serde_json::from_str(&data)?;
                let (kind, part) = match event.as_str() {
                    "part_start" => (field(&v["part"], "part_kind")?, &v["part"]),
                    "part_delta" => (field(&v["delta"], "part_delta_kind")?, &v["delta"]),
                    _ => ("text", &v),
                };
                if kind == "thinking" {
                    phase(TurnPhase::Thinking);
                } else if kind == "text" {
                    phase(TurnPhase::Writing);
                    out.push_str(
                        part["content_delta"]
                            .as_str()
                            .or_else(|| part["content"].as_str())
                            .context(tr!("Engine request failed"))?,
                    );
                }
            } else if matches!(
                event.as_str(),
                "exception"
                    | "error"
                    | "on_call_tools_start"
                    | "deferred-request"
                    | "clear"
                    | "retry-prompt"
                    | "retry_prompt"
            ) {
                bail!(tr!(
                    "Rovo Dev interrupted the reply or requested a tool. Check the request in the terminal."
                ));
            }
            event.clear();
            data.clear();
        }
    }
    bail!(tr!("Engine connection closed. {}", ""))
}
