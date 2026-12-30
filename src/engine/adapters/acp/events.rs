//! Tool state belongs to one prompt. Never share approval arguments between sessions.
use crate::{
    domain::{Activity, ActivityKind, Kind, Status},
    engine::redact,
};
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct ToolEvents {
    tools: HashMap<String, Activity>,
    pending: HashMap<String, Value>,
}

impl ToolEvents {
    pub fn enrich(&mut self, engine: Kind, sid: &str, v: &mut Value) {
        // Vibe, Crush, and Codex ACP send arguments separately from approval requests. Show
        // complete arguments only for the same turn, session, and call ID.
        // These arguments lack the vendor metadata required for automatic approval.
        if v["method"] == "session/request_permission"
            && v["params"]["sessionId"] == sid
            && let Some(call) = v.get_mut("params").and_then(|p| p.get_mut("toolCall"))
            && let Some(key) = call["toolCallId"].as_str().filter(|s| !s.trim().is_empty())
            && let Some(detail) = self.pending.remove(key)
            && !detail["rawInput"].is_null()
            && call.as_object().is_some_and(|o| {
                o.len() == 1
                    || (engine == Kind::CodexAcp
                        && o.len() == 3
                        && call["status"] == "pending"
                        && call["kind"].is_string()
                        && call["kind"] == detail["kind"])
            })
        {
            *call = detail;
        }
    }

    fn remember_arguments(&mut self, engine: Kind, key: &str, u: &Value) {
        let previous = self.pending.remove(key);
        if self
            .tools
            .get(key)
            .is_some_and(|a| a.status != Status::Running)
        {
            return;
        }
        // Crush may send the title first, then the arguments without a status.
        let detail_update = engine == Kind::Crush
            && u["sessionUpdate"] == "tool_call_update"
            && u.get("status").is_none()
            && previous.is_some_and(|p| p["title"] == u["title"]);
        // Codex supplies complete arguments in the first event. A duplicate
        // or conflicting call ID must invalidate the pending request.
        let unique = engine != Kind::CodexAcp
            || (u["sessionUpdate"] == "tool_call" && !self.tools.contains_key(key));
        let live = matches!(u["status"].as_str(), Some("in_progress" | "pending"));
        if unique
            && (detail_update || live)
            && u["title"].as_str().is_some_and(|s| !s.trim().is_empty())
        {
            self.pending.insert(
                key.into(),
                json!({
                    "toolCallId": key, "title": u["title"], "kind": u["kind"],
                    "rawInput": u["rawInput"], "locations": u["locations"]
                }),
            );
        }
    }

    pub fn update(&mut self, engine: Kind, u: &Value) -> Option<Activity> {
        let key = u["toolCallId"].as_str().filter(|k| !k.trim().is_empty())?;
        if matches!(engine, Kind::Vibe | Kind::Crush | Kind::CodexAcp) {
            self.remember_arguments(engine, key, u);
        }
        let a = self
            .tools
            .entry(key.to_owned())
            .or_insert_with(|| Activity {
                kind: ActivityKind::Tool,
                key: key.to_owned(),
                title: tr!("Tool call").into(),
                detail: String::new(),
                status: Status::Running,
            });
        if let Some(kind) = u["kind"].as_str() {
            a.kind = match kind {
                "read" => ActivityKind::Read,
                "edit" => ActivityKind::Edit,
                "search" => ActivityKind::Search,
                "execute" => ActivityKind::Command,
                _ => ActivityKind::Tool,
            };
        }
        if let Some(s) = u["title"].as_str() {
            a.title = redact(s)
        }
        a.status = match u["status"].as_str() {
            Some("completed") => Status::Success,
            Some("failed") => Status::Failed,
            _ => a.status.clone(),
        };
        for field in ["rawInput", "content", "rawOutput"] {
            if let Some(val) = u.get(field).filter(|v| !v.is_null()) {
                let mut buf = String::new();
                if field == "content" {
                    for v in val.as_array().into_iter().flatten() {
                        if v["type"] == "diff" {
                            for (prefix, k) in [("- ", "oldText"), ("+ ", "newText")] {
                                for line in v[k].as_str().unwrap_or_default().lines() {
                                    buf.push_str(&format!("{prefix}{line}\n"))
                                }
                            }
                        } else if let Some(text) = v["content"]["text"].as_str() {
                            buf.push_str(text)
                        }
                    }
                } else {
                    buf = val.to_string()
                }
                if !buf.is_empty() {
                    a.detail = redact(format!("{}\n{buf}", a.detail).trim())
                }
            }
        }
        Some(a.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(events: &mut ToolEvents, kind: Kind, session: &str) -> Value {
        let mut v = json!({
            "method":"session/request_permission",
            "params":{"sessionId": session, "toolCall": {"toolCallId":"one"}}
        });
        events.enrich(kind, "current", &mut v);
        v["params"]["toolCall"]["rawInput"].take()
    }

    #[test]
    fn split_arguments_require_a_matching_pending_title_and_session() {
        let pending = json!({"sessionUpdate":"tool_call", "toolCallId":"one",
            "title":"read", "kind":"read", "status":"pending"});
        let arguments = json!({"sessionUpdate":"tool_call_update", "toolCallId":"one",
            "title":"read","rawInput":{"path":"file"}});
        for (first, title, allowed) in [
            (false, "read", false),
            (true, "other", false),
            (true, "read", true),
        ] {
            let mut events = ToolEvents::default();
            if first {
                events.update(Kind::Crush, &pending);
            }
            let mut detail = arguments.clone();
            detail["title"] = title.into();
            let row = events.update(Kind::Crush, &detail).unwrap();
            assert!(row.detail.contains("file"));
            assert!(request(&mut events, Kind::Crush, "other").is_null());
            assert_eq!(
                request(&mut events, Kind::Crush, "current").is_object(),
                allowed
            );
            assert!(request(&mut events, Kind::Crush, "current").is_null());
        }
    }

    #[test]
    fn a_completed_call_preserves_its_result_and_cannot_supply_new_approval_arguments() {
        for kind in [Kind::Crush, Kind::Vibe, Kind::CodexAcp] {
            let mut events = ToolEvents::default();
            let start = json!({"sessionUpdate":"tool_call", "toolCallId":"one",
                "title":"read", "status":"pending", "rawInput":{"path":"file"}});
            let done = json!({"sessionUpdate":"tool_call_update","toolCallId":"one",
                "status":"completed","rawOutput":"done"});
            events.update(kind, &start);
            let result = events.update(kind, &done).unwrap();
            assert_eq!(result.status, Status::Success);
            assert!(result.detail.contains("file") && result.detail.contains("done"));
            events.update(kind, &start);
            assert!(request(&mut events, kind, "current").is_null());
        }
    }
}
