//! Only committed user edits replace live state. Events already received from an engine
//! must stay in memory even if a snapshot fails. Retrying never schedules work.
use super::Runtime;
use crate::{
    domain::{Agent, Id},
    i18n::Language,
    store::{Layout, Profile},
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub(super) struct Pending {
    pub tasks: BTreeSet<Id>,
    pub profile: bool,
}

impl Runtime {
    pub fn profile(&self) -> &Profile {
        &self.profile
    }
    pub fn root(&self) -> &Path {
        &self.store.root
    }
    pub fn migration_target(&self, parent: &Path) -> Result<PathBuf> {
        self.store.migration_target(parent)
    }
    pub fn save_agent(&mut self, agent: Agent) -> Result<Id> {
        let id = self.store.save_agent(&mut self.profile, agent)?;
        self.pending.profile = false;
        Ok(id)
    }
    pub fn set_agent_disabled(&mut self, id: Id, disabled: bool) -> Result<()> {
        ensure!(
            id > crate::domain::HOST && id <= self.profile.agents.len(),
            tr!("Choose a teammate")
        );
        ensure!(
            !disabled
                || self
                    .tasks
                    .values()
                    .all(|t| t.members.get(&id).is_none_or(|m| m.running.is_none()
                        && m.pending.is_empty()
                        && !m.unconfirmed)),
            tr!(
                "This agent still has work. Wait for it to finish or stop the task before disabling it."
            )
        );
        let mut next = self.profile.clone();
        next.agents[id - 1].disabled = disabled;
        self.store.profile(&next)?;
        self.profile = next;
        self.pending.profile = false;
        Ok(())
    }

    pub fn set_language(&mut self, language: Language) -> Result<()> {
        let mut next = self.profile.clone();
        next.language = language;
        self.store.profile(&next)?;
        self.profile = next;
        self.pending.profile = false;
        Ok(())
    }
    pub fn save_draft(&mut self, id: Id, draft: crate::domain::Draft) -> Result<()> {
        if id != 0 {
            self.chat(id)?;
        }
        if draft.is_empty() {
            if self.profile.drafts.remove(&id).is_none() {
                return Ok(());
            }
        } else {
            if self.profile.drafts.get(&id) == Some(&draft) {
                return Ok(());
            }
            self.profile.drafts.insert(id, draft);
        }
        self.save_profile()
    }

    pub fn stage_layout(&mut self, layout: Layout) {
        self.profile.layout = layout;
        self.pending.profile = true;
    }
    pub fn save_layout(&mut self, layout: Layout) -> Result<()> {
        self.profile.layout = layout;
        self.save_profile()
    }
    pub(super) fn save_profile(&mut self) -> Result<()> {
        let result = self.store.profile(&self.profile);
        self.pending.profile = result.is_err();
        result.context(tr!("Could not save settings."))
    }
    pub(super) fn persist(&mut self, id: Id) -> Result<()> {
        let task = self.chat(id)?;
        let result = self
            .store
            .task(task)
            .with_context(|| tr!("Could not save chat “{}”.", task.title));
        if result.is_ok() {
            self.pending.tasks.remove(&id);
        } else {
            self.pending.tasks.insert(id);
        }
        result
    }
    pub fn unsaved(&self) -> Option<String> {
        let mut names = Vec::new();
        if self.pending.profile {
            names.push(tr!("Settings"));
        }
        for id in &self.pending.tasks {
            names.push(self.tasks[id].title.as_str());
        }
        (!names.is_empty()).then(|| tr!("Not saved: {}", names.join(tr!(", "))))
    }

    pub fn retry_saves(&mut self) -> Result<()> {
        let mut result = Ok(());
        for id in self.pending.tasks.clone() {
            result = result.and(self.persist(id));
        }
        if self.pending.profile {
            result = result.and(self.save_profile());
        }
        result
    }
    pub fn take_error(&mut self) -> String {
        std::mem::take(&mut self.errors)
    }
}
