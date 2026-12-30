//! Single writer for user commands and worker signals. Workers run independently
//! but never mutate a task or a Slint model from a background thread.
mod approvals;
mod chats;
mod events;
mod migration;
mod saving;
pub use approvals::{Approval, ApprovalId};
pub use events::Changes;
pub use migration::DataMigration;

use crate::{
    domain::{Draft, Engine, Id, Job, Task, Ticket},
    engine::{self, Cancel, Link, Signal},
    store::{Profile, Store},
};
use anyhow::{Result, ensure};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
};

const SIGNAL_CAPACITY: usize = 512;

pub struct Runtime {
    store: Store,
    data_home: PathBuf,
    profile: Profile,
    tasks: BTreeMap<Id, Task>,
    products: Vec<engine::Product>,
    tx: mpsc::SyncSender<(Ticket, Signal)>,
    rx: mpsc::Receiver<(Ticket, Signal)>,
    workers: HashMap<Ticket, (Cancel, thread::JoinHandle<()>)>,
    approvals: BTreeMap<ApprovalId, Approval>,
    next_approval: Id,
    pending: saving::Pending,
    errors: String,
}

impl Runtime {
    pub fn open(root: &Path) -> Result<Self> {
        let data_home = std::path::absolute(root)?;
        let store = Store::open_active(&data_home)?;
        let (mut profile, tasks) = store.load()?;
        // Older profiles append agents in creation order. Snapshot before any edits or scans.
        if profile.agent_defaults.is_none() {
            profile.agent_defaults = profile.agents.last().map(Into::into);
        }
        if !tasks.contains_key(&profile.current) {
            profile.current = 0
        }
        let (tx, rx) = mpsc::sync_channel(SIGNAL_CAPACITY);
        Ok(Self {
            store,
            data_home,
            profile,
            tasks,
            products: vec![],
            tx,
            rx,
            workers: HashMap::new(),
            approvals: BTreeMap::new(),
            next_approval: 1,
            pending: Default::default(),
            errors: String::new(),
        })
    }

    /// Rescanning updates candidates for new sessions while preserving manual choices, explicit
    /// models, and existing task bindings.
    pub fn update_engines(&mut self, engines: &[Engine]) {
        self.products = engine::products(engines);
        for agent in &mut self.profile.agents {
            if agent.auto_select()
                && let Some(product) = self.products.iter().find(|p| p.matches(&agent.engine))
            {
                agent.engine = product.preferred().clone();
            }
        }
    }

    pub fn products(&self) -> &[engine::Product] {
        &self.products
    }

    pub fn send(&mut self, id: Id, text: String) -> Result<Id> {
        self.send_draft(
            id,
            Draft {
                text,
                ..Default::default()
            },
        )
    }

    pub fn send_draft(&mut self, id: Id, draft: Draft) -> Result<Id> {
        ensure!(
            !self.profile.agents.is_empty(),
            tr!("Set up your assistant first")
        );
        let mut task = if id == 0 {
            Task::new(
                self.next_chat_id()?,
                if draft.text.trim().is_empty() {
                    draft.attachments.first().map_or("", |f| &f.name)
                } else {
                    &draft.text
                },
            )
        } else {
            self.chat(id)?.clone()
        };
        task.send_draft(draft)?;
        let id = task.id;
        self.commit(task)?;
        Ok(id)
    }

    // A candidate is invisible until both the input and its scheduled turns are saved.
    fn commit(&mut self, mut task: Task) -> Result<()> {
        let jobs = task.schedule(&self.profile.agents);
        self.save_chat(task)?;
        self.start_jobs(jobs);
        Ok(())
    }

    fn start_jobs(&mut self, jobs: Vec<Job>) {
        for job in jobs {
            let ticket = job.ticket;
            let routes = if job.session.is_some() {
                Vec::new()
            } else {
                engine::candidates(&job.agent, &self.products)
            };
            let cancel = Cancel::default();
            let link = Link::new(
                ticket,
                self.store.root.clone(),
                self.tx.clone(),
                cancel.clone(),
            );
            let worker = crate::i18n::spawn(move || {
                let label = job.agent.engine.title().to_owned();
                let result =
                    std::panic::catch_unwind(|| engine::run_selected(job, routes, link.clone()))
                        .unwrap_or_else(|_| Err(anyhow::anyhow!(tr!("Engine worker interrupted"))))
                        .map_err(|e| engine::redact(&format!("{label} · {e:#}")));
                link.emit(Signal::Finished(result));
            });
            self.workers.insert(ticket, (cancel, worker));
        }
    }

    pub fn stop(&mut self, id: Id) {
        if let Some(task) = self.tasks.get_mut(&id) {
            task.stop();
            for (ticket, (cancel, _)) in &self.workers {
                if ticket.task.0 == id {
                    cancel.cancel()
                }
            }
            self.approvals.retain(|_, req| req.ticket.task.0 != id);
            if let Err(e) = self.persist(id) {
                self.errors = tr!("Could not save the stop status. {}", e)
            }
        }
    }

    pub fn shutdown(&mut self) -> Result<()> {
        // A reply may already be queued between the last UI tick and a close request.
        // Accept completed results without launching queued work during shutdown.
        self.drain(None, SIGNAL_CAPACITY);
        let active: Vec<_> = self
            .tasks
            .values()
            .filter(|t| t.active() > 0 || t.members.values().any(|m| !m.pending.is_empty()))
            .map(|t| t.id)
            .collect();
        for id in active {
            self.stop(id)
        }
        // A worker can be blocked on a full channel, even when sending its final
        // confirmation. Keep consuming until no worker needs the receiver.
        let workers = std::mem::take(&mut self.workers);
        while workers.values().any(|(_, handle)| !handle.is_finished()) {
            self.drain(None, SIGNAL_CAPACITY);
            thread::sleep(std::time::Duration::from_millis(5));
        }
        for (_, (_, worker)) in workers {
            let _ = worker.join();
        }
        self.drain(None, usize::MAX);
        self.retry_saves()
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

#[cfg(test)]
mod tests;
