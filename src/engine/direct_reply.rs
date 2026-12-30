//! Text-only agents can explicitly reply to a new direct message. Ordinary output stays in the
//! agent's activity log.
//! Derive the recipient from this turn's inbox. Reply text cannot select a recipient, task, or
//! executable action.
use super::Link;
use crate::domain::{HOST, Id, Job, MAIN, USER};
use anyhow::Result;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    together_reply_to: Id,
    text: String,
}

fn target(job: &Job, text: &str) -> Option<Value> {
    if !job.agent.engine.kind.chat_only() || job.ticket.actor.0 == HOST || job.ticket.task.0 == 0 {
        return None;
    }
    let reply: Reply = serde_json::from_str(text).ok()?;
    if reply.text.trim().is_empty() || reply.text.trim() == "[SILENT]" {
        return None;
    }
    let input: Value = serde_json::from_str(&job.input).ok()?;
    let messages = input["new_messages"].as_array()?;
    let message = messages
        .iter()
        .find(|m| m["id"] == reply.together_reply_to)?;
    let to = message["from"].as_u64()? as Id;
    let room = message["room"].as_u64()? as Id;
    // A mixed batch may contain messages from different senders or groups, so it cannot authorize
    // a text reply.
    if to == USER
        || to == job.ticket.actor.0
        || room == MAIN
        || !messages.iter().all(|m| {
            m["from"] == to && m["room"] == room && m["group"] == false && m["system"] == false
        })
    {
        return None;
    }
    Some(json!({"to":to,"quote":reply.together_reply_to,"text":reply.text}))
}

pub(super) fn deliver(job: &Job, link: &Link, text: String) -> Result<String> {
    if let Some(args) = target(job, &text) {
        link.invoke("together_direct", args)
            .map_err(anyhow::Error::msg)?;
        return Ok(String::new());
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Agent, AgentId, Kind, TaskId, Ticket};

    #[test]
    fn only_an_explicit_reply_to_a_new_direct_message_can_be_sent() {
        let mut a = Agent::default();
        a.engine.kind = Kind::Aider;
        let mut job = Job {
            ticket: Ticket {
                task: TaskId(1),
                actor: AgentId(3),
                serial: 1,
            },
            agent: a,
            session: None,
            previous_instructions: None,
            input:
                json!({"new_messages":[{"id":8,"from":2,"room":4,"group":false,"system":false}]})
                    .to_string(),
        };
        let answer = r#"{"together_reply_to":8,"text":"ok"}"#;
        assert_eq!(
            target(&job, answer),
            Some(json!({"to":2,"quote":8,"text":"ok"}))
        );
        for s in [
            "ok",
            "[SILENT]",
            r#"{"together_reply_to":9,"text":"ok"}"#,
            r#"{"together_reply_to":8,"text":"ok","to":1}"#,
            r#"{"together_reply_to":8,"text":"ok","action":"create"}"#,
            r#"{"together_reply_to":8,"text":"[SILENT]"}"#,
        ] {
            assert!(target(&job, s).is_none());
        }
        job.agent.engine.kind = Kind::Claude;
        assert!(target(&job, answer).is_none());
        job.agent.engine.kind = Kind::OpenClaw;
        job.ticket.actor = AgentId(HOST);
        assert!(target(&job, answer).is_none());
        job.ticket.actor = AgentId(3);
        for other in [
            json!({"id":7,"from":1,"room":3,"group":false,"system":false}),
            json!({"id":7,"from":2,"room":4,"group":true,"system":false}),
            json!({"id":7,"from":2,"room":4,"group":false,"system":true}),
        ] {
            job.input=json!({"new_messages":[{"id":8,"from":2,"room":4,"group":false,"system":false},other]}).to_string();
            assert!(target(&job, answer).is_none());
        }
    }
}
