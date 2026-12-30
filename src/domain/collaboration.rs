//! Collaboration tool inputs, agent permissions, and message visibility.
use super::{Activity, ActivityKind, Agent, Entry, Id, Message, Room, Status, Task, Ticket, name};
use anyhow::{Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Discover,
    Progress {
        text: String,
    },
    History {
        #[serde(default)]
        room: Option<Id>,
        #[serde(default)]
        before: Option<Id>,
    },
    Direct {
        to: Id,
        text: String,
        #[serde(default)]
        quote: Option<Id>,
    },
    Create {
        title: String,
        members: Vec<Id>,
    },
    Invite {
        room: Id,
        members: Vec<Id>,
    },
    Leave {
        room: Id,
    },
    Dissolve {
        room: Id,
    },
    Post {
        room: Id,
        text: String,
        #[serde(default)]
        mention: Vec<Id>,
        #[serde(default)]
        quote: Option<Id>,
    },
}

impl Request {
    pub(crate) fn is_query(&self) -> bool {
        matches!(self, Self::Discover | Self::History { .. })
    }
}

impl Task {
    pub(super) fn public_agent(&self, agent: &Agent) -> Value {
        agent.public_for(
            self.members
                .get(&agent.id)
                .map_or(&agent.engine, |member| member.engine_for(agent)),
        )
    }

    pub fn handle(&mut self, agents: &[Agent], t: Ticket, req: Request) -> Result<Value> {
        ensure!(self.accepts(t), tr!("This turn has ended"));
        let actor = t.actor.0;
        let valid = |id: Id| id != 0 && id <= agents.len() && !agents[id - 1].disabled;
        ensure!(valid(actor), tr!("Invalid member"));
        if self.wrapping_up() && !self.permits_during_wrap_up(actor, &req) {
            if actor == super::HOST {
                bail!(tr!(
                    "Collaboration is ending. Review the reports without starting new work."
                ));
            }
            bail!(super::finish_notice());
        }
        let access = |id: Id| -> Result<&Room> {
            let r = self.room(id)?;
            ensure!(
                r.members.contains(&actor) && !r.closed,
                tr!("You are not a member or the chat is closed")
            );
            Ok(r)
        };
        match req {
            Request::Discover => Ok(json!(
                agents
                    .iter()
                    .filter(|a| a.id != actor && !a.disabled)
                    .map(|a| self.public_agent(a))
                    .collect::<Vec<_>>()
            )),
            Request::History { room, before } => Ok(self.history(agents, actor, room, before)),
            Request::Progress { text } => {
                ensure!(
                    !text.trim().is_empty(),
                    tr!("Write a progress update first.")
                );
                let id = self.activity(
                    actor,
                    Activity {
                        kind: ActivityKind::Progress,
                        ..Activity::new(tr!("Progress update"), text, Status::Info)
                    },
                );
                Ok(json!({"entry":id}))
            }
            Request::Direct { to, text, quote } => {
                ensure!(valid(to) && to != actor, tr!("Choose another agent"));
                let mut pair = vec![actor, to];
                pair.sort_unstable();
                let id = match self.rooms.iter().find(|r| !r.group && r.members == pair) {
                    Some(r) => r.id,
                    None => {
                        ensure!(
                            quote.is_none() && !text.trim().is_empty(),
                            tr!("A new direct chat requires a message without a quote")
                        );
                        let id = self.rooms.len() + 1;
                        self.rooms.push(Room {
                            id,
                            title: String::new(),
                            members: pair,
                            closed: false,
                            group: false,
                        });
                        id
                    }
                };
                self.handle(
                    agents,
                    t,
                    Request::Post {
                        room: id,
                        text,
                        mention: vec![],
                        quote,
                    },
                )
            }
            Request::Create { title, mut members } => {
                ensure!(members.iter().copied().all(valid), tr!("Invalid member"));
                members.push(actor);
                members.sort_unstable();
                members.dedup();
                ensure!(members.len() > 1, tr!("Invite at least one other agent"));
                let id = self.rooms.len() + 1;
                let list = members
                    .iter()
                    .map(|&id| name(agents, id))
                    .collect::<Vec<_>>()
                    .join(tr!(", "));
                self.rooms.push(Room {
                    id,
                    title: if title.trim().is_empty() {
                        list.clone()
                    } else {
                        title
                    },
                    members,
                    group: true,
                    closed: false,
                });
                self.system(
                    id,
                    actor,
                    tr!("{} created a group with {}", name(agents, actor), list),
                );
                Ok(json!({"room":id}))
            }
            Request::Invite { room, mut members } => {
                let r = access(room)?;
                ensure!(
                    r.group && members.iter().copied().all(valid),
                    tr!("Choose a group and valid members")
                );
                members.retain(|id| !r.members.contains(id));
                members.sort_unstable();
                members.dedup();
                ensure!(!members.is_empty(), tr!("No new members"));
                let list = members
                    .iter()
                    .map(|&id| name(agents, id))
                    .collect::<Vec<_>>()
                    .join(tr!(", "));
                self.rooms[room - 1].members.extend(members);
                self.system(
                    room,
                    actor,
                    tr!("{} invited {} to the group", name(agents, actor), list),
                );
                Ok(json!({"room":room}))
            }
            Request::Leave { room } => {
                ensure!(access(room)?.group, tr!("You can only leave a group chat"));
                self.system(room, actor, tr!("{} left the group", name(agents, actor)));
                let r = &mut self.rooms[room - 1];
                if r.members.len() == 1 {
                    r.closed = true;
                } else {
                    r.members.retain(|&id| id != actor);
                }
                Ok(json!({"left":room}))
            }
            Request::Dissolve { room } => {
                ensure!(access(room)?.group, tr!("You can only close a group chat"));
                self.system(room, actor, tr!("{} closed the group", name(agents, actor)));
                self.rooms[room - 1].closed = true;
                Ok(json!({"closed":room}))
            }
            Request::Post {
                room,
                text,
                mut mention,
                quote,
            } => {
                let r = access(room)?;
                ensure!(!text.trim().is_empty(), tr!("Message text required"));
                ensure!(
                    mention.iter().all(|id| r.members.contains(id)),
                    tr!("Only chat members can be mentioned")
                );
                ensure!(
                    mention.iter().copied().all(valid),
                    tr!("This agent is disabled and cannot receive messages.")
                );
                let audience = r
                    .members
                    .iter()
                    .copied()
                    .filter(|&id| valid(id))
                    .collect::<Vec<_>>();
                ensure!(
                    r.group || audience.len() == 2,
                    tr!("This agent is disabled and cannot receive messages.")
                );
                mention.sort_unstable();
                mention.dedup();
                if let Some(id) = quote {
                    let Some(m) = self.entry(id).and_then(Entry::chat) else {
                        bail!(tr!("Cannot quote this message"))
                    };
                    ensure!(
                        !m.system
                            && m.room == room
                            && m.audience.contains(&actor)
                            && audience.iter().all(|id| m.audience.contains(id)),
                        tr!(
                            "Quotes must come from this chat and be visible to all current members"
                        )
                    );
                }
                let id = self.deliver(Message {
                    files: vec![],
                    room,
                    from: actor,
                    audience,
                    text,
                    mention,
                    quote,
                    system: false,
                });
                Ok(json!({"room":room,"message":id}))
            }
        }
    }
}
