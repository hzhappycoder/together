use super::{Engine, HOST, Id, USER};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::PathBuf;

/// Legacy profiles explicitly selected an executable. Preserve it when this field is absent. The
/// UI sets new agents to Automatic.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum Connection {
    Automatic,
    #[default]
    Fixed,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Agent {
    pub id: Id,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disabled: bool,
    pub name: String,
    pub engine: Engine,
    #[serde(default)]
    pub connection: Connection,
    pub model: String,
    pub effort: String,
    pub cwd: PathBuf,
    pub instruction: String,
    pub intro: String,
    pub revision: u64,
}

impl Agent {
    /// Resolve identity and revision without touching the workspace or the saved profile.
    pub(crate) fn prepare_edit(mut self, agents: &[Agent]) -> Result<Self> {
        self.name = self.name.trim().to_owned();
        ensure!(!self.name.is_empty(), tr!("Enter a name"));
        let normalized = self.name.to_lowercase();
        let taken = agents
            .iter()
            .any(|other| other.id != self.id && other.name.to_lowercase() == normalized);
        ensure!(!taken, tr!("This name is taken. Choose another name."));
        if self.id == 0 {
            self.disabled = false;
            self.id = agents.len() + 1;
            self.revision = 1;
        } else {
            let old = agents
                .get(self.id - 1)
                .context(tr!("Agent does not exist"))?;
            self.disabled = old.disabled;
            self.revision = old.revision + u64::from(self.needs_new_session(old));
        }
        Ok(self)
    }

    /// Model and effort identifiers belong to a specific executable. Switching protocols could
    /// change their meaning.
    pub fn auto_select(&self) -> bool {
        self.connection == Connection::Automatic
            && self.engine.kind.has_alternatives()
            && self.model.is_empty()
            && self.effort.is_empty()
    }

    pub fn needs_new_session(&self, old: &Self) -> bool {
        self.name != old.name
            || self.cwd != old.cwd
            || self.instruction != old.instruction
            || !self.engine.same_product(&old.engine)
            || (self.engine == old.engine && (self.model != old.model || self.effort != old.effort))
    }

    pub fn copy_draft(&self) -> Self {
        Self {
            id: 0,
            disabled: false,
            revision: 0,
            name: tr!("{} (copy)", self.name),
            ..self.clone()
        }
    }

    pub fn public(&self) -> Value {
        self.public_for(&self.engine)
    }

    pub(super) fn card(&self) -> Value {
        json!({"id":self.id,"name":self.name,"intro":self.intro,"manager":self.id==HOST})
    }

    pub(super) fn public_for(&self, engine: &Engine) -> Value {
        let mut info = self.card();
        if self.disabled {
            info["disabled"] = json!(true);
            info["contact"] = json!(tr!("This agent is disabled and cannot receive messages."));
        } else if engine.kind.chat_only() {
            info["contact"] = json!(if self.id == HOST {
                tr!(
                    "This assistant can only reply to the user. It cannot message agents or post to groups."
                )
            } else {
                tr!(
                    "Use a self-contained private message. This agent can reply to it but cannot initiate chats or post to groups."
                )
            });
        }
        info
    }
}

pub fn name(agents: &[Agent], id: Id) -> &str {
    if id == USER {
        tr!("User")
    } else {
        agents.get(id - 1).map_or(tr!("Unknown agent"), |a| &a.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_after_trimming_and_edits_only_advance_relevant_revisions() {
        let original = Agent {
            id: 1,
            name: "Agent 甲".into(),
            revision: 4,
            ..Default::default()
        };
        let agents = std::slice::from_ref(&original);
        for name in [" AGENT 甲  ", "  "] {
            let draft = Agent {
                name: name.into(),
                ..Default::default()
            };
            assert!(draft.prepare_edit(agents).is_err());
        }
        let mut edit = original.clone();
        edit.name = " Agent 甲 ".into();
        edit.intro = "public".into();
        assert_eq!(edit.clone().prepare_edit(agents).unwrap().revision, 4);
        edit.instruction = "changed".into();
        assert_eq!(edit.prepare_edit(agents).unwrap().revision, 5);
        let new = original.copy_draft().prepare_edit(agents).unwrap();
        assert_eq!((new.id, new.revision), (2, 1));
    }
}
