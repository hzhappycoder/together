//! Build one directory of visible chats and public cards per inbox or history page.
use super::{Agent, Body, Entry, Id, Message, Room, Task, USER, name, preview};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

impl Task {
    pub(super) fn inbox(&self, agents: &[Agent], actor: Id, batch: &[Id]) -> Value {
        let mut context = Context::new(self, agents, actor);
        let messages = batch
            .iter()
            .filter_map(|&id| self.entry(id))
            .filter(|e| e.visible(actor))
            .map(|e| match &e.body {
                Body::Chat(m) => context.message(e, m),
                Body::Work { action, .. } => self.system_input(e, action),
            })
            .collect();
        context.finish("new_messages", messages)
    }

    pub(super) fn history(
        &self,
        agents: &[Agent],
        actor: Id,
        room: Option<Id>,
        before: Option<Id>,
    ) -> Value {
        let mut context = Context::new(self, agents, actor);
        // History also lists joined rooms that have no messages on this page.
        for r in &self.rooms {
            if room.is_none_or(|id| r.id == id) && r.members.contains(&actor) {
                context.add_room(r);
            }
        }
        let mut messages: Vec<_> = self
            .entries
            .iter()
            .rev()
            .filter(|e| e.visible(actor) && before.is_none_or(|id| e.id < id))
            .filter_map(|e| {
                e.chat()
                    .filter(|m| room.is_none_or(|r| m.room == r))
                    .map(|m| context.message(e, m))
            })
            .take(30)
            .collect();
        messages.reverse();
        context.finish("messages", messages)
    }
}

struct Context<'a> {
    task: &'a Task,
    agents: &'a [Agent],
    actor: Id,
    rooms: BTreeMap<Id, Value>,
    participants: BTreeSet<Id>,
}

impl<'a> Context<'a> {
    fn new(task: &'a Task, agents: &'a [Agent], actor: Id) -> Self {
        Self {
            task,
            agents,
            actor,
            rooms: BTreeMap::new(),
            participants: BTreeSet::new(),
        }
    }

    fn add_room(&mut self, room: &Room) {
        self.rooms.entry(room.id).or_insert_with(|| {
            if room.members.contains(&self.actor) {
                self.participants.extend(&room.members);
                json!(room)
            } else {
                // An old message still identifies the group, but later changes are private.
                json!({"id":room.id,"title":room.title,"group":room.group,"left":true})
            }
        });
    }

    fn message(&mut self, e: &Entry, m: &Message) -> Value {
        let quote = m
            .quote
            .and_then(|id| self.task.entry(id))
            .filter(|q| q.visible(self.actor))
            .and_then(Entry::chat)
            .map(|q| {
                self.participants.insert(q.from);
                json!({"id":m.quote,"from":name(self.agents,q.from),"from_id":q.from,
                       "text":preview(&q.text,500)})
            });
        let room = self.task.room(m.room).ok();
        let mut message = json!({
            "id":e.id,"time":e.time,"from":m.from,"name":name(self.agents,m.from),
            "room":m.room,"group":room.is_some_and(|r|r.group),"system":m.system,
            "text":m.text,"mention":m.mention,"quote":quote
        });
        if let Some(room) = room {
            self.add_room(room);
            // Every sender and mention belongs to the original audience. Only repeat
            // those IDs when the roster has changed since the message was sent.
            if m.audience != room.members {
                self.participants.extend(&m.audience);
                message["audience"] = json!(m.audience);
            }
        } else {
            // The user chat (room 0) has no stored Room and no public task title.
            self.participants.extend(&m.audience);
        }
        message
    }

    fn finish(self, key: &str, messages: Vec<Value>) -> Value {
        let participants = self.participants.into_iter().filter_map(|id| {
            if id == USER {
                return Some(json!({"id":USER,"name":name(self.agents,USER),"user":true}));
            }
            let agent = self.agents.get(id - 1)?;
            // Contact restrictions describe how to reach a peer. The receiver gets
            // its own instructions from the engine selected at launch.
            Some(if id == self.actor {
                agent.card()
            } else {
                self.task.public_agent(agent)
            })
        });
        let mut result = json!({"self_id":self.actor});
        result[key] = Value::Array(messages);
        result["rooms"] = Value::Array(self.rooms.into_values().collect());
        result["participants"] = Value::Array(participants.collect());
        result
    }
}
