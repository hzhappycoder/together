use super::Runtime;
use crate::domain::{Id, Task};
use anyhow::{Context, Result};

impl Runtime {
    pub(super) fn next_chat_id(&self) -> Result<Id> {
        let last = self.tasks.keys().next_back().copied().unwrap_or(0);
        last.max(self.profile.max_deleted_task_id)
            .checked_add(1)
            .filter(|&id| i32::try_from(id).is_ok())
            .context(tr!("Could not allocate a new chat ID."))
    }

    pub fn chats(&self) -> &std::collections::BTreeMap<Id, Task> {
        &self.tasks
    }

    pub fn select_chat(&mut self, id: Id) -> Result<()> {
        // Legacy snapshots have only a dot. Newer snapshots track individual replies.
        if id != 0 && self.chat(id)?.unread && self.chat(id)?.first_unread.is_none() {
            self.tasks.get_mut(&id).expect("validated chat").unread = false;
            self.pending.tasks.insert(id);
        }
        self.profile.current = id;
        self.pending.profile = true;
        self.retry_saves()
    }

    /// A visible reply advances just this chat. Following the bottom consumes the rest.
    pub fn mark_read(&mut self, id: Id, through: Id) -> Result<()> {
        let task = self.tasks.get_mut(&id).context(tr!("Chat not found"))?;
        if task.first_unread.is_none_or(|first| through < first) {
            return Ok(());
        }
        let next = task.unread_replies().find(|&entry| entry > through);
        task.first_unread = next;
        task.unread = next.is_some();
        self.persist(id)
    }

    pub fn chat(&self, id: Id) -> Result<&Task> {
        self.tasks.get(&id).context(tr!("Chat not found"))
    }

    pub(super) fn save_chat(&mut self, chat: Task) -> Result<()> {
        self.store
            .task(&chat)
            .context(tr!("Could not save chat changes."))?;
        self.pending.tasks.remove(&chat.id);
        self.tasks.insert(chat.id, chat);
        Ok(())
    }

    pub fn set_pinned(&mut self, id: Id, pinned: bool) -> Result<()> {
        let mut chat = self.chat(id)?.clone();
        chat.pinned = pinned;
        self.save_chat(chat)
    }

    pub fn rename_chat(&mut self, id: Id, title: &str) -> Result<()> {
        let mut chat = self.chat(id)?.clone();
        chat.rename(title)?;
        self.save_chat(chat)
    }

    pub fn delete_chat(&mut self, id: Id) -> Result<()> {
        self.chat(id)?.check_deletable()?;
        self.store
            .delete_task(&mut self.profile, id)
            .context(tr!("Could not delete this chat."))?;
        self.pending.profile = false;
        self.pending.tasks.remove(&id);
        self.tasks.remove(&id);
        Ok(())
    }
}
