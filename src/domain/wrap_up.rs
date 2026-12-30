//! Close one round of collaboration without canceling an engine turn or deleting its session.
use super::{Activity, Body, Entry, HOST, Id, MAIN, Request, Status, Task, USER};
use std::time::{Duration, Instant};

const REMIND_AFTER: Duration = Duration::from_secs(120);

#[derive(Clone, Debug)]
pub(super) struct WrapUp {
    started: Instant,
    draft: Option<Id>,
    stage: Stage,
    failures: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Waiting,
    Reminded(Id),
    Reviewing(Id),
}

pub(crate) fn finish_notice() -> &'static str {
    tr!(
        "The assistant is wrapping up this request. Finish work already in progress safely and end this turn promptly. Do not start new work. Send any important finding or unresolved risk directly to the assistant (ID 1) using together_direct. Do not send acknowledgments."
    )
}

impl Task {
    pub fn wrapping_up(&self) -> bool {
        self.wrap_up.is_some()
    }

    pub fn reviewing(&self) -> bool {
        self.wrap_up
            .as_ref()
            .is_some_and(|w| matches!(w.stage, Stage::Reviewing(_)))
    }

    pub fn wrap_up_delayed(&self) -> bool {
        self.wrap_up
            .as_ref()
            .is_some_and(|w| matches!(w.stage, Stage::Reminded(_)))
    }

    pub(crate) fn reminder_due(&self) -> bool {
        self.wrap_up
            .as_ref()
            .is_some_and(|w| w.stage == Stage::Waiting && w.started.elapsed() >= REMIND_AFTER)
    }

    // Group reports remain visible to their original audience. Only the assistant gets work.
    pub(super) fn permits_during_wrap_up(&self, actor: Id, req: &Request) -> bool {
        if req.is_query() {
            return true;
        }
        actor != HOST
            && match req {
                Request::Direct { to, .. } => *to == HOST,
                Request::Post { room, .. } => {
                    self.room(*room).is_ok_and(|r| r.members.contains(&HOST))
                }
                _ => false,
            }
    }

    fn pending_user(&self) -> bool {
        self.members[&HOST].pending.iter().any(|&id| {
            self.entry(id)
                .and_then(Entry::chat)
                .is_some_and(|m| m.from == USER && m.room == MAIN)
        })
    }

    fn save_draft(&mut self, text: String) -> Id {
        self.activity(
            HOST,
            Activity::new(tr!("Draft reply (not sent)"), text, Status::Info),
        )
    }

    // Only an authenticated assistant turn can request a wrap-up or an immediate update.
    pub(super) fn assistant_output(&mut self, text: String) -> bool {
        let trimmed = text.trim();
        let request = trimmed == "[WRAP_UP]";
        let silent = matches!(trimmed, "" | "[SILENT]" | "[UPDATE]");
        if let Some((tag, body)) = text.trim_start().split_once('\n')
            && tag.trim_end() == "[UPDATE]"
            && !body.trim().is_empty()
        {
            if self.reviewing() {
                self.wrap_up = None;
            }
            self.main_message(HOST, body.to_owned());
            return true;
        }

        if self.reviewing() {
            if self.pending_user() {
                // The assistant has not seen this change of scope. The next batch must
                // distinguish its last output from an answer the user actually received.
                if !request && !silent {
                    let draft = self.save_draft(text);
                    self.wrap_up.as_mut().unwrap().draft = Some(draft);
                }
                return false;
            }
            self.wrap_up = None;
            if request || silent {
                let message = tr!("The assistant did not provide a summary. Ask for an update.");
                self.members.get_mut(&HOST).unwrap().error = message.into();
                self.activity(
                    HOST,
                    Activity::new(tr!("Missing summary"), message, Status::Failed),
                );
                return false;
            }
            self.main_message(HOST, text);
            return true;
        }
        if silent {
            return false;
        }
        // The one-off reminder may produce an urgent update, never an early final answer.
        if self.wrapping_up() {
            if !request {
                self.save_draft(text);
            }
            return false;
        }
        self.end_collaboration((!request).then_some(text))
    }

    fn end_collaboration(&mut self, answer: Option<String>) -> bool {
        let unseen = self.members[&HOST].pending.iter().any(|&id| {
            self.entry(id)
                .and_then(Entry::chat)
                .is_none_or(|m| m.from != USER)
        });
        let mut skipped = 0;
        for (&actor, member) in &mut self.members {
            if actor != HOST {
                skipped += member.pending.len();
                member.skipped.append(&mut member.pending);
            }
        }
        if skipped > 0 {
            self.activity(
                HOST,
                Activity::new(
                    tr!("Queued deliveries skipped during wrap-up: {}", skipped),
                    "",
                    Status::Info,
                ),
            );
        }
        if self.active() == 0
            && !unseen
            && let Some(text) = answer
        {
            self.main_message(HOST, text);
            return true;
        }
        let draft = answer.map(|text| self.save_draft(text));
        self.wrap_up = Some(WrapUp {
            started: Instant::now(),
            draft,
            stage: Stage::Waiting,
            failures: 0,
        });
        self.activity(
            HOST,
            Activity::new(
                tr!("Wrapping up collaboration"),
                tr!(
                    "Waiting for running teammates to finish safely before reviewing their reports."
                ),
                Status::Info,
            ),
        );
        false
    }

    pub(super) fn wrap_up_failure(&mut self, actor: Id) {
        if self.reviewing() {
            self.wrap_up = None;
        } else if actor != HOST
            && let Some(wrap) = &mut self.wrap_up
        {
            // A group participant can fail without an addressed request. Report only
            // the count, never another agent's private input, error or activity.
            wrap.failures += 1;
        }
    }

    // Queue exactly one review after all running peers finish, even if nobody sends a report.
    // A long wait permits one private check-in, without consuming any queued user input.
    pub(super) fn prepare_wrap_up(&mut self) -> Option<Id> {
        if !self.wrapping_up() || self.members[&HOST].running.is_some() {
            return None;
        }
        let ready = self.active() == 0;
        if !ready && !self.reminder_due() {
            return None;
        }
        let mut action = if !ready {
            Activity::new(
                tr!("Still waiting for teammates"),
                tr!(
                    "Wrap-up is taking longer than expected. Teammates are still working. Do not issue a final answer or start new work. If user action is needed, put [UPDATE] on the first line and explain the blocker. Otherwise output only [SILENT]."
                ),
                Status::Info,
            )
        } else if self.pending_user() {
            Activity::new(
                tr!("New instructions during wrap-up"),
                tr!(
                    "The previous collaboration has ended. Follow the new user input, incorporating relevant reports. You may collaborate again. Any earlier draft was not sent."
                ),
                Status::Info,
            )
        } else {
            Activity::new(
                tr!("Reviewing the final reports"),
                tr!(
                    "All teammate turns have ended. Review the reports, failures and any unsent draft against the user's request. Check the main chat with together_history if needed. Give one complete answer now, including any unresolved issues. Do not start new collaboration or output [SILENT] or [WRAP_UP]."
                ),
                Status::Info,
            )
        };
        let failures = self.wrap_up.as_ref()?.failures;
        if ready && failures > 0 {
            action.detail.push('\n');
            action.detail.push_str(&tr!(
                "Teammate runs that failed during wrap-up: {}. Do not assume their work succeeded.",
                failures
            ));
        }
        let id = self.activity(HOST, action);
        let wrap = self.wrap_up.as_mut().unwrap();
        if ready {
            wrap.stage = Stage::Reviewing(id);
            self.members.get_mut(&HOST).unwrap().pending.push(id);
            None
        } else {
            wrap.stage = Stage::Reminded(id);
            Some(id)
        }
    }

    pub(super) fn system_input(&self, entry: &Entry, action: &Activity) -> serde_json::Value {
        let id = entry.id;
        let mut message = serde_json::json!({
            "id":id, "time":entry.time, "system":true,
            "type":"delivery_failure", "text":action.detail
        });
        if let Some(wrap) = &self.wrap_up {
            if wrap.stage == Stage::Reviewing(id) {
                message["type"] = "wrap_up_review".into();
                if let Some(Entry {
                    body: Body::Work { action, .. },
                    ..
                }) = wrap.draft.and_then(|id| self.entry(id))
                {
                    message["unsent_draft"] = action.detail.as_str().into();
                }
            } else if wrap.stage == Stage::Reminded(id) {
                message["type"] = "wrap_up_delay".into();
            }
        }
        message
    }

    pub(super) fn reopen_for_user(&mut self, batch: &[Id]) {
        if self.reviewing()
            && batch.iter().any(|&id| {
                self.entry(id)
                    .and_then(Entry::chat)
                    .is_some_and(|m| m.from == USER)
            })
        {
            self.wrap_up = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Agent;

    #[test]
    fn slow_wrap_up_prompts_once_and_preserves_late_reports_for_review() {
        let team = [1, 2].map(|id| Agent {
            id,
            ..Agent::default()
        });
        let mut task = Task::new(1, "test");
        task.send_user("question".into()).unwrap();
        let host = task.schedule(&team)[0].ticket;
        let report = |to| Request::Direct {
            to,
            text: "report".into(),
            quote: None,
        };
        task.handle(&team, host, report(2)).unwrap();
        let peer = task.schedule(&team)[0].ticket;
        task.finish(&team, host, Ok("draft".into()));
        task.handle(&team, peer, report(HOST)).unwrap();
        assert!(!task.reminder_due() && task.schedule(&team).is_empty());
        task.wrap_up.as_mut().unwrap().started -= REMIND_AFTER;
        assert!(task.reminder_due());
        let reminder = task.schedule(&team).remove(0);
        assert!(task.wrap_up_delayed() && !task.reminder_due());
        let input: serde_json::Value = serde_json::from_str(&reminder.input).unwrap();
        assert_eq!(input["new_messages"][0]["type"], "wrap_up_delay");
        assert_eq!(input["new_messages"].as_array().unwrap().len(), 1);
        assert!(task.handle(&team, reminder.ticket, report(2)).is_err());
        assert!(!task.finish(&team, reminder.ticket, Ok("premature".into())));
        assert!(task.schedule(&team).is_empty());
        assert_eq!(task.last_main_message().unwrap().1.from, USER);
        task.finish(&team, peer, Ok(String::new()));
        let review = task.schedule(&team).remove(0);
        let input: serde_json::Value = serde_json::from_str(&review.input).unwrap();
        assert_eq!(input["new_messages"][0]["text"], "report");
        assert_eq!(input["new_messages"][1]["type"], "wrap_up_review");
        assert_eq!(input["new_messages"][1]["unsent_draft"], "draft");
        assert!(task.finish(&team, review.ticket, Ok("complete".into())));
        assert!(!task.wrapping_up() && task.schedule(&team).is_empty());
    }
}
