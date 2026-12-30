use crate::desktop::{CardData, Desk, HistoryItem, Person, model};
use slint::Model;
use together::tr;
use together::{
    domain::{Id, Kind, Member, Task, name},
    runtime::Runtime,
};

// Only the unfocused preview uses this label. Editing and saving use the full path.
pub fn workspace_label(path: &str, include_parent: bool) -> String {
    let dir = std::path::Path::new(path);
    let Some(name) = dir.file_name() else {
        return path.to_owned();
    };
    let mut label = if std::env::home_dir().is_some_and(|home| dir.starts_with(home)) {
        std::path::PathBuf::from("~")
    } else {
        dir.ancestors().last().unwrap_or(dir).to_owned()
    };
    label.push("…");
    if include_parent && let Some(parent) = dir.parent().and_then(std::path::Path::file_name) {
        label.push(parent);
    }
    label.push(name);
    label.to_string_lossy().into_owned()
}

pub fn person(id: Id, s: &str, member: Option<&Member>) -> Person {
    let c = crate::desktop::keywords::glyph(s);
    let mut state = tr!("Idle").to_string();
    let mut bad = false;
    if let Some(m) = member {
        if m.unconfirmed {
            state = tr!("Stop unconfirmed").into();
            bad = true
        } else if m.running.is_some() {
            state = tr!("Working").into()
        } else if !m.error.is_empty() {
            state = tr!("Run failed").into();
            bad = true
        }
        if !m.pending.is_empty() {
            state.push_str(&tr!(" · {} pending", m.pending.len()))
        }
    }
    Person {
        id: id as i32,
        name: s.into(),
        glyph: c.to_string().into(),
        tone: (id.saturating_sub(1) % 6) as i32,
        state: state.into(),
        updated: Default::default(),
        executing: false,
        bad,
    }
}
pub(super) fn who(r: &Runtime, t: Option<&Task>, id: Id) -> Person {
    let mut p = person(
        id,
        name(&r.profile().agents, id),
        t.and_then(|t| t.members.get(&id)),
    );
    if id > 0 && r.profile().agents.get(id - 1).is_some_and(|a| a.disabled) {
        p.state = tr!("Disabled").into();
    }
    p
}

pub fn cards(r: &Runtime, d: &Desk) {
    d.set_limited_assistant(
        r.profile()
            .agents
            .first()
            .is_some_and(|a| a.engine.kind.chat_only()),
    );
    let filter = d.get_filter().trim().to_lowercase();
    let items = r
        .profile()
        .agents
        .iter()
        .filter(|a| {
            a.name.to_lowercase().contains(&filter) || a.intro.to_lowercase().contains(&filter)
        })
        .map(|a| CardData {
            person: person(a.id, &a.name, None),
            intro: (&a.intro).into(),
            disabled: a.disabled,
            brand: a.engine.kind.into(),
            engine: if !together::store::executable(&a.engine.path) {
                tr!("{} · Engine unavailable", a.engine.title())
            } else if !a.cwd.is_dir() {
                tr!("{} · Workspace unavailable", a.engine.title())
            } else if a.engine.kind.chat_only() || a.engine.kind == Kind::Oz {
                a.engine.display()
            } else {
                format!(
                    "{} · {}",
                    a.engine.title(),
                    if a.model.is_empty() {
                        tr!("Default model")
                    } else {
                        &a.model
                    }
                )
            }
            .into(),
        })
        .collect();
    d.set_total(r.profile().agents.len() as i32);
    d.set_cards(model(items));
}

pub fn history(r: &Runtime, d: &Desk) {
    d.set_pending_count(r.approvals().len() as i32);
    let mut chats = r.chats().values().collect::<Vec<_>>();
    chats.sort_by_cached_key(|t| std::cmp::Reverse((t.pinned, t.last_main_message_time(), t.id)));
    let items = chats
        .into_iter()
        .map(|t| HistoryItem {
            id: t.id as i32,
            title: (&t.title).into(),
            pinned: t.pinned,
            busy: t.active() > 0,
            pending_approval: r.approval(t.id).is_some(),
            unread: t.unread,
            bad: t
                .members
                .values()
                .any(|m| !m.error.is_empty() || m.unconfirmed),
        })
        .collect::<Vec<_>>();
    if !d.get_history().iter().eq(items.iter().cloned()) {
        d.set_history(model(items))
    }
}
