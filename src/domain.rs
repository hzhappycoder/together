//! All delivery, membership and history checks live here. Engine requests cannot
//! choose their own identity or task. IDs are stable, one-based and never reused.

mod agent;
mod collaboration;
mod context;
mod engine;
mod history;
mod search;
mod task;
mod turns;
mod wrap_up;
pub(crate) use wrap_up::finish_notice;

pub use agent::{Agent, Connection, name};
pub use collaboration::Request;
pub use engine::{Engine, InstructionMode, Kind, Protocol};
pub use history::{Activity, ActivityKind, Body, Entry, Message, Room, Status};
pub use search::{ChatMatch, search_chats, search_team};
pub use task::{Attachment, Delivery, Draft, Member, State, Task, TurnPhase};
pub use turns::{AgentId, Job, TaskId, Ticket};

pub type Id = usize;
pub const USER: Id = 0;
pub const HOST: Id = 1;
pub const MAIN: Id = 0;

pub fn preview(s: &str, n: usize) -> String {
    let mut chars = s.trim().chars();
    let mut result = chars
        .by_ref()
        .take(n)
        .collect::<String>()
        .replace(['\r', '\n'], " ");
    if chars.next().is_some() {
        result.push('…')
    }
    result
}
