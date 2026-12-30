use super::{
    App, Controller, Desk, View,
    command::{Action, Modal},
    current, focus, view, viewport,
};
use anyhow::{Result, ensure};
use slint::{ComponentHandle, Model};
use together::{domain::Id, tr};

impl Controller {
    pub fn action(&mut self, ui: &App, key: &str, raw: i32) -> Result<()> {
        let d = &ui.global::<Desk>();
        let action = Action::decode(key, raw)?;
        if self.migration.is_some() || !Modal::current(d).allows(action) {
            return Ok(());
        }
        let id = current(d);
        match action {
            Action::RetrySaving => {
                let result = self.runtime.retry_saves();
                self.sync_unsaved(d);
                result?;
            }
            Action::Search | Action::TeamSearch => {
                if !d.get_setup() {
                    d.set_menu_id(0);
                    d.set_roster(Default::default());
                    d.set_team_search(action == Action::TeamSearch);
                    self.search.run(&self.runtime, d);
                    d.set_searching(true);
                }
            }
            Action::DismissSearch => self.close_search(d),
            Action::Navigate(to) => self.navigate(d, to)?,
            Action::Language(language) => {
                if d.get_starting() {
                    return Ok(());
                }
                self.runtime.set_language(language)?;
                super::super::window::select_language(d, language)?;
                self.config.retranslate(d);
                if !d.get_setup() {
                    self.refresh(d, true);
                    if d.get_page() == 1 {
                        view::cards(&self.runtime, d);
                    }
                }
            }
            Action::Routes { index } => self.config.routes(&self.runtime, d, index)?,
            Action::ApplyRoute { index } => self.config.apply_route(&self.runtime, d, index)?,
            Action::ChangeDataDir => {
                if d.get_page() == 2 {
                    self.choose_data_dir(d)?;
                }
            }
            Action::Scan => self.config.scan(d),
            Action::Start { index } => {
                if d.get_setup() {
                    self.config.start(&self.runtime, d, index)?;
                }
            }
            Action::Pin { chat, pinned } => {
                self.runtime.set_pinned(chat.0, pinned)?;
                view::history(&self.runtime, d);
                if d.get_searching() {
                    self.search.pinned(chat.0, pinned);
                }
            }
            Action::RenameChat(chat) => self.edit_chat(d, chat.0, false)?,
            Action::DeleteChat(chat) => self.edit_chat(d, chat.0, true)?,
            Action::FinishEdit { chat, confirm } => self.finish_edit(d, chat.0, confirm)?,
            Action::Send => self.send(d)?,
            Action::Stop => {
                self.runtime.stop(id);
                self.refresh(d, false)
            }
            Action::Attach => {
                Self::attach(d)?;
                self.save_draft(d)?;
            }
            Action::RemoveFile(index) => {
                let mut files = d.get_attachments().iter().collect::<Vec<_>>();
                if index < files.len() {
                    files.remove(index);
                    d.set_attachments(crate::desktop::model(files));
                    self.save_draft(d)?;
                    focus(d);
                }
            }
            Action::Recover(entry) => self.recover_message(d, entry)?,
            Action::ReadReply(entry) => {
                if d.get_page() == 0 && entry == d.get_first_unread() as Id {
                    self.read_replies(d, entry)?;
                }
            }
            Action::Quit(confirmed) => {
                d.set_quitting(false);
                if confirmed && self.confirm_close(d, super::bindings::save_prompt) {
                    ui.hide()?;
                } else if matches!(Modal::current(d), Modal::None) {
                    focus(d);
                }
            }
            Action::Pending => {
                let task = self.runtime.approvals().next().map(|a| a.ticket.task);
                if let Some(task) = task {
                    self.navigate(d, super::command::Destination::Select(task))?;
                    d.set_review(d.get_approval());
                }
            }
            Action::ShowLeft => {
                if viewport(ui) < 960. {
                    self.hide_side(d)
                }
                d.set_no_left(false);
            }
            Action::ToggleRight if d.get_no_right() => self.show_side(d),
            Action::ToggleRight => self.hide_side(d),
            Action::Status => self.open_status(d),
            Action::Later => d.set_review(0),
            Action::Decide { request, allowed } => {
                ensure!(
                    d.get_review() as Id == request.0,
                    tr!("The permission request changed. Review it again.")
                );
                d.set_review(0);
                let result = self.runtime.decide(id, request, allowed);
                self.refresh(d, false);
                result?;
            }
            Action::Roster => view::roster(&self.runtime, d, self.pages.entry(id).or_default()),
            Action::CloseRoster => d.set_roster(Default::default()),
            Action::Room(room) => self.move_side(d, Some(View::Room(room))),
            Action::Member(agent) => self.move_side(d, Some(View::Member(agent.0))),
            Action::Back => self.move_side(d, None),
            Action::RefreshTeam => self.sync_events(d, true)?,
            Action::TeamTab(tab) => self.move_side(d, Some(tab)),
            Action::TeamMode(_) | Action::FilterMember(_) | Action::ClearFilters => {
                let read = self.pages.entry(id).or_default();
                if read.current() != View::Team {
                    return Ok(());
                }
                match action {
                    Action::TeamMode(mode) if mode != read.filter.mode => read.filter.mode = mode,
                    Action::ClearFilters => read.filter = Default::default(),
                    Action::FilterMember(0) => read.filter.members.clear(),
                    Action::FilterMember(agent)
                        if self.runtime.chat(id)?.members.contains_key(&agent) =>
                    {
                        if !read.filter.members.remove(&agent) {
                            read.filter.members.insert(agent);
                        }
                    }
                    _ => return Ok(()),
                }
                read.reset_filter_position(d);
                view::side(&self.runtime, d, read, &mut self.timeline);
            }
            Action::AllMessages(expand) => {
                let read = self.pages.entry(id).or_default();
                if let View::Room(_) = read.current() {
                    let opened = read.opened(read.current());
                    if expand {
                        opened.extend(&self.timeline.long_messages);
                    } else {
                        opened.retain(|id| !self.timeline.long_messages.contains(id));
                    }
                    view::side(&self.runtime, d, read, &mut self.timeline);
                }
            }
            Action::Jump { message } => self.jump_to(d, message)?,
            Action::Return => {
                let read = self.pages.entry(id).or_default();
                read.undo_jump(d);
                view::side(&self.runtime, d, read, &mut self.timeline);
            }
            Action::Group(entry) => {
                let read = self.pages.entry(id).or_default();
                self.timeline.toggle_group(read, entry);
                d.set_side_follow(false);
                view::side(&self.runtime, d, read, &mut self.timeline);
            }
            Action::Expand { entry } => {
                let read = self.pages.entry(id).or_default();
                self.timeline.toggle_detail(read, entry);
                d.set_side_follow(false);
                view::side(&self.runtime, d, read, &mut self.timeline);
            }
            Action::Disabled(agent, disabled) => {
                d.set_menu_id(0);
                self.runtime.set_agent_disabled(agent.0, disabled)?;
                view::cards(&self.runtime, d);
                self.refresh(d, true);
            }
            Action::Edit { agent, duplicate } => {
                self.config.open(&self.runtime, d, agent.0, duplicate)?
            }
            Action::Cancel => {
                self.config.close(d);
                if d.get_page() == 0 {
                    focus(d)
                }
            }
            Action::Folder => self.choose_workspace(d),
            Action::Save => {
                self.config.save(&mut self.runtime, d)?;
                if d.get_page() == 0 {
                    focus(d)
                }
                self.refresh(d, true)
            }
        }
        Ok(())
    }

    fn send(&mut self, d: &Desk) -> Result<()> {
        let id = current(d);
        if d.get_draft().trim().is_empty() && d.get_attachments().row_count() == 0 {
            return Ok(());
        }
        let next = self.runtime.send_draft(id, Self::draft(d))?;
        d.set_attachments(Default::default());
        d.set_draft("".into());
        // The chat is already committed. A failed draft cleanup must not invite a resend.
        let saved = self.save_draft(d);
        d.set_greeting(false);
        if id == 0 {
            self.pages.remove(&0);
            self.switch(d, next)?;
        } else {
            d.set_main_jump(0);
            d.set_main_follow(true);
            self.refresh(d, false);
            focus(d)
        }
        saved
    }

    fn edit_chat(&mut self, d: &Desk, id: Id, delete: bool) -> Result<()> {
        let chat = self.runtime.chat(id)?;
        if delete {
            chat.check_deletable()?;
        }
        let title = chat.title.as_str().into();
        if d.get_searching() {
            self.close_search(d);
        }
        d.set_focus_chat(0);
        d.set_deleting_chat(delete);
        d.set_chat_title(title);
        d.set_chat_edit_id(id as i32);
        Ok(())
    }

    fn finish_edit(&mut self, d: &Desk, id: Id, confirm: bool) -> Result<()> {
        if confirm {
            self.confirm_chat_change(d, id)?;
        }
        d.set_chat_edit_id(0);
        d.set_chat_title(Default::default());
        d.set_chat_error(Default::default());
        d.set_deleting_chat(false);
        if d.get_history().iter().any(|row| row.id == id as i32) {
            d.set_focus_chat(id as i32);
        } else {
            focus(d);
        }
        Ok(())
    }

    pub(super) fn close_search(&mut self, d: &Desk) {
        self.search = Default::default();
        d.set_search_selection(0);
        d.set_search_pending(false);
        d.set_searching(false);
        d.set_team_search(false);
        d.set_query(Default::default());
        d.set_has_query(false);
        d.set_search_results(Default::default());
    }

    fn confirm_chat_change(&mut self, d: &Desk, id: Id) -> Result<()> {
        if d.get_deleting_chat() {
            self.runtime.delete_chat(id)?;
            self.pages.remove(&id);
            if id == current(d) {
                self.display_chat(d, 0);
                return Ok(());
            }
        } else {
            self.runtime.rename_chat(id, &d.get_chat_title())?;
            if id == current(d) {
                d.set_topic(self.runtime.chat(id)?.title.as_str().into());
            }
        }
        view::history(&self.runtime, d);
        Ok(())
    }

    pub fn change(&mut self, d: &Desk, key: &str) {
        if self.migration.is_some() {
            return;
        }
        match key {
            "activity-times" => view::activity_times(&self.runtime, d),
            "draft" => self.draft_dirty = Some(std::time::Instant::now()),
            "query" if d.get_searching() => self.search.edit(&self.runtime, d),
            "search-now" if d.get_searching() => {
                if d.get_search_pending() {
                    self.search.run(&self.runtime, d)
                }
            }
            "more-results" if d.get_searching() => self.search.more(&self.runtime),
            "filter" => {
                d.set_menu_id(0);
                view::cards(&self.runtime, d)
            }
            _ => {
                self.config.change(&self.runtime, d, key);
                if d.get_form() {
                    self.config.session_hint(&self.runtime, d);
                }
            }
        }
    }
}
