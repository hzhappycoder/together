use super::{Controller, Desk, View, command::Destination, current, view};
use anyhow::{Context, Result};
use slint::Model;
use together::{
    domain::{Entry, HOST, Id, MAIN},
    tr,
};

impl Controller {
    pub(super) fn navigate(&mut self, d: &Desk, to: Destination) -> Result<()> {
        let id = current(d);
        if d.get_page() == 0 {
            self.save_draft(d)?;
            self.pages.entry(id).or_default().remember(d)
        }
        d.set_menu_id(0);
        d.set_roster(Default::default());
        match to {
            Destination::Agents => {
                d.set_page(1);
                view::cards(&self.runtime, d);
            }
            Destination::Settings => d.set_page(2),
            Destination::Chat => self.switch(d, id)?,
            Destination::Select(chat) => self.switch(d, chat.0)?,
            Destination::New => {
                d.set_greeting(false);
                self.switch(d, 0)?;
            }
            Destination::OpenResult { index } => {
                let Some(hit) = d.get_search_results().row_data(index) else {
                    return Ok(());
                };
                let team = d.get_team_search().then(|| d.get_query());
                self.close_search(d);
                if let Some(query) = team {
                    let entry = hit.message as Id;
                    let task = self.runtime.chat(id)?;
                    if let Some(e) = task.entry(entry) {
                        match &e.body {
                            together::domain::Body::Work { agent, .. } => {
                                let agent = *agent;
                                let read = self.pages.entry(id).or_default();
                                let same_view = read.current() == View::Member(agent);
                                if same_view {
                                    read.jump(d, entry);
                                }
                                read.opened(View::Member(agent)).insert(entry);
                                read.group_anchors(View::Member(agent)).insert(entry);
                                if same_view {
                                    view::side(&self.runtime, d, read, &mut self.timeline);
                                } else {
                                    self.move_side(d, Some(View::Member(agent)));
                                    d.set_jump(hit.message);
                                }
                            }
                            _ => self.jump_to(d, entry)?,
                        }
                        let read = self.pages.entry(id).or_default();
                        read.remember_search(query, entry);
                        d.set_back_label(read.back_label().into());
                    }
                    return Ok(());
                }
                self.switch(d, Id::try_from(hit.chat)?)?;
                if hit.message != 0 {
                    d.set_main_jump(hit.message);
                }
            }
        }
        Ok(())
    }

    pub(super) fn open_status(&mut self, d: &Desk) {
        if d.get_approval() > 0 {
            d.set_review(d.get_approval());
        } else if d.get_silent() {
            Self::append_text(
                d,
                tr!("What progress have you made, and what still needs checking?"),
            );
            self.draft_dirty = Some(std::time::Instant::now());
        } else if d.get_failure() > 0 {
            self.move_side(d, Some(View::Member(d.get_failure() as Id)))
        } else if d.get_active().row_count() > 1 {
            self.move_side(d, Some(View::Members))
        } else if let Some(active) = d.get_active().row_data(0) {
            self.move_side(d, Some(View::Member(active.id as Id)))
        } else {
            self.move_side(d, Some(View::Member(HOST)))
        }
    }

    pub(super) fn jump_to(&mut self, d: &Desk, message: Id) -> Result<()> {
        let id = current(d);
        let room = self
            .runtime
            .chat(id)?
            .entry(message)
            .and_then(Entry::chat)
            .context(tr!("Could not find the original message"))?
            .room;
        let read = self.pages.entry(id).or_default();
        if room == MAIN {
            d.set_main_jump(message as i32)
        } else if read.current() == View::Room(room) {
            read.jump(d, message);
            read.opened(View::Room(room)).insert(message);
            view::side(&self.runtime, d, read, &mut self.timeline);
        } else {
            read.opened(View::Room(room)).insert(message);
            self.move_side(d, Some(View::Room(room)));
            d.set_jump(message as i32)
        }
        Ok(())
    }
}
