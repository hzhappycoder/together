use super::{Desk, activity, model, records, who};
use crate::desktop::LogItem;
use slint::{Model, SharedString};
use std::collections::BTreeMap;
use together::{
    domain::{ActivityKind, Body, HOST, Id, State, Status, Task, TurnPhase},
    runtime::Runtime,
    tr,
};

fn updated(seconds: u64) -> SharedString {
    match seconds {
        0 => tr!("Updated just now").into(),
        1..60 => tr!("Updated {}s ago", seconds).into(),
        60..3600 => tr!("Updated {}m ago", seconds / 60).into(),
        _ => tr!("Updated {}h ago", seconds / 3600).into(),
    }
}

// Only touch the visible progress labels. A clock tick must not scan the task history.
pub fn activity_times(r: &Runtime, d: &Desk) {
    let Some(t) = r.chats().get(&(d.get_task() as Id)) else {
        return;
    };
    let active = d.get_active();
    let logs = d.get_logs();
    for (index, mut person) in active.iter().enumerate() {
        if let Some(time) = t
            .members
            .get(&(person.id as Id))
            .and_then(|m| m.last_update)
        {
            let label = updated(time.elapsed().as_secs());
            if person.updated != label {
                person.updated = label;
                if let Some((i, mut item)) = logs
                    .iter()
                    .enumerate()
                    .find(|(_, item)| item.person.id == person.id)
                {
                    item.person.updated = person.updated.clone();
                    logs.set_row_data(i, item);
                }
                active.set_row_data(index, person);
            }
        }
    }
}

// Records append or change in place. Count new work once, including while
// the panel is hidden. A full chat reset also resets this index.
#[derive(Default)]
pub(super) struct Overview {
    cursor: usize,
    work: BTreeMap<Id, (usize, Id)>,
}

impl Overview {
    pub(super) fn update(&mut self, r: &Runtime, t: &Task, d: &Desk) {
        for e in &t.entries[self.cursor..] {
            if let Body::Work { agent, .. } = e.body {
                let (count, last) = self.work.entry(agent).or_default();
                *count += 1;
                *last = e.id;
            }
        }
        self.cursor = t.entries.len();
        let mut active = Vec::new();
        let mut logs = Vec::with_capacity(t.members.len());
        for (&id, m) in &t.members {
            let (count, last) = self.work.get(&id).copied().unwrap_or_default();
            let mut person = who(r, Some(t), id);
            if m.running.is_some() {
                if let Some(time) = m.last_update {
                    person.updated = updated(time.elapsed().as_secs());
                }
                if t.state == State::Stopping {
                    person.state = tr!("Stopping…").into();
                } else if r
                    .approvals()
                    .any(|a| a.ticket.task.0 == t.id && a.ticket.actor.0 == id)
                {
                    person.state = tr!("Awaiting approval").into();
                } else if let Some(title) =
                    t.entries[m.turn_start()..]
                        .iter()
                        .rev()
                        .find_map(|e| match &e.body {
                            Body::Work { agent, action }
                                if *agent == id && action.status == Status::Running =>
                            {
                                Some(&action.title)
                            }
                            _ => None,
                        })
                {
                    person.state = records::work_label(title).into();
                    person.executing = true;
                } else {
                    match m.phase {
                        TurnPhase::Thinking => person.state = tr!("Thinking").into(),
                        TurnPhase::Writing => person.state = tr!("Generating text").into(),
                        TurnPhase::Working => {}
                    }
                }
                active.push(person.clone());
            } else if !person.bad
                && m.pending.is_empty()
                && !r.profile().agents.get(id - 1).is_some_and(|a| a.disabled)
                && let Some(Body::Work { action, .. }) = t.entry(last).map(|e| &e.body)
            {
                if action.status == Status::Stopped {
                    person.state = tr!("Interrupted").into();
                    person.bad = true;
                } else if activity::kind(action) == ActivityKind::TurnComplete {
                    person.state = tr!("Turn complete").into();
                }
            }
            logs.push(LogItem {
                person,
                count: record_count(count).into(),
                running: m.running.is_some(),
            });
        }
        logs.sort_by_key(|row| (row.person.id != HOST as i32, !row.running, !row.person.bad));
        if !d.get_logs().iter().eq(logs.iter().cloned()) {
            d.set_logs(model(logs));
        }
        if !d.get_active().iter().eq(active.iter().cloned()) {
            d.set_active(model(active));
        }
    }
}

fn record_count(n: usize) -> String {
    if n == 1 {
        tr!("1 record").into()
    } else {
        tr!("{} records", n)
    }
}
