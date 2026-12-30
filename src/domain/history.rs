//! History, visibility rules, and validation of references in snapshots.
use super::{Agent, HOST, Id, MAIN, Task, USER, name};
use anyhow::{Context, Result, ensure};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Room {
    pub id: Id,
    pub title: String,
    pub group: bool,
    pub members: Vec<Id>,
    pub closed: bool,
}

impl Room {
    pub fn label(&self, agents: &[Agent]) -> String {
        if !self.title.is_empty() {
            self.title.clone()
        } else {
            self.members
                .iter()
                .map(|id| name(agents, *id))
                .collect::<Vec<_>>()
                .join(" · ")
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Status {
    Running,
    Success,
    Failed,
    Stopped,
    Info,
}

// Only public, displayable events belong here. Old snapshots have no category.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActivityKind {
    Progress,
    Plan,
    Summary,
    TurnStart,
    RunInfo,
    TurnOutput,
    TurnComplete,
    Read,
    Search,
    List,
    Command,
    Edit,
    Mcp,
    Tool,
    #[default]
    #[serde(other)]
    Other,
}

impl ActivityKind {
    fn unspecified(&self) -> bool {
        *self == Self::Other
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Activity {
    #[serde(default, skip_serializing_if = "ActivityKind::unspecified")]
    pub kind: ActivityKind,
    pub key: String,
    pub title: String,
    pub detail: String,
    pub status: Status,
}

impl Activity {
    pub fn display_title(&self) -> &str {
        // Older snapshots only identify this record by its localized heading.
        // Leave saved titles, tool calls and failure messages untouched.
        if self.kind == ActivityKind::TurnOutput
            || (self.kind == ActivityKind::Other
                && self.status == Status::Info
                && self.key.is_empty()
                && tr!(@all "Agent output (unsent)").contains(&self.title.as_str()))
        {
            tr!("Turn output")
        } else {
            &self.title
        }
    }

    pub fn new(title: impl Into<String>, detail: impl Into<String>, status: Status) -> Self {
        Self {
            kind: ActivityKind::Other,
            key: String::new(),
            title: title.into(),
            detail: detail.into(),
            status,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FileSpan {
    pub name: String,
    pub boundary: usize,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Message {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) files: Vec<FileSpan>,
    pub room: Id,
    pub from: Id,
    pub audience: Vec<Id>,
    pub text: String,
    pub mention: Vec<Id>,
    pub quote: Option<Id>,
    pub system: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Body {
    Chat(Message),
    Work { agent: Id, action: Activity },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    /// In-place edits to public activity records, local to this process.
    #[serde(skip)]
    pub revision: u64,
    pub id: Id,
    pub time: i64,
    pub body: Body,
}

impl Message {
    fn valid_files(&self) -> bool {
        if self.files.is_empty() {
            return true;
        }
        let mut previous = 0;
        self.room == MAIN
            && self.from == USER
            && self.files.iter().all(|file| {
                let ok = previous <= file.boundary
                    && file.boundary < file.start
                    && self.text.is_char_boundary(file.boundary)
                    && self.text.get(file.start..file.end).is_some();
                previous = file.end;
                ok
            })
    }

    pub fn body(&self) -> &str {
        self.files
            .first()
            .and_then(|f| self.text.get(..f.boundary))
            .unwrap_or(&self.text)
    }

    pub fn files(&self) -> impl Iterator<Item = (&str, &str)> {
        self.files
            .iter()
            .filter_map(|f| Some((f.name.as_str(), self.text.get(f.start..f.end)?)))
    }
}

impl Entry {
    pub fn chat(&self) -> Option<&Message> {
        match &self.body {
            Body::Chat(m) => Some(m),
            _ => None,
        }
    }

    pub fn visible(&self, actor: Id) -> bool {
        match &self.body {
            Body::Chat(m) => m.audience.contains(&actor),
            Body::Work { agent, .. } => *agent == actor,
        }
    }
}

impl Task {
    pub fn unread_replies(&self) -> impl Iterator<Item = Id> + '_ {
        self.first_unread
            .and_then(|id| id.checked_sub(1))
            .and_then(|index| self.entries.get(index..))
            .unwrap_or_default()
            .iter()
            .filter(|e| e.chat().is_some_and(|m| m.room == MAIN && m.from == HOST))
            .map(|e| e.id)
    }

    pub fn last_main_message(&self) -> Option<(&Entry, &Message)> {
        self.entries
            .iter()
            .rev()
            .find_map(|e| e.chat().filter(|m| m.room == MAIN).map(|m| (e, m)))
    }

    pub fn last_main_message_time(&self) -> i64 {
        self.last_main_message().map_or(0, |(e, _)| e.time)
    }

    pub fn room(&self, id: Id) -> Result<&Room> {
        id.checked_sub(1)
            .and_then(|i| self.rooms.get(i))
            .context(tr!("Team chat not found"))
    }

    pub fn entry(&self, id: Id) -> Option<&Entry> {
        id.checked_sub(1).and_then(|i| self.entries.get(i))
    }
    pub(crate) fn validate_history(&self) -> Result<()> {
        for (i, r) in self.rooms.iter().enumerate() {
            ensure!(
                r.id == i + 1
                    && !r.members.is_empty()
                    && r.members.iter().all(|id| self.members.contains_key(id)),
                tr!("Invalid chat or agent ID")
            );
        }
        for (i, e) in self.entries.iter().enumerate() {
            ensure!(e.id == i + 1, tr!("Invalid record ID"));
            match &e.body {
                Body::Work { agent, .. } => {
                    ensure!(
                        self.members.contains_key(agent),
                        tr!("Agent missing from activity log")
                    )
                }
                Body::Chat(m) => {
                    ensure!(m.valid_files(), tr!("Invalid attachment boundaries"));
                    ensure!(
                        m.audience.contains(&m.from)
                            && m.mention.iter().all(|a| m.audience.contains(a)),
                        tr!("Invalid message participants")
                    );
                    if m.room == MAIN {
                        ensure!(
                            m.audience == [HOST, USER] && !m.system,
                            tr!("Invalid main chat participants")
                        );
                    } else {
                        let r = self.room(m.room)?;
                        ensure!(
                            m.audience.iter().all(|id| self.members.contains_key(id))
                                && (r.group || r.members == m.audience),
                            tr!("Invalid message recipients")
                        );
                    }
                    if let Some(id) = m.quote {
                        ensure!(
                            id < e.id
                                && self
                                    .entry(id)
                                    .and_then(Entry::chat)
                                    .is_some_and(|q| !q.system
                                        && q.room == m.room
                                        && m.audience.iter().all(|a| q.audience.contains(a))),
                            tr!("Invalid quoted message")
                        );
                    }
                }
            }
        }
        for (&actor, m) in &self.members {
            ensure!(
                m.pending
                    .iter()
                    .chain(&m.skipped)
                    .chain(&m.processing)
                    .chain(&m.interrupted)
                    .all(|&id| self.entry(id).is_some_and(|e| e.visible(actor))),
                tr!("Invalid reference in message queue")
            );
        }
        Ok(())
    }

    pub(super) fn append(&mut self, body: Body) -> Id {
        let actor = match &body {
            Body::Work { agent, .. } => *agent,
            Body::Chat(m) => m.from,
        };
        if let Some(member) = self.members.get_mut(&actor) {
            member.last_update = Some(Instant::now());
        }
        let id = self.entries.len() + 1;
        self.entries.push(Entry {
            revision: 0,
            id,
            time: Local::now().timestamp_millis(),
            body,
        });
        id
    }

    pub fn activity(&mut self, actor: Id, mut action: Activity) -> Id {
        if !action.key.is_empty() {
            let member = self.members.entry(actor).or_default();
            let serial = member.running.unwrap_or_default();
            action.key = format!("{serial}/{}", action.key);
            if let Some(&id) = member.work_keys.get(&action.key)
                && let Some(e) = self.entries.get_mut(id - 1)
                && let Body::Work { agent, action: old } = &mut e.body
                && *agent == actor
                && old.key == action.key
            {
                if action.detail.is_empty() {
                    action.detail = std::mem::take(&mut old.detail);
                }
                *old = action;
                e.revision += 1;
                member.last_update = Some(Instant::now());
                return e.id;
            }
            member
                .work_keys
                .insert(action.key.clone(), self.entries.len() + 1);
        }
        self.append(Body::Work {
            agent: actor,
            action,
        })
    }
}
