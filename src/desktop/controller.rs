//! The controller tracks read state per task and handles startup, refresh, and shutdown.
mod actions;
mod bindings;
mod command;
mod files;
mod navigation;
pub use bindings::bind;

use super::{
    App, Desk,
    config::Config,
    view::{self, Reading, View},
};
use anyhow::{Context, Result, ensure};
use slint::ComponentHandle;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use together::{
    domain::Id,
    runtime::{DataMigration, Runtime},
    store::Layout,
    tr,
};

pub struct Controller {
    pub runtime: Runtime,
    migration: Option<DataMigration>,
    config: Config,
    pages: BTreeMap<Id, Reading>,
    timeline: view::Timeline,
    search: view::Search,
    flash: Option<Instant>,
    layout_dirty: Option<(Layout, Instant)>,
    draft_dirty: Option<Instant>,
    closed: bool,
}

fn current(d: &Desk) -> Id {
    d.get_task() as Id
}

fn focus(d: &Desk) {
    d.set_focus_editor(d.get_focus_editor() + 1)
}

fn viewport(ui: &App) -> f32 {
    ui.window().size().width as f32 / ui.window().scale_factor()
}

fn layout(d: &Desk) -> Layout {
    Layout {
        left: d.get_left(),
        right: d.get_right(),
        hide_left: d.get_no_left(),
        hide_right: d.get_no_right(),
        reduced: d.get_reduced(),
        theme: d.get_theme(),
    }
}

fn show_error(d: &Desk, e: anyhow::Error) {
    let text = format!("{e:#}").into();
    if d.get_setup() {
        d.set_issue(text)
    } else if d.get_chat_edit_id() != 0 {
        d.set_chat_error(text)
    } else if d.get_form() {
        d.set_form_error(text)
    } else {
        d.set_error(text)
    }
}

impl Controller {
    pub fn new(ui: &App, path: &Path) -> Result<Self> {
        Self::with_scanner(ui, path, together::engine::scan)
    }

    pub(super) fn with_scanner(
        ui: &App,
        path: &Path,
        scanner: impl Fn() -> Vec<together::domain::Engine> + Send + Sync + 'static,
    ) -> Result<Self> {
        let runtime = Runtime::open(path)?;
        let profile = runtime.profile();
        let d = ui.global::<Desk>();
        super::window::set_fonts(&d);
        super::window::select_language(&d, profile.language)?;
        let l = &profile.layout;
        d.set_left(l.left);
        d.set_right(l.right);
        d.set_no_left(l.hide_left);
        d.set_no_right(l.hide_right);
        d.set_theme(l.theme);
        d.set_reduced(l.reduced);
        d.set_data_dir(runtime.root().display().to_string().into());
        d.set_setup(profile.agents.is_empty());
        d.set_task(profile.current as i32);
        let mut c = Self {
            runtime,
            migration: None,
            config: Config::new(scanner),
            pages: Default::default(),
            timeline: Default::default(),
            search: Default::default(),
            flash: None,
            layout_dirty: None,
            draft_dirty: None,
            closed: false,
        };
        c.config.scan(&d);
        if !d.get_setup() {
            c.restore_draft(&d);
            c.refresh(&d, true);
            Self::open_unread(&d);
            focus(&d)
        }
        Ok(c)
    }

    fn refresh(&mut self, d: &Desk, reset: bool) {
        view::history(&self.runtime, d);
        self.refresh_chat(d, reset);
    }

    fn refresh_chat(&mut self, d: &Desk, reset: bool) {
        view::refresh(
            &self.runtime,
            d,
            self.pages.entry(current(d)).or_default(),
            reset,
            &mut self.timeline,
        )
    }

    pub(super) fn begin_migration(&mut self, d: &Desk, target: PathBuf) -> Result<()> {
        ensure!(self.migration.is_none(), tr!("Copying and verifying data…"));
        self.save_draft(d)?;
        self.runtime.stage_layout(layout(d));
        self.migration = Some(self.runtime.begin_migration(target)?);
        self.layout_dirty = None;
        d.set_error(Default::default());
        d.set_data_updated(false);
        d.set_moving_data(true);
        Ok(())
    }

    fn finish_migration(&mut self, d: &Desk) -> Result<()> {
        if let Some(job) = self.migration.take() {
            let result = self.runtime.finish_migration(job);
            d.set_moving_data(false);
            result.with_context(|| {
                tr!(
                    "Could not change the data folder. Together will continue using {}.",
                    self.runtime.root().display()
                )
            })?;
            d.set_data_dir(self.runtime.root().display().to_string().into());
            d.set_data_updated(true);
        }
        Ok(())
    }

    pub fn tick(&mut self, d: &Desk) -> Result<()> {
        if let Some(job) = &self.migration {
            if !job.is_finished() {
                return Ok(());
            }
            self.finish_migration(d)?;
        }
        if self.config.poll(&mut self.runtime, d)? {
            self.refresh(d, true);
            focus(d)
        }
        if self
            .draft_dirty
            .is_some_and(|start| start.elapsed() >= Duration::from_millis(450))
        {
            self.save_draft(d)?;
        }
        if d.get_form() {
            self.config.session_hint(&self.runtime, d);
        }
        if d.get_quitting() {
            self.quit_summary(d);
        }
        self.search.poll(&self.runtime, d);
        self.sync_events(d, false)?;
        if self
            .flash
            .is_some_and(|start| start.elapsed() >= Duration::from_millis(1550))
        {
            d.set_highlighted(0);
            self.flash = None;
        }
        let l = layout(d);
        if l == self.runtime.profile().layout {
            self.layout_dirty = None;
        } else if self
            .layout_dirty
            .as_ref()
            .is_none_or(|(previous, _)| *previous != l)
        {
            self.layout_dirty = Some((l, Instant::now()));
        } else if self
            .layout_dirty
            .as_ref()
            .is_some_and(|(_, t)| t.elapsed() > Duration::from_millis(350))
        {
            self.layout_dirty = None;
            self.runtime.save_layout(l)?;
        }
        Ok(())
    }

    // Manual refresh consumes the same pending signals as a tick, then reconciles
    // the current view even if the runtime reported no changes.
    fn sync_events(&mut self, d: &Desk, force: bool) -> Result<()> {
        let id = current(d);
        let following = d.get_page() == 0 && d.get_main_follow() && d.get_main_jump() == 0;
        if following && d.get_main_unread() > 0 {
            self.read_replies(d, Id::MAX)?;
        }
        let changed = self.runtime.pump(if following { id } else { 0 });
        if changed.history {
            view::history(&self.runtime, d);
        }
        if d.get_page() == 0 && (force || changed.contains(&id)) {
            if !force && let Some(work) = changed.work_only(id) {
                self.timeline
                    .progress(&self.runtime, d, self.pages.entry(id).or_default(), work);
            } else {
                self.refresh_chat(d, false);
            }
        }
        let error = self.runtime.take_error();
        if !error.is_empty() {
            d.set_error(error.into())
        }
        self.sync_unsaved(d);
        Ok(())
    }

    fn read_replies(&mut self, d: &Desk, through: Id) -> Result<()> {
        let id = current(d);
        let saved = self.runtime.mark_read(id, through);
        view::unread(d, self.runtime.chats().get(&id));
        view::history(&self.runtime, d);
        saved
    }

    fn open_unread(d: &Desk) {
        if d.get_main_follow() && d.get_first_unread() > 0 {
            d.set_main_follow(false);
            d.set_main_jump(d.get_first_unread());
        }
    }

    fn display_chat(&mut self, d: &Desk, id: Id) {
        d.set_menu_id(0);
        d.set_jump(0);
        d.set_main_jump(0);
        d.set_highlighted(0);
        let switched = current(d) != id;
        d.set_task(id as i32);
        self.restore_draft(d);
        self.refresh(d, switched);
        self.pages.entry(id).or_default().restore(d);
        Self::open_unread(d);
        focus(d);
    }

    fn switch(&mut self, d: &Desk, id: Id) -> Result<()> {
        if id != 0 {
            self.runtime.chat(id)?;
        }
        let saved = self.runtime.select_chat(id);
        d.set_page(0);
        self.display_chat(d, id);
        saved
    }

    fn hide_side(&mut self, d: &Desk) {
        if !d.get_no_right() {
            self.pages.entry(current(d)).or_default().remember(d);
            d.set_no_right(true);
        }
    }

    fn show_side(&mut self, d: &Desk) {
        d.set_no_right(false);
        let read = self.pages.entry(current(d)).or_default();
        view::side(&self.runtime, d, read, &mut self.timeline);
        read.restore_side(d);
    }

    fn move_side(&mut self, d: &Desk, to: Option<View>) {
        let read = self.pages.entry(current(d)).or_default();
        let local_search = to.is_none().then(|| read.back_to_search(d)).flatten();
        read.remember(d);
        let search = local_search.or_else(|| read.navigate(to));
        d.set_no_right(false);
        d.set_jump(0);
        d.set_highlighted(0);
        view::side(&self.runtime, d, read, &mut self.timeline);
        read.restore_side(d);
        if let Some((query, entry)) = search {
            d.set_query(query);
            d.set_team_search(true);
            self.search.resume(&self.runtime, d, entry);
            d.set_searching(true);
        }
    }

    fn locate(&mut self, d: &Desk, id: i32, y: f32) {
        if d.get_jump() == id {
            d.set_jump(0);
            d.set_side_follow(false);
            d.set_side_pos(-y);
        } else if d.get_main_jump() == id {
            d.set_main_jump(0);
            d.set_main_follow(false);
            d.set_main_pos(-y);
        } else {
            return;
        }
        d.set_highlighted(id);
        self.flash = Some(Instant::now());
    }

    pub fn close(&mut self, d: &Desk) -> Result<()> {
        if self.closed {
            return Ok(());
        }
        // A window close during the copy must not race the final save.
        self.finish_migration(d)?;
        self.save_draft(d)?;
        // If a previous write still fails, allow the user to keep the window
        // open without stopping unrelated work.
        if let Err(e) = self.runtime.retry_saves() {
            self.sync_unsaved(d);
            return Err(e);
        }
        self.runtime.stage_layout(layout(d));
        if let Err(e) = self.runtime.shutdown() {
            self.refresh(d, true);
            self.sync_unsaved(d);
            return Err(e);
        }
        self.finish_close(d);
        Ok(())
    }

    fn sync_unsaved(&self, d: &Desk) {
        let text = self.runtime.unsaved().unwrap_or_default();
        if d.get_unsaved().as_str() != text {
            d.set_unsaved(text.into());
        }
    }

    fn finish_close(&mut self, d: &Desk) {
        self.config.close(d);
        self.config.shutdown();
        self.closed = true;
    }

    fn quit_summary(&self, d: &Desk) -> bool {
        let mut active = 0;
        let mut waiting = 0;
        for t in self.runtime.chats().values() {
            if t.active() > 0 || t.members.values().any(|m| !m.pending.is_empty()) {
                active += 1;
                waiting += usize::from(self.runtime.approval(t.id).is_some());
            }
        }
        d.set_quit_description(if active == 0 {
            tr!("All tasks have stopped. Quit Together?").into()
        } else {
            match (active, waiting) {
                (1, 0) => tr!("Quitting will stop one active task.").into(),
                (1, _) => tr!("Quitting will stop one task waiting for your approval.").into(),
                (_, 0) => tr!("Quitting will stop {} active tasks.", active).into(),
                _ => tr!(
                    "Quitting will stop {} tasks, including {} awaiting approval.",
                    active,
                    waiting
                )
                .into(),
            }
        });
        active > 0
    }

    pub(super) fn request_close(
        &mut self,
        d: &Desk,
        prompt: impl FnOnce(String) -> rfd::MessageDialogResult,
    ) -> bool {
        if self.quit_summary(d) {
            d.set_quitting(true);
            return false;
        }
        self.confirm_close(d, prompt)
    }

    fn confirm_close(
        &mut self,
        d: &Desk,
        prompt: impl FnOnce(String) -> rfd::MessageDialogResult,
    ) -> bool {
        let Err(error) = self.close(d) else {
            return true;
        };
        let Some(unsaved) = self.runtime.unsaved() else {
            show_error(d, error);
            return false;
        };
        let description = tr!(
            "{}\n\n{}\n\nRetry saving before quitting? Choose No to quit and lose unsaved changes, or Cancel to keep Together open.",
            unsaved,
            format!("{error:#}")
        );
        match prompt(description) {
            rfd::MessageDialogResult::Yes => {
                if let Err(e) = self.close(d) {
                    d.set_error(format!("{e:#}").into());
                    return false;
                }
                true
            }
            rfd::MessageDialogResult::No => {
                // Discard requires an explicit choice. Still make one last best effort.
                let _ = self.runtime.shutdown();
                self.finish_close(d);
                true
            }
            _ => false,
        }
    }
}
