use super::{Profile, Store};
use crate::domain::{HOST, Id, Task};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{collections::BTreeMap, fs, path::PathBuf};

/// Deterministic observation of the commit boundary, including failures between
/// a successful intent write and recording the result of an external action.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct WriteProbe {
    pub attempts: std::cell::Cell<usize>,
    pub fail_at: std::cell::Cell<usize>,
}

impl Store {
    pub fn load(&self) -> Result<(Profile, BTreeMap<Id, Task>)> {
        let p = self.root.join("profile.json");
        let profile: Profile = if p.try_exists()? {
            serde_json::from_slice(&fs::read(&p)?).context(tr!(
                "Could not read settings. The original file is unchanged."
            ))?
        } else {
            Profile::default()
        };
        profile.language.activate();
        ensure!(
            profile
                .agents
                .iter()
                .enumerate()
                .all(|(i, a)| a.id == i + 1 && (a.id != HOST || !a.disabled)),
            tr!("Invalid agent ID")
        );
        let mut tasks = BTreeMap::new();
        let mut migrated = std::collections::BTreeSet::new();
        for file in fs::read_dir(self.root.join("tasks"))? {
            let path = file?.path();
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            let mut t: Task = serde_json::from_slice(&fs::read(&path)?)
                .with_context(|| tr!("Could not read chat history at {}", path.display()))?;
            ensure!(
                t.id > 0
                    && path == self.root.join(format!("tasks/{}.json", t.id))
                    && t.members.contains_key(&HOST)
                    && t.members
                        .keys()
                        .all(|&i| i > 0 && i <= profile.agents.len()),
                tr!(
                    "Inconsistent chat ID or agent settings. Check {}",
                    path.display()
                )
            );
            t.validate_history().with_context(|| {
                tr!(
                    "Inconsistent chat history. Original file preserved at {}",
                    path.display()
                )
            })?;
            for (&id, member) in &mut t.members {
                if member.bind_legacy(&profile.agents[id - 1])? {
                    migrated.insert(t.id);
                }
            }
            tasks.insert(t.id, t);
        }
        // Validate all snapshots before changing any interrupted state.
        for t in tasks.values_mut() {
            let interrupted = t.active() > 0 || t.members.values().any(|m| !m.pending.is_empty());
            if interrupted {
                t.recover();
            }
            if interrupted || migrated.contains(&t.id) {
                self.task(t)?;
            }
        }
        Ok((profile, tasks))
    }

    pub(super) fn write(&self, path: PathBuf, obj: &impl Serialize) -> Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        let mut buf = std::io::BufWriter::new(tmp.as_file_mut());
        serde_json::to_writer(&mut buf, obj)?;
        std::io::Write::flush(&mut buf)?;
        drop(buf);
        tmp.as_file().sync_all()?;
        tmp.persist(path)?;
        Ok(())
    }

    pub fn profile(&self, p: &Profile) -> Result<()> {
        self.write(self.root.join("profile.json"), p)
    }

    pub fn task(&self, t: &Task) -> Result<()> {
        #[cfg(test)]
        {
            let attempt = self.writes.attempts.get() + 1;
            self.writes.attempts.set(attempt);
            ensure!(
                self.writes.fail_at.get() != attempt,
                "simulated snapshot failure"
            );
        }
        self.write(self.root.join(format!("tasks/{}.json", t.id)), t)
    }

    pub(crate) fn delete_task(&self, profile: &mut Profile, id: Id) -> Result<()> {
        let mut next = profile.clone();
        next.drafts.remove(&id);
        next.max_deleted_task_id = next.max_deleted_task_id.max(id);
        if next.current == id {
            next.current = 0;
        }
        // Reserve the ID before unlinking the snapshot, even if the app exits between writes.
        self.profile(&next)?;
        if let Err(error) = fs::remove_file(self.root.join(format!("tasks/{id}.json"))) {
            self.profile(profile)?;
            return Err(error.into());
        }
        *profile = next;
        Ok(())
    }
}
