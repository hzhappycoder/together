//! The controller suspends commands and polling until the candidate is ready.
//! Only the single writer can publish it. A worker failure leaves the live store intact.
use super::Runtime;
use crate::store::Migration;
use anyhow::{Context, Result, ensure};
use std::{path::PathBuf, thread::JoinHandle};

pub struct DataMigration(JoinHandle<Result<Migration>>);

impl DataMigration {
    pub fn is_finished(&self) -> bool {
        self.0.is_finished()
    }
}

impl Runtime {
    pub fn check_migration_idle(&self) -> Result<()> {
        ensure!(
            self.workers.is_empty()
                && self.approvals.is_empty()
                && self.tasks.values().all(|task| task.active() == 0),
            tr!("Wait for all agents to finish or stop them before changing the data folder.")
        );
        Ok(())
    }

    pub fn begin_migration(&mut self, target: PathBuf) -> Result<DataMigration> {
        self.check_migration_idle()?;
        self.pending.profile = true;
        self.retry_saves()?;
        let source = self.store.root.clone();
        let profile = self.profile.clone();
        let chats = self.tasks.keys().copied().collect();
        Ok(DataMigration(crate::i18n::spawn(move || {
            Migration::copy(source, target, profile, chats)
        })))
    }

    pub fn finish_migration(&mut self, job: DataMigration) -> Result<()> {
        let copy = job
            .0
            .join()
            .ok()
            .context(tr!("The data copy was interrupted."))??;
        self.check_migration_idle()?;
        self.profile = self.store.activate(&self.data_home, copy)?;
        Ok(())
    }
}
