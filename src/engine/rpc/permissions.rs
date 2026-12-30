use super::{Interrupt, Rpc};
use crate::{
    domain::{Kind, Status},
    engine::collaboration::tools,
};
use anyhow::Result;
use serde_json::{Value, json};

impl Rpc {
    pub fn respond(&mut self, v: &Value) -> Result<bool> {
        let Some(method) = v["method"].as_str() else {
            return Ok(false);
        };
        let Some(id) = v.get("id") else {
            return Ok(false);
        };
        let p = &v["params"];
        let result = match method {
            "item/tool/call" => {
                let result = match (&self.link, &self.interrupt) {
                    (Some(l), Some(Interrupt::Codex(_))) => {
                        l.invoke(p["tool"].as_str().unwrap_or(""), p["arguments"].clone())
                    }
                    _ => Err(tr!("Collaboration tools unavailable").into()),
                };
                let success = result.is_ok();
                let text = result.map(|v| v.to_string()).unwrap_or_else(|e| e);
                json!({"success":success,"contentItems":[{"type":"inputText","text":text}]})
            }
            "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
                match self.codex_approval(method, p) {
                    Some(true) => json!({"decision":"accept"}),
                    Some(false) => json!({"decision":"decline"}),
                    None => {
                        self.denied(method);
                        json!({"decision":"decline"})
                    }
                }
            }
            "item/permissions/requestApproval" => {
                self.denied(method);
                json!({"permissions":{},"scope":"turn"})
            }
            "session/request_permission" => {
                // Only the scoped tools supplied with this exact prompt count
                // as Together communication. Never match display text.
                if let Some(option) = self.acp_permission(p) {
                    json!({"outcome":{"outcome":"selected","optionId":option}})
                } else {
                    self.denied(method);
                    json!({"outcome":{"outcome":"cancelled"}})
                }
            }
            _ => {
                self.denied(method);
                self.send(json!({
                    "jsonrpc":"2.0","id":id,
                    "error":{"code":-32601,"message":tr!("Unsupported client request")}
                }))?;
                return Ok(true);
            }
        };
        self.send(json!({"jsonrpc":"2.0","id":id,"result":result}))?;
        Ok(true)
    }

    pub(in crate::engine) fn ask(&self, action: &str, params: &Value) -> Option<bool> {
        let title = format!("{} · {action}", self.engine.product_title());
        let mut details = params.as_object()?.clone();
        let mut detail = String::new();
        for (field, label) in [
            ("command", tr!("Run command")),
            ("title", tr!("Tool")),
            ("reason", tr!("Reason")),
            ("cwd", tr!("Working directory")),
        ] {
            if let Some(Value::String(text)) = details.remove(field) {
                detail.push_str(&format!("{label}\n{text}\n\n"));
            }
        }
        detail.push_str(&tr!("Workspace\n{}", self.cwd.display()));
        for field in [
            "threadId",
            "turnId",
            "itemId",
            "approvalId",
            "availableDecisions",
            "startedAtMs",
            "toolCallId",
        ] {
            details.remove(field);
        }
        if let Some(Value::Array(changes)) = details.remove("changes") {
            for file in changes {
                detail.push_str(&tr!(
                    "\n\nFile {}\n{}",
                    file["path"].as_str()?,
                    file["diff"].as_str()?
                ));
                if !file["kind"].is_null() {
                    detail.push_str(&tr!("\nChange type: {}", file["kind"]));
                }
            }
        }
        details.retain(|_, v| !v.is_null());
        if !details.is_empty() {
            detail.push_str(&tr!(
                "\n\nEngine parameters\n{}",
                serde_json::to_string_pretty(&details).ok()?
            ));
        }
        Some(self.link.as_ref()?.ask_once(title, detail))
    }

    fn codex_approval(&self, method: &str, p: &Value) -> Option<bool> {
        let Some(Interrupt::Codex(active)) = &self.interrupt else {
            return None;
        };
        if p["threadId"] != active.thread
            || p["turnId"] != active.turn
            || self.cancel.stopped()
            || !p["grantRoot"].is_null()
            || p["availableDecisions"]
                .as_array()
                .is_some_and(|a| !a.iter().any(|d| d == "accept"))
        {
            return None;
        }
        if method == "item/commandExecution/requestApproval" {
            p["command"].as_str().filter(|s| !s.trim().is_empty())?;
            self.ask(tr!("Run command"), p)
        } else {
            let changes = active.files.get(p["itemId"].as_str()?)?;
            changes.as_array().filter(|a| !a.is_empty())?;
            let mut request = p.clone();
            request["changes"] = changes.clone();
            self.ask(tr!("Modify files"), &request)
        }
    }

    fn acp_permission(&self, p: &Value) -> Option<String> {
        self.link.as_ref()?;
        let Some(Interrupt::Acp { session, .. }) = &self.interrupt else {
            return None;
        };
        if p["sessionId"] != *session || self.cancel.stopped() {
            return None;
        }
        let once = p["options"]
            .as_array()?
            .iter()
            .find(|opt| opt["kind"] == "allow_once")?["optionId"]
            .as_str()?;
        let call = &p["toolCall"];
        let meta = &call["_meta"]["gemini-cli"]["mcp"];
        let claude = &call["_meta"]["claudeCode"];
        let connected = self.bridge.as_ref().is_some_and(|b| b.connected());
        let tool = match self.engine {
            Kind::Gemini if meta["server_name"] == "together" => meta["tool_name"].as_str(),
            Kind::Qwen if connected => call["_meta"]["toolName"]
                .as_str()
                .and_then(|s| s.strip_prefix("mcp__together__")),
            Kind::ClaudeAcp
                if connected
                    && claude["mcpServer"]["name"] == "together"
                    && claude["mcpServer"]["source"] == "dynamic"
                    && claude["toolName"] == call["name"] =>
            {
                claude["toolName"]
                    .as_str()
                    .and_then(|s| s.strip_prefix("mcp__together__"))
            }
            _ => None,
        };
        let scoped = tool.is_some_and(|name| tools().iter().any(|t| t["name"] == name));
        if !scoped {
            if call["rawInput"].is_null() && call["content"].as_array().is_none_or(Vec::is_empty) {
                return None;
            }
            if !self.ask(tr!("Use tool"), call)? {
                return None;
            }
        }
        Some(once.into())
    }

    fn denied(&self, method: &str) {
        if let Some(link) = &self.link {
            link.note(
                tr!("Additional permissions or interaction requests were denied"),
                method,
                Status::Failed,
            )
        }
    }
}
