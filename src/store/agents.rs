use super::{Profile, Store, executable, mkdir};
use crate::domain::{Agent, Id};
use anyhow::{Result, ensure};
use std::fs;

impl Store {
    pub fn save_agent(&self, p: &mut Profile, agent: Agent) -> Result<Id> {
        let mut a = agent.prepare_edit(&p.agents)?;
        ensure!(
            executable(&a.engine.path),
            tr!("This agent is unavailable. Rescan or choose another agent.")
        );
        let mut created = None;
        if a.cwd.as_os_str().is_empty() {
            let root = self.root.join("workspaces");
            mkdir(&root)?;
            let dir = tempfile::Builder::new()
                .prefix(&format!("agent-{}-", a.id))
                .tempdir_in(root)?;
            a.cwd = dir.path().to_owned();
            created = Some(dir);
        }
        ensure!(
            a.cwd.is_absolute() && a.cwd.is_dir() && fs::read_dir(&a.cwd).is_ok(),
            tr!("Choose an accessible folder or leave blank to create a separate folder")
        );
        a.cwd = crate::platform::canonicalize(&a.cwd)?;
        let mut next = p.clone();
        let id = a.id;
        if id > next.agents.len() {
            next.agent_defaults = Some((&a).into());
            next.agents.push(a)
        } else {
            next.agents[id - 1] = a
        }
        self.profile(&next)?;
        if let Some(dir) = created {
            let _ = dir.keep();
        }
        *p = next;
        Ok(id)
    }
}
