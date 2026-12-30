//! Build the main chat, conversation list, and detail views for the current task.
mod activity;
mod directory;
pub(super) mod markdown;
mod overview;
pub(super) mod preview;
mod reading;
mod records;
mod search;
mod timeline;
pub use timeline::Timeline;

use super::{Desk, Person, RoomData, TeamView, model};
use chrono::{Local, TimeZone};
use directory::who;
pub use directory::{cards, history, person, workspace_label};
pub use markdown::activity_lines;
pub use overview::activity_times;
pub use reading::{Mode, Reading, View};
pub use search::Search;
use slint::{Model, ModelRc, SharedString};
use std::collections::BTreeSet;
use together::tr;
use together::{
    domain::{Entry, HOST, Id, MAIN, Room, State, Task, USER, name, preview},
    runtime::Runtime,
};

fn local_day(entry: &Entry) -> Option<chrono::NaiveDate> {
    Local
        .timestamp_millis_opt(entry.time)
        .single()
        .map(|stamp| stamp.date_naive())
}

fn clock(ms: i64) -> SharedString {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|v| v.format("%H:%M").to_string())
        .unwrap_or_default()
        .into()
}

fn status(r: &Runtime, t: &Task, d: &Desk) {
    let n = t.active();
    let failed = t
        .members
        .iter()
        .find(|(_, m)| !m.error.is_empty() || m.unconfirmed);
    let pending = t.members.get(&HOST).is_some_and(|m| {
        m.pending.iter().any(|&id| {
            t.entry(id)
                .and_then(Entry::chat)
                .is_some_and(|m| m.from == USER)
        })
    });
    let unconfirmed = t.members.values().filter(|m| m.unconfirmed).count();
    let silent = t.state == State::Open
        && n == 0
        && failed.is_none()
        && d.get_approval() == 0
        && t.members.values().all(|m| m.pending.is_empty())
        && t.last_main_message().is_some_and(|(e, m)| {
            m.from == USER
                && !t.members[&HOST].skipped.contains(&e.id)
                && !t.members[&HOST].interrupted.contains(&e.id)
        });
    d.set_silent(silent);
    let s = match t.state {
        State::Unconfirmed => tr!("Pending stop confirmations: {}", unconfirmed),
        State::Stopping if unconfirmed > 0 => tr!("Pending stop confirmations: {}", unconfirmed),
        State::Stopping => tr!("Stopping…").into(),
        State::Stopped => tr!("Task stopped").into(),
        State::Interrupted => {
            tr!("Interrupted last time. Earlier messages were not replayed.").into()
        }
        State::Open if unconfirmed > 0 => {
            tr!("Previous unconfirmed stops: {}", unconfirmed)
        }
        State::Open if t.reviewing() => tr!("Your assistant is reviewing the results").into(),
        State::Open if t.wrap_up_delayed() => tr!("Still waiting for teammates to finish").into(),
        State::Open if t.wrapping_up() && n == 1 => tr!("1 teammate is wrapping up").into(),
        State::Open if t.wrapping_up() => tr!("{} teammates are wrapping up", n),
        State::Open if pending => tr!("Sent. Waiting for your assistant").into(),
        State::Open if failed.is_some() && n > 0 => tr!("Working: {} · Agent failure", n),
        State::Open if failed.is_some() => preview(&failed.unwrap().1.error, 100),
        State::Open if n == 1 => {
            let actor = t
                .members
                .iter()
                .find(|(_, m)| m.running.is_some())
                .unwrap()
                .0;
            tr!("{} is working", name(&r.profile().agents, *actor))
        }
        State::Open if silent => tr!("No one is working. No reply yet.").into(),
        State::Open if n > 0 => tr!("Agents working: {}", n),
        _ => String::new(),
    };
    d.set_busy(n > 0);
    d.set_stopping(t.state == State::Stopping);
    d.set_failure(failed.map_or(0, |(&id, _)| id as i32));
    d.set_status(s.into());
}

pub fn unread(d: &Desk, task: Option<&Task>) {
    d.set_first_unread(task.and_then(|t| t.first_unread).unwrap_or(0) as i32);
    d.set_main_unread(task.map_or(0, |t| t.unread_replies().count() as i32));
}

pub fn refresh(r: &Runtime, d: &Desk, read: &Reading, reset: bool, timeline: &mut Timeline) {
    d.set_total(r.profile().agents.len() as i32);
    d.set_solo(r.profile().agents.iter().filter(|a| !a.disabled).count() == 1);
    d.set_limited_assistant(
        r.profile()
            .agents
            .first()
            .is_some_and(|a| a.engine.kind.chat_only()),
    );
    if reset {
        timeline.reset(d);
    }
    let t = r.chats().get(&(d.get_task() as Id));
    unread(d, t);
    let request = r.approval(d.get_task() as Id);
    d.set_approval(request.map_or(0, |v| v.id.0 as i32));
    if d.get_review() != d.get_approval() {
        d.set_review(0);
    }
    if request.is_none() {
        d.set_approval_detail(Default::default());
        d.set_approval_title(Default::default());
    }
    let Some(t) = t else {
        d.set_topic(tr!("New chat").into());
        d.set_people(model(vec![who(r, None, HOST)]));
        d.set_active(Default::default());
        let mut host = who(r, None, HOST);
        host.state = tr!("No messages yet").into();
        d.set_logs(model(vec![crate::desktop::LogItem {
            person: host,
            ..Default::default()
        }]));
        d.set_silent(false);
        d.set_busy(false);
        d.set_stopping(false);
        d.set_failure(0);
        d.set_status("".into());
        d.set_rooms(Default::default());
        side(r, d, read, timeline);
        return;
    };
    status(r, t, d);
    if let Some(a) = request {
        let actor = name(&r.profile().agents, a.ticket.actor.0);
        d.set_status(tr!("{} requests one-time permission", actor).into());
        d.set_approval_title(format!("{actor} · {}", a.title).into());
        d.set_approval_detail(a.detail.as_str().into());
    }
    d.set_topic((&t.title).into());
    d.set_people(model(
        t.members.keys().map(|&id| who(r, Some(t), id)).collect(),
    ));
    if d.get_roster().row_count() > 0 {
        roster(r, d, read)
    }
    timeline.overview.update(r, t, d);
    timeline.main(r, t);
    side(r, d, read, timeline)
}

// Direct rooms store members in ID order. Display the direction of this message.
fn direct_header(
    r: &Runtime,
    t: &Task,
    room: &Room,
    from: Id,
) -> Option<(String, ModelRc<Person>)> {
    if room.group {
        return None;
    }
    let &to = room.members.iter().find(|&&id| id != from)?;
    let sender = who(r, Some(t), from);
    let recipient = who(r, Some(t), to);
    let title = tr!("Direct message from {} to {}", sender.name, recipient.name);
    Some((title, model(vec![sender, recipient])))
}

fn rooms(r: &Runtime, d: &Desk, t: &Task) {
    let mut seen = BTreeSet::new();
    let mut rooms = Vec::new();
    for e in t.entries.iter().rev() {
        if seen.len() == t.rooms.len() {
            break;
        }
        if let Some(m) = e.chat().filter(|m| m.room != MAIN && seen.insert(m.room)) {
            rooms.push((e, m));
        }
    }
    let a = &r.profile().agents;
    d.set_rooms(model(
        rooms
            .into_iter()
            .filter_map(|(e, m)| {
                let room = t.room(m.room).ok()?;
                let (title, people) = direct_header(r, t, room, m.from).unwrap_or_else(|| {
                    let people = room
                        .members
                        .iter()
                        .take(4)
                        .map(|&id| who(r, Some(t), id))
                        .collect();
                    let title = if room.closed {
                        tr!("Closed · {}", room.label(a))
                    } else {
                        room.label(a)
                    };
                    (title, model(people))
                });
                let mut preview = preview(&m.text, 100);
                if room.group && !m.system {
                    preview = tr!("{}: {}", name(a, m.from), preview);
                }
                Some(RoomData {
                    id: room.id as i32,
                    title: title.into(),
                    group: room.group,
                    preview: preview.into(),
                    time: clock(e.time),
                    people,
                })
            })
            .collect(),
    ));
}

pub fn roster(r: &Runtime, d: &Desk, read: &Reading) {
    if let View::Room(id) = read.current()
        && let Some(t) = r.chats().get(&(d.get_task() as Id))
        && let Ok(room) = t.room(id)
    {
        d.set_roster(model(
            room.members.iter().map(|&id| who(r, Some(t), id)).collect(),
        ));
    } else {
        d.set_roster(d.get_people())
    }
}

fn member_heading(r: &Runtime, d: &Desk, task: Option<&Task>, id: Id) {
    let p = d
        .get_logs()
        .iter()
        .find(|log| log.person.id == id as i32)
        .map_or_else(|| who(r, task, id), |log| log.person);
    d.set_heading(p.name.clone());
    d.set_subtitle(p.state.clone());
    d.set_watching(p);
}

pub fn side(r: &Runtime, d: &Desk, read: &Reading, timeline: &mut Timeline) {
    if d.get_no_right() || d.get_page() != 0 {
        return;
    }
    let view = read.current();
    let task = r.chats().get(&(d.get_task() as Id));

    d.set_back_label(read.back_label().into());
    match view {
        View::Rooms => {
            if let Some(t) = task {
                rooms(r, d, t);
            }
            d.set_view(TeamView::Chats);
        }
        View::Members => {
            activity_times(r, d);
            d.set_view(TeamView::Members);
        }
        View::Team => {
            d.set_view(TeamView::Progress);
            d.set_watching(Person::default());
            d.set_heading(tr!("Progress").into());
            d.set_subtitle(Default::default());
            d.set_team_mode(read.filter.mode as i32);
            d.set_selected_count(read.filter.members.len() as i32);
            let options = d
                .get_people()
                .iter()
                .map(|person| crate::desktop::FilterOption {
                    selected: read.filter.members.contains(&(person.id as Id)),
                    person,
                })
                .collect::<Vec<_>>();
            if !d.get_team_options().iter().eq(options.iter().cloned()) {
                d.set_team_options(model(options));
            }
        }
        View::Member(id) => {
            d.set_view(TeamView::Member);
            member_heading(r, d, task, id);
        }
        View::Room(id) => {
            if let Some(t) = task
                && let Ok(room) = t.room(id)
            {
                d.set_view(TeamView::Chat);
                d.set_watching(Person::default());
                let agents = &r.profile().agents;
                let heading = match room.members.as_slice() {
                    [a, b] if !room.group => tr!("{} and {}", name(agents, *a), name(agents, *b)),
                    _ => room.label(agents),
                };
                d.set_heading(heading.into());
                d.set_subtitle(if room.closed {
                    tr!("Closed").into()
                } else if room.group {
                    if room.members.len() == 1 {
                        tr!("1 member").into()
                    } else {
                        tr!("{} members", room.members.len()).into()
                    }
                } else {
                    Default::default()
                });
            }
        }
    }
    timeline.side(r, d, task, read);
}
