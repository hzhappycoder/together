//! Keep only the current chat's rendered blocks. An entry ID is stable within a chat.
//! Messages append, while activities and delivery badges can change in place.
use super::{
    Desk, Mode, Reading, View,
    activity::{self, Line},
    markdown,
    overview::Overview,
    reading::TeamFilter,
    records::{message, work},
};
use crate::desktop::{Block, Record};
use slint::{Model, ModelRc, VecModel};
use std::{
    collections::{BTreeSet, HashMap},
    rc::Rc,
};
use together::{
    domain::{ActivityKind, Body, Delivery, Entry, HOST, Id, MAIN, Status, Task, USER},
    runtime::Runtime,
};

#[derive(Default)]
pub struct Timeline {
    main: Rc<VecModel<Record>>,
    main_cursor: usize,
    unsettled: Vec<(usize, Id)>,
    side: Rc<VecModel<Record>>,
    view: Option<View>,
    filter: TeamFilter,
    pub(super) overview: Overview,
    revisions: Vec<u64>,
    stamps: Vec<Stamp>,
    blocks: HashMap<Id, ModelRc<Block>>,
    indices: HashMap<Id, usize>,
    pub(in crate::desktop) long_messages: BTreeSet<Id>,
    expanded_messages: BTreeSet<Id>,
}

#[derive(Clone, PartialEq, Eq)]
struct Stamp {
    line: Line,
    previous: Option<Id>,
    group_open: bool,
    revision: u64,
    expanded: bool,
    delivery: Option<Delivery>,
}

impl Timeline {
    pub(super) fn reset(&mut self, d: &Desk) {
        *self = Self::default();
        d.set_messages(self.main.clone().into());
        d.set_events(self.side.clone().into());
    }

    fn row(
        &mut self,
        r: &Runtime,
        t: &Task,
        e: &Entry,
        view: Option<View>,
        expanded: bool,
    ) -> Record {
        match &e.body {
            Body::Work { action, .. } => {
                let progress = view == Some(View::Team) && self.filter.mode != Mode::Failed;
                work(e, action, expanded, progress)
            }
            Body::Chat(m) => {
                let mut row = message(r, t, e, m, view);
                if !m.system && m.from != USER {
                    row.blocks = self
                        .blocks
                        .entry(e.id)
                        .or_insert_with(|| markdown::render(&m.text))
                        .clone();
                }
                if row.kind == "chat" || row.kind == "exchange" {
                    row.expanded = expanded;
                    row.body = markdown::chat_preview(&row.blocks).into();
                }
                if row.kind == "chat" {
                    row.has_detail = self.long_messages.contains(&e.id);
                    if row.has_detail {
                        if expanded {
                            self.expanded_messages.insert(e.id);
                        } else {
                            self.expanded_messages.remove(&e.id);
                        }
                    }
                }
                row
            }
        }
    }

    pub(super) fn main(&mut self, r: &Runtime, t: &Task) {
        let host = &t.members[&HOST];
        let waiting = |id| {
            matches!(
                host.delivery(id),
                Some(Delivery::Queued | Delivery::Processing)
            )
        };
        for (index, id) in std::mem::take(&mut self.unsettled) {
            if let Some(e) = t.entry(id) {
                let row = self.row(r, t, e, None, false);
                self.main.set_row_data(index, row);
                if waiting(id) {
                    self.unsettled.push((index, id));
                }
            }
        }
        let mut previous_reply = self
            .main
            .row_count()
            .checked_sub(1)
            .and_then(|index| self.main.row_data(index))
            .is_some_and(|r| r.kind == "assistant");
        let rows = t.entries[self.main_cursor..]
            .iter()
            .filter(|e| e.chat().is_some_and(|m| m.room == MAIN))
            .map(|e| {
                let mut row = self.row(r, t, e, None, false);
                row.divider = previous_reply && row.kind == "assistant";
                previous_reply = row.kind == "assistant";
                row
            })
            .collect::<Vec<_>>();
        self.main_cursor = t.entries.len();
        if !rows.is_empty() {
            for (i, row) in rows.iter().enumerate() {
                if row.kind == "user" && waiting(row.id as Id) {
                    self.unsettled
                        .push((self.main.row_count() + i, row.id as Id));
                }
            }
            self.main.extend(rows);
        }
    }

    fn side_row(&mut self, r: &Runtime, t: &Task, e: &Entry, view: View, stamp: &Stamp) -> Record {
        let mut row = self.row(r, t, e, Some(view), stamp.expanded);
        row.grouped = stamp.line.group != 0;
        row.group_open = stamp.group_open;
        row.group_label = stamp.line.summary.clone();
        row.folded = row.grouped && !row.group_open;
        row.run_info = stamp.line.run_info;
        if matches!(view, View::Team | View::Member(_)) && !row.run_info {
            let previous = stamp.previous.and_then(|id| t.entry(id));
            if view == View::Team
                && let Some(day) = super::local_day(e)
                && previous.and_then(super::local_day) != Some(day)
            {
                row.day = day.to_string().into();
            }
            if let Body::Work { agent, .. } = &e.body {
                row.author = super::who(r, Some(t), *agent);
                let same_author = matches!(
                    previous.map(|e| &e.body),
                    Some(Body::Work { agent: last, .. }) if last == agent
                );
                row.byline = !same_author || !row.day.is_empty();
            }
        }
        row
    }

    fn project(&mut self, t: &Task, read: &Reading) -> Vec<Line> {
        // Expanding an item or refreshing a settled session does not require
        // reclassifying every command, resolving dates or formatting counts.
        if self.revisions.len() == t.entries.len()
            && self
                .revisions
                .iter()
                .zip(&t.entries)
                .all(|(&revision, e)| revision == e.revision)
        {
            return self.stamps.iter().map(|s| s.line.clone()).collect();
        }
        self.revisions.clear();
        self.revisions.extend(t.entries.iter().map(|e| e.revision));
        // Failed actions are a flat list. A group's first entry can be a
        // success, so filtering grouped rows would lose their disclosure.
        if matches!(read.current(), View::Room(_))
            || (read.current() == View::Team && read.filter.mode == Mode::Failed)
        {
            return t
                .entries
                .iter()
                .filter(|e| read.includes(e))
                .map(|e| Line {
                    id: e.id,
                    ..Line::default()
                })
                .collect();
        }
        let mut lines = activity::layout(t, read.current());
        if read.current() == View::Team {
            lines.retain(|line| read.includes(t.entry(line.id).expect("projected entry")));
        }
        lines
    }

    pub(super) fn side(&mut self, r: &Runtime, d: &Desk, t: Option<&Task>, read: &Reading) {
        let view = read.current();
        if self.view != Some(view) || (view == View::Team && self.filter != read.filter) {
            self.filter.clone_from(&read.filter);
            self.view = Some(view);
            self.side = Rc::default();
            self.revisions.clear();
            self.stamps.clear();
            self.indices.clear();
            self.long_messages.clear();
            self.expanded_messages.clear();
            self.message_controls(d);
            d.set_events(self.side.clone().into());
        }
        if view != View::Team || t.is_none() {
            d.set_live_indices(Default::default());
        }
        let Some(t) = t else { return };
        if matches!(view, View::Rooms | View::Members) {
            return;
        }
        let lines = self.project(t, read);
        // Keep a tool that the user opened while it was running in view
        // when it joins neighboring actions, regardless of its outcome.
        let revealed = lines
            .iter()
            .filter(|l| l.group != 0 && read.group_anchor(l.id))
            .map(|l| l.group)
            .collect::<BTreeSet<_>>();
        let mut added = Vec::new();
        let mut previous = None;
        let count = lines.len();
        for (i, line) in lines.into_iter().enumerate() {
            let e = t.entry(line.id).expect("projected entry");
            let delivery = match view {
                View::Member(id) if e.chat().is_some() => {
                    t.members.get(&id).and_then(|m| m.delivery(e.id))
                }
                _ => None,
            };
            let group_open = line.group != 0 && revealed.contains(&line.group);
            let stamp = Stamp {
                line,
                previous,
                group_open,
                revision: e.revision,
                expanded: read.is_open(e.id),
                delivery,
            };
            previous = (!stamp.line.run_info).then_some(e.id);
            if self.stamps.get(i) == Some(&stamp) {
                continue;
            }
            let row = self.side_row(r, t, e, view, &stamp);
            if let Some(old) = self.stamps.get(i)
                && old.line.id != e.id
            {
                self.unindex(old.line.id, i);
            }
            self.indices.insert(e.id, i);
            if i < self.stamps.len() {
                self.stamps[i] = stamp;
                self.side.set_row_data(i, row);
            } else {
                self.stamps.push(stamp);
                added.push(row);
            }
        }
        while self.stamps.len() > count {
            let removed = self.stamps.pop().expect("stale record");
            self.unindex(removed.line.id, self.stamps.len());
            self.side.remove(self.stamps.len());
        }
        if !added.is_empty() {
            self.side.extend(added);
        }
        if matches!(view, View::Room(_)) {
            self.message_controls(d);
        } else if view == View::Team {
            self.live_members(d, read);
        }
    }

    // A live indicator belongs after the history, even before the first tool
    // call. Don't repeat a running action already at the end of the feed.
    fn live_members(&self, d: &Desk, read: &Reading) {
        let mut indices = Vec::new();
        if matches!(read.filter.mode, Mode::All | Mode::Work) {
            let tail = self
                .side
                .row_count()
                .checked_sub(1)
                .and_then(|i| self.side.row_data(i))
                .filter(|row| row.running && !row.permission);
            let selected = &read.filter.members;
            for (i, person) in d.get_active().iter().enumerate() {
                if !selected.is_empty() && !selected.contains(&(person.id as Id)) {
                    continue;
                }
                if person.executing && tail.as_ref().is_some_and(|row| row.author.id == person.id) {
                    continue;
                }
                indices.push(i as i32);
            }
        }
        if !d.get_live_indices().iter().eq(indices.iter().copied()) {
            d.set_live_indices(super::model(indices));
        }
    }

    // Run details move to the end of the turn as more activities arrive.
    // An earlier slot may already hold the same entry at its new position.
    fn unindex(&mut self, id: Id, index: usize) {
        if self.indices.get(&id) == Some(&index) {
            self.indices.remove(&id);
        }
    }

    pub(in crate::desktop) fn toggle_group(&self, read: &mut Reading, entry: Id) {
        let Some(&i) = self.indices.get(&entry) else {
            return;
        };
        let group = self.stamps[i].line.group;
        if group == 0 {
            return;
        }
        let anchors = read.group_anchors(read.current());
        if self.stamps[i].group_open {
            anchors.retain(|id| {
                self.indices
                    .get(id)
                    .is_none_or(|index| self.stamps[*index].line.group != group)
            });
        } else {
            anchors.insert(entry);
        }
    }

    pub(in crate::desktop) fn toggle_detail(&self, read: &mut Reading, entry: Id) {
        let Some(row) = self
            .indices
            .get(&entry)
            .and_then(|&index| self.side.row_data(index))
        else {
            return;
        };
        let view = read.current();
        let opened = read.opened(view);
        let show = !opened.remove(&entry);
        if show {
            opened.insert(entry);
        }
        if row.running {
            let anchors = read.group_anchors(view);
            if show {
                anchors.insert(entry);
            } else {
                anchors.remove(&entry);
            }
        }
    }

    fn message_controls(&self, d: &Desk) {
        d.set_can_expand_all(self.long_messages.len() > self.expanded_messages.len());
        d.set_can_collapse_all(!self.expanded_messages.is_empty());
    }

    // Slint knows the wrapped line count only after the reader has a width.
    pub(in crate::desktop) fn message_size(&mut self, d: &Desk, entry: i32, long: bool) {
        let id = entry as Id;
        let Some(&i) = self.indices.get(&id) else {
            return;
        };
        let Some(mut row) = self.side.row_data(i) else {
            return;
        };
        if row.kind != "chat" || row.has_detail == long {
            return;
        }
        if long {
            self.long_messages.insert(id);
            if row.expanded {
                self.expanded_messages.insert(id);
            }
        } else {
            self.long_messages.remove(&id);
            self.expanded_messages.remove(&id);
        }
        row.has_detail = long;
        self.side.set_row_data(i, row);
        self.message_controls(d);
    }

    pub fn progress(&mut self, r: &Runtime, d: &Desk, read: &Reading, ids: &BTreeSet<Id>) {
        let Some(t) = r.chats().get(&(d.get_task() as Id)) else {
            return;
        };
        self.overview.update(r, t, d);
        if d.get_no_right() {
            return;
        }
        match read.current() {
            View::Team => {}
            View::Member(id) => super::member_heading(r, d, Some(t), id),
            _ => return,
        }
        self.update_activities(r, d, t, read, ids);
        if read.current() == View::Team {
            self.live_members(d, read);
        }
    }

    fn update_activities(
        &mut self,
        r: &Runtime,
        d: &Desk,
        t: &Task,
        read: &Reading,
        ids: &BTreeSet<Id>,
    ) {
        // In-place tool output and token updates cannot split a group.
        // Reproject once for a batch that appends entries or changes status.
        for &id in ids {
            let Some(e) = t.entry(id).filter(|e| read.includes(e)) else {
                // A live update can replace a failure with a new status.
                if self.indices.contains_key(&id) {
                    self.side(r, d, Some(t), read);
                    return;
                }
                continue;
            };
            let Body::Work { action, .. } = &e.body else {
                continue;
            };
            let metadata = action.kind == ActivityKind::RunInfo
                && action.status == Status::Info
                && !activity::permission(action);
            if metadata && read.current() == View::Team && !self.indices.contains_key(&id) {
                continue;
            }
            let Some(&i) = self.indices.get(&id) else {
                self.side(r, d, Some(t), read);
                return;
            };
            let mut stamp = self.stamps[i].clone();
            let previous = self.side.row_data(i).expect("indexed activity");
            if !(previous.running && action.status == Status::Running
                || previous.run_info && metadata)
            {
                self.side(r, d, Some(t), read);
                return;
            }
            stamp.revision = e.revision;
            let row = self.side_row(r, t, e, read.current(), &stamp);
            self.stamps[i] = stamp;
            if previous != row {
                self.side.set_row_data(i, row);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::{App, visual_tests::Headless};
    use slint::{ComponentHandle, platform};
    use together::domain::Activity;

    #[test]
    fn an_open_live_tool_stays_readable_as_groups_merge_and_split() {
        platform::set_platform(Box::new(Headless)).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let runtime = Runtime::open(dir.path()).unwrap();
        let ui = App::new().unwrap();
        let desk = ui.global::<Desk>();
        let mut timeline = Timeline::default();
        let mut read = Reading::default();
        let mut task = Task::new(1, "test");
        let render = |timeline: &mut Timeline, read: &Reading, task: &Task| {
            timeline.side(&runtime, &desk, Some(task), read);
        };
        let command = |key: &str, status| Activity {
            kind: ActivityKind::Command,
            key: key.into(),
            ..Activity::new("Check", "result", status)
        };
        let first = task.activity(HOST, command("A", Status::Success));
        let live = task.activity(HOST, command("B", Status::Running));
        let row = |id: Id| {
            desk.get_events()
                .iter()
                .find(|r| r.id == id as i32)
                .unwrap()
        };
        render(&mut timeline, &read, &task);
        timeline.toggle_group(&mut read, first);
        render(&mut timeline, &read, &task);
        timeline.toggle_group(&mut read, first);
        timeline.toggle_detail(&mut read, live);
        render(&mut timeline, &read, &task);
        assert!(row(first).folded && row(live).running && row(live).expanded);
        assert_eq!(live, task.activity(HOST, command("B", Status::Success)));
        render(&mut timeline, &read, &task);
        assert!(row(first).group_open && !row(live).folded && row(live).expanded);
        assert_eq!(row(live).blocks.row_data(0).unwrap().text, "result");
        timeline.toggle_group(&mut read, first);
        render(&mut timeline, &read, &task);
        assert!(row(first).folded && row(live).folded);
        timeline.toggle_group(&mut read, first);
        render(&mut timeline, &read, &task);
        assert!(row(live).expanded && !row(live).folded);
        task.activity(HOST, command("B", Status::Failed));
        render(&mut timeline, &read, &task);
        assert!(row(live).bad && row(live).expanded && row(live).group_open);
        assert!(row(first).group_open && !row(live).folded);
        read.filter.mode = Mode::Failed;
        render(&mut timeline, &read, &task);
        assert_eq!(desk.get_events().row_count(), 1);
        assert!(row(live).bad && row(live).expanded && !row(live).grouped);
        // The same call can change status in place while filtered.
        let changed = BTreeSet::from([live]);
        assert_eq!(task.activity(HOST, command("B", Status::Running)), live);
        timeline.update_activities(&runtime, &desk, &task, &read, &changed);
        assert_eq!(desk.get_events().row_count(), 0);
        assert!(!timeline.indices.contains_key(&live));
        assert_eq!(task.activity(HOST, command("B", Status::Failed)), live);
        timeline.update_activities(&runtime, &desk, &task, &read, &changed);
        assert_eq!(desk.get_events().row_count(), 1);
        assert!(row(live).bad && row(live).expanded);
        read.filter.mode = Mode::All;
        // Metadata replacing a previously visible item must leave no stale
        // IDs or duplicates, even when a later entry moves to an earlier slot.
        let last = task.activity(HOST, command("C", Status::Running));
        render(&mut timeline, &read, &task);
        task.activity(
            HOST,
            Activity {
                kind: ActivityKind::RunInfo,
                ..command("B", Status::Info)
            },
        );
        render(&mut timeline, &read, &task);
        assert_eq!(desk.get_events().row_count(), 2);
        assert_eq!(timeline.indices.get(&last), Some(&1));
        assert!(!timeline.indices.contains_key(&live));
    }
}
