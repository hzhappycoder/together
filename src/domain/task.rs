//! Task state and message delivery. Each delivery updates both the inbox and history.
use super::{Agent, Body, Engine, Entry, HOST, Id, MAIN, Message, Room, USER, preview};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, time::Instant};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Draft {
    pub text: String,
    pub attachments: Vec<Attachment>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub content: String,
}

impl Draft {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.attachments.is_empty()
    }
}

/// Session IDs, model names, and effort levels belong to the executable that created the session.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct SessionRoute {
    engine: Engine,
    model: String,
    effort: String,
}

impl From<&Agent> for SessionRoute {
    fn from(agent: &Agent) -> Self {
        Self {
            engine: agent.engine.clone(),
            model: agent.model.clone(),
            effort: agent.effort.clone(),
        }
    }
}

/// A live engine indication, never part of the saved conversation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TurnPhase {
    #[default]
    Working,
    Thinking,
    Writing,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Member {
    pub pending: Vec<Id>,
    // Save IDs for interruption badges only. Recovery never schedules these messages.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interrupted: Vec<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) processing: Vec<Id>,
    #[serde(skip)]
    pub(super) work_keys: std::collections::HashMap<String, Id>,
    #[serde(skip)]
    pub(super) turn_start: usize,
    /// Latest activity or outgoing message, including in-place tool updates.
    #[serde(skip)]
    pub last_update: Option<Instant>,
    #[serde(skip)]
    pub phase: TurnPhase,
    pub running: Option<u64>,
    pub session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instruction_mode: Option<super::InstructionMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    route: Option<SessionRoute>,
    pub revision: u64,
    pub error: String,
    pub skipped: Vec<Id>,
    pub unconfirmed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Delivery {
    Queued,
    Processing,
    Skipped,
    Interrupted,
}

impl Member {
    pub fn turn_start(&self) -> usize {
        self.turn_start
    }

    /// Absent for completed messages and history with no recorded delivery state.
    pub fn delivery(&self, id: Id) -> Option<Delivery> {
        if self.pending.binary_search(&id).is_ok() {
            Some(Delivery::Queued)
        } else if self.processing.binary_search(&id).is_ok() {
            Some(Delivery::Processing)
        } else if self.skipped.binary_search(&id).is_ok() {
            Some(Delivery::Skipped)
        } else if self.interrupted.binary_search(&id).is_ok() {
            Some(Delivery::Interrupted)
        } else {
            None
        }
    }

    pub fn session_engine(&self) -> Option<&Engine> {
        self.session.as_ref()?;
        self.route.as_ref().map(|route| &route.engine)
    }

    pub(super) fn engine_for<'a>(&'a self, agent: &'a Agent) -> &'a Engine {
        if self.revision == agent.revision
            && (self.session.is_some() || self.running.is_some())
            && let Some(route) = &self.route
        {
            return &route.engine;
        }
        &agent.engine
    }

    pub(super) fn prepare(&mut self, agent: &Agent) -> Agent {
        let mut selected = agent.clone();
        if self.session.is_some()
            && let Some(route) = &self.route
        {
            selected.engine.clone_from(&route.engine);
            selected.model.clone_from(&route.model);
            selected.effort.clone_from(&route.effort);
        } else {
            self.route = Some(agent.into());
        }
        selected
    }

    /// Accept the final route after the first probe and before the engine reports a session ID.
    pub(crate) fn connected(&mut self, engine: Engine) {
        if self.session.is_none()
            && let Some(route) = &mut self.route
            && route.engine.same_product(&engine)
        {
            route.engine = engine;
        }
    }

    pub(crate) fn forget_session(&mut self) {
        self.session = None;
        self.instruction_mode = None;
        self.route = None;
    }

    /// Bind legacy sessions to their original executable before saving new defaults. Sessions
    /// with stale revisions cannot resume.
    pub(crate) fn bind_legacy(&mut self, agent: &Agent) -> Result<bool> {
        if self.session.is_none() || (self.revision != 0 && self.revision != agent.revision) {
            return Ok(false);
        }
        if let Some(route) = &self.route {
            ensure!(
                route.engine.same_product(&agent.engine),
                tr!("Inconsistent session engine")
            );
            return Ok(false);
        }
        self.route = Some(agent.into());
        Ok(true)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum State {
    #[default]
    Open,
    Stopping,
    Stopped,
    Unconfirmed,
    Interrupted,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Task {
    pub id: Id,
    pub title: String,
    #[serde(default)]
    pub pinned: bool,
    pub unread: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_unread: Option<Id>,
    pub state: State,
    pub entries: Vec<Entry>,
    pub rooms: Vec<Room>,
    pub members: BTreeMap<Id, Member>,
    pub sequence: u64,
    // Recovery interrupts in-flight work. Never resume a draft, timer or review on launch.
    #[serde(skip)]
    pub(super) wrap_up: Option<super::wrap_up::WrapUp>,
}

impl Task {
    pub fn new(id: Id, text: &str) -> Self {
        Self {
            id,
            title: preview(text, 60),
            ..Self::default()
        }
    }

    pub fn rename(&mut self, title: &str) -> Result<()> {
        let title = title.trim();
        ensure!(
            !title.is_empty() && !title.contains(['\r', '\n']),
            tr!("Enter a chat title on a single line.")
        );
        self.title = title.to_owned();
        Ok(())
    }

    pub fn check_deletable(&self) -> Result<()> {
        ensure!(
            self.active() == 0 && self.state != State::Stopping,
            tr!("Stop this chat or wait for it to finish before deleting it.")
        );
        Ok(())
    }

    pub(super) fn deliver(&mut self, m: Message) -> Id {
        let id = self.entries.len() + 1;
        for &who in &m.audience {
            if who == USER {
                continue;
            }
            let state = self.members.entry(who).or_default();
            if who != m.from && !m.system {
                if self.wrap_up.is_some() && who != HOST {
                    state.skipped.push(id)
                } else {
                    state.pending.push(id)
                }
            }
        }
        self.append(Body::Chat(m))
    }

    pub fn send_user(&mut self, text: String) -> Result<()> {
        ensure!(
            self.state != State::Stopping,
            tr!("Still stopping. Try sending again shortly.")
        );
        ensure!(!text.trim().is_empty(), tr!("Enter a message"));
        self.state = State::Open;
        self.main_message(USER, text);
        Ok(())
    }

    pub fn send_draft(&mut self, draft: Draft) -> Result<()> {
        let mut text = draft.text;
        let mut files = Vec::new();
        for file in draft.attachments {
            let boundary = text.len();
            text.push_str("\n\n");
            text.push_str(&tr!("[Attachment: {}]", file.name));
            text.push('\n');
            let start = text.len();
            text.push_str(&file.content);
            files.push(super::history::FileSpan {
                name: file.name,
                boundary,
                start,
                end: text.len(),
            });
            text.push('\n');
            text.push_str(tr!("[End of attachment]"));
        }
        self.send_user(text)?;
        if let Some(Body::Chat(m)) = self.entries.last_mut().map(|e| &mut e.body) {
            m.files = files;
        }
        Ok(())
    }

    pub(super) fn main_message(&mut self, from: Id, text: String) {
        self.deliver(Message {
            files: vec![],
            room: MAIN,
            from,
            audience: vec![HOST, USER],
            text,
            mention: vec![],
            quote: None,
            system: false,
        });
    }

    pub(super) fn system(&mut self, room: Id, actor: Id, text: String) {
        let audience = self.rooms[room - 1].members.clone();
        self.deliver(Message {
            files: vec![],
            room,
            from: actor,
            audience,
            text,
            mention: vec![],
            quote: None,
            system: true,
        });
    }
}
