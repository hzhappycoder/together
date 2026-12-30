use crate::desktop::Desk;
use std::collections::{BTreeMap, BTreeSet};
use together::{
    domain::{Body, Entry, Id, Status},
    tr,
};

#[derive(Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum View {
    #[default]
    Team,
    Rooms,
    Members,
    Room(Id),
    Member(Id),
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Mode {
    #[default]
    All,
    Messages,
    Work,
    Failed,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct TeamFilter {
    pub mode: Mode,
    pub members: BTreeSet<Id>,
}

impl TeamFilter {
    pub fn includes(&self, e: &Entry) -> bool {
        let kind = match self.mode {
            Mode::All => true,
            Mode::Messages => e.chat().is_some(),
            Mode::Work => e.chat().is_none(),
            Mode::Failed => matches!(
                &e.body,
                Body::Work { action, .. }
                    if action.status == Status::Failed && super::activity::operation(action)
            ),
        };
        kind && (self.members.is_empty() || self.members.iter().any(|id| e.visible(*id)))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Scroll {
    pos: f32,
    follow: bool,
}

impl Default for Scroll {
    fn default() -> Self {
        Self {
            pos: 0.,
            follow: true,
        }
    }
}

type SearchOrigin = (slint::SharedString, Id);

struct Screen {
    view: View,
    search: Option<SearchOrigin>,
}

struct Jump {
    search: Option<SearchOrigin>,
    scroll: Scroll,
    opened: BTreeSet<Id>,
    groups: BTreeSet<Id>,
}

#[derive(Default)]
pub struct Reading {
    stack: Vec<Screen>,
    // A message can appear in its room and in several members' timelines.
    opened: BTreeMap<View, BTreeSet<Id>>,
    groups: BTreeMap<View, BTreeSet<Id>>,
    pub filter: TeamFilter,
    offsets: BTreeMap<View, Scroll>,
    previous: Option<Jump>,
    main: Scroll,
}

impl Reading {
    pub fn navigate(&mut self, to: Option<View>) -> Option<SearchOrigin> {
        self.clear_jump();
        let Some(view) = to else {
            return self.stack.pop()?.search;
        };
        if matches!(view, View::Team | View::Rooms | View::Members) {
            self.stack.clear();
        }
        if view != self.current() {
            self.stack.push(Screen { view, search: None });
        }
        None
    }

    // A result in this very room or member log has a temporary jump, but no
    // new screen. The header returns to search and the jump button stays local.
    pub fn remember_search(&mut self, query: slint::SharedString, result: Id) {
        if let Some(jump) = &mut self.previous {
            jump.search = Some((query, result));
        } else if let Some(screen) = self.stack.last_mut() {
            screen.search = Some((query, result));
        }
    }

    pub fn back_to_search(&mut self, d: &Desk) -> Option<SearchOrigin> {
        let search = self.previous.as_mut()?.search.take()?;
        self.undo_jump(d);
        Some(search)
    }

    pub fn back_label(&self) -> &'static str {
        if self.previous.as_ref().is_some_and(|p| p.search.is_some())
            || self.stack.last().is_some_and(|p| p.search.is_some())
        {
            return tr!("Back to search results");
        }
        match self
            .stack
            .iter()
            .rev()
            .nth(1)
            .map(|s| s.view)
            .unwrap_or_default()
        {
            View::Team => tr!("Back to progress"),
            View::Rooms => tr!("Back to chats"),
            View::Members => tr!("Back to members"),
            View::Member(_) => tr!("Back to member activity"),
            View::Room(_) => tr!("Back to conversation"),
        }
    }

    // Anchor an expanded group to any of its original entries. A live
    // operation may join a group with a different leading ID when it ends.
    pub fn group_anchors(&mut self, view: View) -> &mut BTreeSet<Id> {
        self.groups.entry(view).or_default()
    }

    pub(super) fn group_anchor(&self, id: Id) -> bool {
        self.groups
            .get(&self.current())
            .is_some_and(|anchors| anchors.contains(&id))
    }

    pub fn reset_filter_position(&mut self, d: &Desk) {
        self.clear_jump();
        self.offsets.remove(&View::Team);
        d.set_can_return(false);
        d.set_jump(0);
        d.set_highlighted(0);
        d.set_side_follow(true);
        d.set_side_pos(0.);
    }

    pub(super) fn includes(&self, e: &Entry) -> bool {
        match self.current() {
            View::Rooms | View::Members => false,
            View::Team => self.filter.includes(e),
            View::Member(id) => e.visible(id),
            View::Room(id) => e.chat().is_some_and(|m| m.room == id),
        }
    }

    pub fn current(&self) -> View {
        self.stack.last().map(|s| s.view).unwrap_or_default()
    }

    pub fn opened(&mut self, view: View) -> &mut BTreeSet<Id> {
        self.opened.entry(view).or_default()
    }

    pub(super) fn is_open(&self, id: Id) -> bool {
        self.opened
            .get(&self.current())
            .is_some_and(|ids| ids.contains(&id))
    }

    pub fn remember(&mut self, d: &Desk) {
        self.main = Scroll {
            pos: d.get_main_pos(),
            follow: d.get_main_follow(),
        };
        if !d.get_no_right() {
            let scroll = match self.current() {
                View::Rooms | View::Members => Scroll {
                    pos: d.get_list_pos(),
                    follow: false,
                },
                _ => Scroll {
                    pos: d.get_side_pos(),
                    follow: d.get_side_follow(),
                },
            };
            self.offsets.insert(self.current(), scroll);
        }
    }

    pub fn restore(&self, d: &Desk) {
        d.set_main_pos(self.main.pos);
        d.set_main_follow(self.main.follow);
        self.restore_side(d);
    }

    pub fn restore_side(&self, d: &Desk) {
        let pos = self
            .offsets
            .get(&self.current())
            .copied()
            .unwrap_or_default();
        if matches!(self.current(), View::Rooms | View::Members) {
            d.set_list_pos(pos.pos);
        } else {
            d.set_side_pos(pos.pos);
            d.set_side_follow(pos.follow);
        }
        d.set_roster(Default::default());
        d.set_can_return(self.previous.is_some());
    }

    pub fn clear_jump(&mut self) {
        self.previous = None;
    }

    pub fn jump(&mut self, d: &Desk, id: Id) {
        // Following several quotes should retain the original reading position.
        let view = self.current();
        self.previous.get_or_insert_with(|| Jump {
            search: None,
            scroll: Scroll {
                pos: d.get_side_pos(),
                follow: d.get_side_follow(),
            },
            opened: self.opened.get(&view).cloned().unwrap_or_default(),
            groups: self.groups.get(&view).cloned().unwrap_or_default(),
        });
        d.set_can_return(true);
        d.set_jump(id as i32);
    }

    pub fn undo_jump(&mut self, d: &Desk) {
        d.set_jump(0);
        if let Some(p) = self.previous.take() {
            self.opened.insert(self.current(), p.opened);
            self.groups.insert(self.current(), p.groups);
            d.set_can_return(false);
            d.set_side_pos(p.scroll.pos);
            d.set_side_follow(p.scroll.follow);
        }
    }
}
