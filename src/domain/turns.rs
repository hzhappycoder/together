//! Batch scheduling, acknowledgments, cancellation, and recovery after interruptions.
use super::{
    Activity, ActivityKind, Agent, Body, Entry, HOST, Id, Member, State, Status, Task, USER, name,
};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct TaskId(pub Id);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct AgentId(pub Id);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ticket {
    pub task: TaskId,
    pub actor: AgentId,
    pub serial: u64,
}

#[derive(Debug, Clone)]
pub struct Job {
    pub ticket: Ticket,
    pub agent: Agent,
    pub session: Option<String>,
    pub previous_instructions: Option<super::InstructionMode>,
    pub input: String,
}

impl Task {
    pub fn active(&self) -> usize {
        self.members
            .values()
            .filter(|m| m.running.is_some())
            .count()
    }

    pub fn accepts(&self, t: Ticket) -> bool {
        self.state == State::Open
            && t.task == TaskId(self.id)
            && self
                .members
                .get(&t.actor.0)
                .is_some_and(|m| m.running == Some(t.serial))
    }

    /// Stopping turns still own their confirmation and terminal events.
    pub(crate) fn turn_owner_mut(&mut self, t: Ticket) -> Option<&mut Member> {
        if t.task != TaskId(self.id) {
            return None;
        }
        self.members
            .get_mut(&t.actor.0)
            .filter(|m| m.running == Some(t.serial))
    }

    pub fn schedule(&mut self, agents: &[Agent]) -> Vec<Job> {
        if self.state != State::Open {
            return vec![];
        }
        let reminder = self.prepare_wrap_up();
        if self.wrapping_up() && !self.reviewing() && reminder.is_none() {
            return vec![];
        }
        let mut jobs = vec![];
        for agent in agents.iter().filter(|a| !a.disabled) {
            let actor = agent.id;
            let Some(m) = self.members.get_mut(&actor) else {
                continue;
            };
            if m.running.is_some()
                || (m.pending.is_empty() && reminder.is_none())
                || (self.wrap_up.is_some() && actor != HOST)
            {
                continue;
            }
            self.sequence += 1;
            let ticket = Ticket {
                task: TaskId(self.id),
                actor: AgentId(actor),
                serial: self.sequence,
            };
            m.running = Some(ticket.serial);
            m.phase = Default::default();
            m.turn_start = self.entries.len();
            m.work_keys.clear();
            m.error.clear();
            m.unconfirmed = false;
            let changed = m.revision != 0 && m.revision != agent.revision;
            if changed {
                m.forget_session();
            }
            m.revision = agent.revision;
            let selected = m.prepare(agent);
            let session = m.session.clone();
            // Single-turn engines also keep their last delivery mode for the activity log.
            let previous_instructions = m.instruction_mode;
            let batch = reminder.map_or_else(|| std::mem::take(&mut m.pending), |id| vec![id]);
            m.processing.clone_from(&batch);
            let input = self.inbox(agents, actor, &batch).to_string();
            if actor == HOST {
                self.reopen_for_user(&batch);
            }
            let title = if changed {
                tr!("Settings changed. Starting a new engine session")
            } else {
                tr!("Processing")
            };
            self.activity(
                actor,
                Activity {
                    // A session change is significant even in the compact progress view.
                    kind: if changed {
                        ActivityKind::Other
                    } else {
                        ActivityKind::TurnStart
                    },
                    ..Activity::new(
                        tr!("{} · Messages: {}", title, batch.len()),
                        tr!("Message IDs: {:?}", batch),
                        Status::Info,
                    )
                },
            );
            jobs.push(Job {
                ticket,
                agent: selected,
                session,
                previous_instructions,
                input,
            });
        }
        jobs
    }

    pub fn stop(&mut self) {
        self.wrap_up = None;
        for m in self.members.values_mut() {
            m.interrupted.append(&mut m.processing);
            m.skipped.append(&mut m.pending);
        }
        self.state = if self.active() == 0 {
            State::Stopped
        } else {
            State::Stopping
        };
    }

    fn close_actions(&mut self, actor: Id, status: Status) {
        let member = self.members.get_mut(&actor).expect("turn owner");
        member.phase = Default::default();
        member.work_keys = Default::default();
        // Deserialized turns start at zero so recovery checks the entire history.
        let start = std::mem::take(&mut member.turn_start);
        for e in &mut self.entries[start..] {
            if let Body::Work { agent, action } = &mut e.body
                && *agent == actor
                && action.status == Status::Running
            {
                action.status = status.clone();
                e.revision += 1;
            }
        }
    }

    fn failure_receipts(&mut self, agents: &[Agent], actor: Id, input: Vec<Id>) {
        // A failure is reported once per original requester. A receipt is a
        // system event, so a failing recipient cannot generate a reply loop.
        let mut requests: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
        for id in input {
            let Some(m) = self.entry(id).and_then(Entry::chat) else {
                continue;
            };
            if m.from == USER || m.from == actor || m.system {
                continue;
            }
            if m.mention.contains(&actor) || self.room(m.room).is_ok_and(|r| !r.group) {
                requests.entry(m.from).or_default().push(id);
            }
        }
        for (sender, ids) in requests {
            let partner = name(agents, actor);
            let detail = tr!(
                "{} failed while processing messages {:?}. Actions may have taken effect. Check their impact on the goal before proceeding. Do not repeat them automatically.",
                partner,
                ids
            );
            let id = self.append(Body::Work {
                agent: sender,
                action: Activity::new(tr!("{} failed", partner), detail, Status::Failed),
            });
            // The requester may have been disabled after its own turn ended.
            // Preserve the receipt in history without waking it up on re-enable.
            if (!self.wrapping_up() || sender == HOST)
                && agents.iter().any(|a| a.id == sender && !a.disabled)
            {
                self.members.entry(sender).or_default().pending.push(id);
            }
        }
    }

    /// Returns whether this turn added a reply to the main conversation.
    pub fn finish(&mut self, agents: &[Agent], t: Ticket, result: Result<String, String>) -> bool {
        let stopping = self.state == State::Stopping;
        let Some(m) = self.turn_owner_mut(t) else {
            return false;
        };
        let actor = t.actor.0;
        m.running = None;
        let input = std::mem::take(&mut m.processing);
        if stopping {
            let uncertain = m.unconfirmed;
            self.close_actions(
                actor,
                if uncertain {
                    Status::Info
                } else {
                    Status::Stopped
                },
            );
            if uncertain {
                let detail = tr!(
                    "The local connection was closed. Earlier messages will not restart work. Check the engine for external operations that may still be running."
                );
                let title = tr!("Engine did not confirm the stop");
                self.activity(actor, Activity::new(title, detail, Status::Failed));
            } else {
                self.activity(actor, Activity::new(tr!("Stopped"), "", Status::Stopped));
            }
            if self.active() == 0 {
                self.state = if self.members.values().any(|m| m.unconfirmed) {
                    State::Unconfirmed
                } else {
                    State::Stopped
                }
            }
            return false;
        }
        let mut replied = false;
        let action = match result {
            Ok(text) => {
                if actor == HOST {
                    replied = self.assistant_output(text);
                } else if !text.trim().is_empty() && text.trim() != "[SILENT]" {
                    self.activity(
                        actor,
                        Activity {
                            kind: ActivityKind::TurnOutput,
                            ..Activity::new(tr!("Turn output"), text, Status::Info)
                        },
                    );
                }
                Activity {
                    kind: ActivityKind::TurnComplete,
                    ..Activity::new(tr!("Turn complete"), "", Status::Info)
                }
            }
            Err(e) => {
                m.interrupted.extend_from_slice(&input);
                m.error = e.clone();
                self.wrap_up_failure(actor);
                self.failure_receipts(agents, actor, input);
                Activity::new(tr!("Run failed"), e, Status::Failed)
            }
        };
        self.close_actions(actor, Status::Info);
        self.activity(actor, action);
        replied
    }

    pub fn recover(&mut self) {
        if self.active() == 0 && self.members.values().all(|m| m.pending.is_empty()) {
            return;
        }
        self.stop();
        self.state = State::Interrupted;
        let interrupted = self
            .members
            .iter_mut()
            .filter_map(|(&id, m)| m.running.take().map(|_| id))
            .collect::<Vec<_>>();
        for id in interrupted {
            self.close_actions(id, Status::Stopped);
            self.activity(
                id,
                Activity::new(
                    tr!("Previous run interrupted. Earlier messages were not replayed."),
                    "",
                    Status::Stopped,
                ),
            );
        }
    }
}
