use crate::domain::{Agent, Engine, Id};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Layout {
    pub left: f32,
    pub right: f32,
    pub hide_left: bool,
    pub hide_right: bool,
    pub reduced: bool,
    pub theme: i32,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            left: 244.,
            right: 412.,
            hide_left: false,
            hide_right: false,
            reduced: false,
            theme: 0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentDefaults {
    pub engine: Engine,
    pub model: String,
    pub effort: String,
}

impl From<&Agent> for AgentDefaults {
    fn from(agent: &Agent) -> Self {
        Self {
            engine: agent.engine.clone(),
            model: agent.model.clone(),
            effort: agent.effort.clone(),
        }
    }
}

#[derive(Default, Clone, Serialize, Deserialize, PartialEq)]
pub struct Profile {
    #[serde(default)]
    pub language: crate::i18n::Language,
    pub agents: Vec<Agent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_defaults: Option<AgentDefaults>,
    // Keep manual paths for legacy data only. Scans and new agents ignore them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom: Vec<Engine>,
    pub layout: Layout,
    pub current: Id,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub drafts: std::collections::BTreeMap<Id, crate::domain::Draft>,
    // A removed chat's ID must never identify a new conversation.
    #[serde(default)]
    pub max_deleted_task_id: Id,
}
