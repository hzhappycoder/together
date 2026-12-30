//! Consume worker signals only on the thread that owns the runtime.
use super::{Approval, ApprovalId, Runtime};
use crate::{
    domain::{Activity, HOST, Id, Request, State, Status, Task, Ticket},
    engine::Signal,
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::mpsc,
};

type Reply = mpsc::Sender<Result<Value, String>>;

#[derive(Default)]
struct Batch {
    tools: Vec<(Ticket, Request, Reply)>,
    changed: bool,
    schedule: bool,
    history: bool,
    phase_changed: bool,
    work: BTreeSet<Id>,
}

enum Refresh {
    Progress(BTreeSet<Id>),
    Full,
}

/// Only the affected records need updating for progress-only batches.
#[derive(Default)]
pub struct Changes {
    pub history: bool,
    chats: BTreeMap<Id, Refresh>,
}

impl Changes {
    pub fn contains(&self, id: &Id) -> bool {
        self.chats.contains_key(id)
    }
    pub fn is_empty(&self) -> bool {
        self.chats.is_empty()
    }
    pub fn work_only(&self, id: Id) -> Option<&BTreeSet<Id>> {
        match self.chats.get(&id)? {
            Refresh::Progress(ids) => Some(ids),
            Refresh::Full => None,
        }
    }
}

impl Runtime {
    pub fn pump(&mut self, visible: Id) -> Changes {
        self.drain(Some(visible), 200)
    }

    pub(super) fn drain(&mut self, visible: Option<Id>, limit: usize) -> Changes {
        let mut batches = BTreeMap::<Id, Batch>::new();
        for (ticket, signal) in self.rx.try_iter().take(limit) {
            let id = ticket.task.0;
            let Some(task) = self.tasks.get_mut(&id) else {
                reject_stale(signal);
                continue;
            };
            if visible.is_none() && matches!(signal, Signal::Tool(..) | Signal::Approval { .. }) {
                reject_stale(signal);
                continue;
            }
            let actor = ticket.actor.0;
            let open = task.state == State::Open;
            let Some(owner) = task.turn_owner_mut(ticket) else {
                reject_stale(signal);
                continue;
            };
            if !open && !matches!(signal, Signal::Unconfirmed | Signal::Finished(_)) {
                reject_stale(signal);
                continue;
            }
            let batch = batches.entry(id).or_default();
            match signal {
                Signal::Finished(r) => {
                    self.workers.remove(&ticket);
                    self.approvals.retain(|_, req| req.ticket != ticket);
                    if task.finish(&self.profile.agents, ticket, r) && Some(id) != visible {
                        task.unread = true;
                        if task.first_unread.is_none() {
                            task.first_unread = task.last_main_message().map(|(e, _)| e.id);
                        }
                    }
                    if actor == HOST && task.wrapping_up() {
                        for (peer, (control, _)) in &self.workers {
                            if peer.task == ticket.task && peer.actor.0 != HOST {
                                control.request_wrap_up();
                            }
                        }
                    }
                    batch.schedule = visible.is_some();
                    batch.history = true;
                }
                Signal::Unconfirmed => {
                    owner.unconfirmed = true;
                    batch.history = true;
                }
                Signal::Tool(args, reply) => match serde_json::from_value(args) {
                    Ok(mut req) => {
                        if let Request::Progress { text } = &mut req {
                            *text = crate::engine::redact(text);
                        }
                        batch.tools.push((ticket, req, reply));
                        continue;
                    }
                    Err(error) => {
                        record_failure(task, actor, error.to_string());
                        let _ = reply.send(Err(error.to_string()));
                    }
                },
                Signal::Approval {
                    title,
                    detail,
                    reply,
                } => {
                    if i32::try_from(self.next_approval).is_err() {
                        let _ = reply.send(false);
                        record_failure(
                            task,
                            actor,
                            tr!("Could not allocate a permission request ID.").into(),
                        );
                        batch.changed = true;
                        continue;
                    }
                    let id = ApprovalId(self.next_approval);
                    self.next_approval += 1;
                    let req = Approval {
                        id,
                        ticket,
                        title,
                        detail,
                        reply,
                    };
                    task.activity(
                        actor,
                        req.activity(tr!("Awaiting approval"), Status::Running),
                    );
                    self.approvals.insert(id, req);
                    batch.history = true;
                }
                Signal::Phase(phase) => {
                    if owner.phase != phase {
                        owner.phase = phase;
                        owner.last_update = Some(std::time::Instant::now());
                        batch.phase_changed = true;
                    }
                    continue;
                }
                Signal::Usage(usage) => {
                    let entry = task.activity(actor, usage.take());
                    batch.work.insert(entry);
                    continue;
                }
                Signal::Work(action) => {
                    let entry = task.activity(actor, action);
                    batch.work.insert(entry);
                    continue;
                }
                Signal::Connected(e) => owner.connected(e),
                Signal::Session(s) => owner.session = Some(s),
                Signal::Instructions(mode) => owner.instruction_mode = Some(mode),
                Signal::SessionLost => {
                    owner.forget_session();
                    let detail = tr!(
                        "Local history was saved. A new engine session will start with the next message. Agents can look up chats they took part in. Earlier messages will not be resent automatically."
                    );
                    task.activity(
                        actor,
                        Activity::new(
                            tr!("Could not resume the native session"),
                            detail,
                            Status::Failed,
                        ),
                    );
                }
            }
            batch.changed = true;
        }
        if visible.is_some() {
            for ticket in self.workers.keys() {
                let id = ticket.task.0;
                if self.tasks.get(&id).is_some_and(Task::reminder_due) {
                    let batch = batches.entry(id).or_default();
                    batch.schedule = true;
                    batch.changed = true;
                    batch.history = true;
                }
            }
        }
        let mut changes = Changes::default();
        for (id, batch) in batches {
            self.commit_batch(id, batch, &mut changes);
        }
        changes
    }

    fn commit_batch(&mut self, id: Id, mut batch: Batch, changes: &mut Changes) {
        let task = self.tasks.get_mut(&id).expect("task from this batch");
        // Read-only tools never schedule a turn or write a snapshot. A batch containing
        // mutations uses a single candidate so no reader sees an uncommitted message.
        let mut candidate = None;
        let mut replies = Vec::new();
        for (ticket, request, reply) in batch.tools {
            if !task.accepts(ticket) {
                let _ = reply.send(Err(tr!("This turn has ended").into()));
                continue;
            }
            let write = !request.is_query();
            if write && candidate.is_none() {
                candidate = Some(task.clone());
            }
            let current = candidate.as_mut().unwrap_or(task);
            let result = current
                .handle(&self.profile.agents, ticket, request)
                .map_err(|e| e.to_string());
            if let Err(error) = &result {
                record_failure(current, ticket.actor.0, error.clone());
                batch.changed = true;
            }
            if candidate.is_some() {
                replies.push((write.then_some(ticket.actor.0), reply, result));
            } else {
                let _ = reply.send(result);
            }
        }
        if let Some(next) = candidate {
            batch.changed = true;
            batch.history = true;
            match self.commit(next) {
                Ok(()) => {
                    for (_, reply, result) in replies {
                        let _ = reply.send(result);
                    }
                    changes.history = true;
                    changes.chats.insert(id, Refresh::Full);
                    return;
                }
                Err(e) => {
                    let message = tr!(
                        "Could not save the collaboration request. No changes were applied. {}",
                        format!("{e:#}")
                    );
                    // Discard the proposed messages, keeping the failure and unrelated
                    // events on the live task. A later save cannot replay the request.
                    let task = self.tasks.get_mut(&id).expect("chat still present");
                    for (writer, reply, _) in replies {
                        if let Some(actor) = writer {
                            record_failure(task, actor, message.clone());
                        }
                        let _ = reply.send(Err(message.clone()));
                    }
                    self.errors = message;
                }
            }
        }
        if !batch.changed && batch.work.is_empty() {
            if batch.phase_changed {
                changes.chats.insert(id, Refresh::Progress(batch.work));
            }
            return;
        }
        let jobs = if batch.schedule {
            self.tasks
                .get_mut(&id)
                .expect("chat still present")
                .schedule(&self.profile.agents)
        } else {
            Vec::new()
        };
        if let Err(e) = self.persist(id) {
            let message = tr!(
                "Could not save history. No new work started. {}",
                format!("{e:#}")
            );
            if self.errors.is_empty() {
                self.errors.clone_from(&message);
            }
            for job in jobs {
                self.tasks.get_mut(&id).expect("chat still present").finish(
                    &self.profile.agents,
                    job.ticket,
                    Err(message.clone()),
                );
            }
        } else {
            self.start_jobs(jobs);
        }
        changes.history |= batch.history;
        let refresh = if batch.changed {
            Refresh::Full
        } else {
            Refresh::Progress(batch.work)
        };
        changes.chats.insert(id, refresh);
    }
}

fn record_failure(task: &mut Task, actor: Id, message: String) {
    task.activity(
        actor,
        Activity::new(tr!("Collaboration request failed"), message, Status::Failed),
    );
}

fn reject_stale(signal: Signal) {
    match signal {
        Signal::Tool(_, reply) => {
            let _ = reply.send(Err(tr!("This turn has ended").into()));
        }
        Signal::Approval { reply, .. } => {
            let _ = reply.send(false);
        }
        _ => {}
    }
}
