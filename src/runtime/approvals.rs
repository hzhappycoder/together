use super::Runtime;
use crate::domain::{Activity, Id, Status, Ticket};
use anyhow::{Context, Result, ensure};
use std::sync::mpsc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct ApprovalId(pub Id);

pub struct Approval {
    pub id: ApprovalId,
    pub ticket: Ticket,
    pub title: String,
    pub detail: String,
    pub(super) reply: mpsc::Sender<bool>,
}

impl Approval {
    pub(super) fn activity(&self, state: &str, status: Status) -> Activity {
        Activity {
            kind: Default::default(),
            key: format!("permission/{}", self.id.0),
            title: tr!("{1} · {0}", self.title, state),
            detail: self.detail.clone(),
            status,
        }
    }
}

impl Runtime {
    pub fn approvals(&self) -> impl ExactSizeIterator<Item = &Approval> {
        self.approvals.values()
    }

    pub fn approval(&self, task: Id) -> Option<&Approval> {
        self.approvals.values().find(|a| a.ticket.task.0 == task)
    }

    pub fn decide(&mut self, task: Id, id: ApprovalId, allowed: bool) -> Result<()> {
        let t = self.tasks.get_mut(&task).context(tr!("Chat not found"))?;
        let req = self
            .approvals
            .get(&id)
            .context(tr!("This permission request is closed"))?;
        ensure!(
            t.accepts(req.ticket),
            tr!("This request belongs to another task or the turn has ended")
        );
        // Persist the intent before allowing a side effect. A failed write leaves
        // the request available for a deliberate retry. Denial is always allowed.
        if allowed {
            let mut next = t.clone();
            next.activity(
                req.ticket.actor.0,
                req.activity(tr!("Sending one-time approval"), Status::Running),
            );
            self.store
                .task(&next)
                .context(tr!("Nothing was approved. Save the chat and try again."))?;
        }
        let req = self.approvals.remove(&id).expect("validated request");
        let result = req.reply.send(allowed);
        let label = if result.is_err() {
            tr!("Expired")
        } else if allowed {
            tr!("Allowed once")
        } else {
            tr!("Denied")
        };
        t.activity(req.ticket.actor.0, req.activity(label, Status::Info));
        if let Err(e) = self.persist(task) {
            self.errors = if result.is_ok() {
                tr!(
                    "The decision was sent, but its record could not be saved. {}",
                    format!("{e:#}")
                )
            } else {
                format!("{e:#}")
            };
        }
        ensure!(result.is_ok(), tr!("This request has expired"));
        Ok(())
    }
}
