use super::{View, activity, clock, direct_header, markdown, who};
use crate::desktop::{Record, TextFile, model};
use together::tr;
use together::{
    domain::{
        Activity, ActivityKind, Delivery, Entry, HOST, MAIN, Message, Status, Task, USER, name,
        preview,
    },
    runtime::Runtime,
};

pub(super) fn message(r: &Runtime, t: &Task, e: &Entry, m: &Message, view: Option<View>) -> Record {
    let a = &r.profile().agents;
    let mut row = Record {
        id: e.id as i32,
        room: m.room as i32,
        time: clock(e.time),
        text: (&m.text).into(),
        author: who(r, Some(t), m.from),
        ..Default::default()
    };
    if m.from == USER {
        row.body = m.body().into();
        row.files = model(m.files().map(|(n, c)| TextFile::new(n, c)).collect());
    }
    if m.system && view == Some(View::Team) {
        row.blocks = model(vec![markdown::block("text", &m.text)]);
    } else if m.system {
        row.kind = "system".into();
        return row;
    }
    if let Some(id) = m.quote
        && let Some(q) = t.entry(id).and_then(Entry::chat)
    {
        row.quote = id as i32;
        row.cited = preview(&q.text, 150).into();
        row.source = name(a, q.from).into();
    }
    row.mentions = model(m.mention.iter().map(|&id| who(r, Some(t), id)).collect());
    match view {
        None => {
            if m.from == USER {
                match t.members[&HOST].delivery(e.id) {
                    Some(Delivery::Skipped) => {
                        row.skipped = true;
                        row.status = tr!("Not processed").into();
                    }
                    Some(Delivery::Queued) => row.status = tr!("Waiting for your assistant").into(),
                    Some(Delivery::Interrupted) => {
                        row.status = tr!("Processing interrupted").into();
                        row.bad = true;
                    }
                    _ => {}
                }
            }
            row.kind = if m.from == USER { "user" } else { "assistant" }.into();
        }
        Some(View::Room(_)) => {
            row.kind = "chat".into();
            row.label = row.author.name.clone();
        }
        Some(View::Team) => {
            row.kind = "exchange".into();
            if m.room == MAIN {
                let target = who(r, Some(t), if m.from == USER { HOST } else { USER });
                row.label = tr!("Main chat · {} → {}", row.author.name, target.name).into();
                row.direct_people = model(vec![row.author.clone(), target]);
            } else if let Ok(room) = t.room(m.room) {
                if let Some((label, people)) = direct_header(r, t, room, m.from) {
                    row.direct_people = people;
                    row.label = label.into();
                } else {
                    row.group_name = room.label(a).into();
                    row.label = tr!("{} · Group: {}", row.author.name, row.group_name).into();
                }
            }
        }
        Some(View::Member(id)) => {
            row.kind = "exchange".into();
            let room = t.room(m.room).ok();
            row.label = if let Some((title, people)) =
                room.and_then(|room| direct_header(r, t, room, m.from))
            {
                row.direct_people = people;
                title
            } else {
                let via = if m.room == MAIN {
                    tr!("Main chat")
                } else {
                    tr!("Group")
                };
                if m.from == id {
                    let target = room.map_or_else(|| tr!("User").to_owned(), |room| room.label(a));
                    tr!("{} · To {}", via, target)
                } else {
                    tr!("{} · From {}", via, row.author.name)
                }
            }
            .into();
            row.status = match t.members.get(&id).and_then(|m| m.delivery(e.id)) {
                Some(Delivery::Skipped) => tr!("Skipped"),
                Some(Delivery::Interrupted) => tr!("Interrupted"),
                Some(Delivery::Queued) => tr!("Queued"),
                _ => "",
            }
            .into();
        }
        Some(View::Rooms | View::Members) => unreachable!("list tabs have no messages"),
    }
    if m.from == USER && view.is_some() {
        row.blocks = model(vec![markdown::block("text", m.body())])
    }
    row
}

// Engines can use an entire script as the title. Eliding a Text in Slint
// limits its width, but explicit line breaks can still draw outside the row.
pub(super) fn work_label(title: &str) -> String {
    preview(title, 100)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// A raw command can be an entire script. Keep it available in the
// disclosure, without pasting its first line into the main progress feed.
fn progress_label(a: &Activity) -> Option<&'static str> {
    use ActivityKind::*;
    if !matches!(a.status, Status::Running | Status::Failed | Status::Stopped)
        || activity::permission(a)
    {
        return None;
    }
    // Show a short live action directly. Keep scripts in the disclosure.
    let compact = !a.title.trim().is_empty()
        && !a.title.contains(['\r', '\n'])
        && a.title.chars().nth(32).is_none();
    if a.status == Status::Running && compact {
        return None;
    }
    Some(match a.kind {
        Command => tr!("Run command"),
        Read => tr!("Read file"),
        Search => tr!("Search"),
        Edit => tr!("Edit file"),
        List => tr!("List folder"),
        Tool | Mcp if !compact => tr!("Tool call"),
        _ => return None,
    })
}

pub(super) fn work(e: &Entry, a: &Activity, opened: bool, progress: bool) -> Record {
    let status = match a.status {
        Status::Info => "",
        Status::Success => tr!("Success"),
        Status::Running if activity::permission(a) => tr!("Running"),
        Status::Running => tr!("Executing"),
        Status::Failed => tr!("Failed"),
        Status::Stopped => tr!("Interrupted"),
    };
    // A short English heading fits in the extra space left by an empty status badge.
    let title = a.display_title();
    let limit = if status.is_empty() && title.is_ascii() {
        19
    } else {
        14
    };
    let brief = if progress { progress_label(a) } else { None };
    let label = brief.map_or_else(|| work_label(title), str::to_owned);
    let show_title = label != title || title.chars().nth(limit).is_some();
    // Keep the normal paragraph layout for short details. Both very wide
    // output and many short lines can make a single text item expensive.
    let permission = activity::permission(a);
    let bad = matches!(a.status, Status::Failed | Status::Stopped);
    let narrative_label = match activity::kind(a) {
        ActivityKind::Progress => tr!("Progress update"),
        ActivityKind::Summary => tr!("Reasoning summary"),
        ActivityKind::Plan => tr!("Work plan"),
        _ => "",
    };
    let narrative =
        !narrative_label.is_empty() && !bad && !permission && !a.detail.trim().is_empty();
    let long_detail = !narrative
        && opened
        && (title.len() + a.detail.len() > 2048
            || title.lines().chain(a.detail.lines()).nth(64).is_some());
    let blocks = if narrative {
        markdown::render(&a.detail)
    } else if !opened {
        Default::default()
    } else if show_title && a.detail.is_empty() {
        markdown::activity_detail(title)
    } else if show_title {
        markdown::activity_detail(&format!("{title}\n{}", a.detail))
    } else {
        markdown::activity_detail(&a.detail)
    };
    let preview = if narrative {
        markdown::chat_preview(&blocks)
    } else if !opened && bad && !(progress && a.kind == ActivityKind::Command) {
        let first = a.detail.trim_start().lines().next().unwrap_or_default();
        if progress && first.starts_with(['[', '{']) {
            String::new()
        } else {
            work_label(first)
        }
    } else {
        String::new()
    };
    Record {
        id: e.id as i32,
        kind: "work".into(),
        time: clock(e.time),
        label: label.into(),
        status: status.into(),
        success: a.status == Status::Success,
        bad,
        body: preview.into(),
        narrative,
        narrative_label: narrative_label.into(),
        permission,
        running: a.status == Status::Running,
        has_detail: show_title || !a.detail.is_empty(),
        expanded: opened,
        long_detail,
        blocks,
        ..Default::default()
    }
}
