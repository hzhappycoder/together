//! Decode Slint's signed action argument once, before checking the current modal.
use super::{Desk, View, view::Mode};
use anyhow::{Result, bail};
use together::{
    domain::{AgentId, Id, TaskId},
    i18n::Language,
    runtime::ApprovalId,
    tr,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Destination {
    Chat,
    Agents,
    Settings,
    New,
    Select(TaskId),
    OpenResult { index: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    RetrySaving,
    Search,
    TeamSearch,
    DismissSearch,
    Navigate(Destination),
    Language(Language),
    ChangeDataDir,
    Scan,
    Start { index: usize },
    Pin { chat: TaskId, pinned: bool },
    RenameChat(TaskId),
    DeleteChat(TaskId),
    FinishEdit { chat: TaskId, confirm: bool },
    Send,
    Stop,
    Attach,
    RemoveFile(usize),
    Recover(Id),
    ReadReply(Id),
    Quit(bool),
    ShowLeft,
    Pending,
    ToggleRight,
    Status,
    Later,
    Decide { request: ApprovalId, allowed: bool },
    Roster,
    CloseRoster,
    Room(Id),
    Member(AgentId),
    Back,
    TeamTab(View),
    TeamMode(Mode),
    FilterMember(Id),
    ClearFilters,
    RefreshTeam,
    AllMessages(bool),
    Jump { message: Id },
    Return,
    Expand { entry: Id },
    Group(Id),
    Edit { agent: AgentId, duplicate: bool },
    Disabled(AgentId, bool),
    Cancel,
    Folder,
    Routes { index: usize },
    ApplyRoute { index: usize },
    Save,
}

impl Action {
    pub fn decode(key: &str, raw: i32) -> Result<Self> {
        let invalid = || anyhow::anyhow!(tr!("Invalid value for desktop action “{}”.", key));
        let index = usize::try_from(raw).map_err(|_| invalid())?;
        let id = || (index != 0).then_some(index).ok_or_else(invalid);
        Ok(match key {
            "retry-saving" => Self::RetrySaving,
            "team-search" => Self::TeamSearch,
            "search" => Self::Search,
            "dismiss-search" => Self::DismissSearch,
            "page" => Self::Navigate(match index {
                0 => Destination::Chat,
                1 => Destination::Agents,
                2 => Destination::Settings,
                _ => return Err(invalid()),
            }),
            "new" => Self::Navigate(Destination::New),
            "select" => Self::Navigate(Destination::Select(TaskId(index))),
            "open-result" => Self::Navigate(Destination::OpenResult { index }),
            "language" => Self::Language(*Language::OPTIONS.get(index).ok_or_else(invalid)?),
            "change-data-dir" => Self::ChangeDataDir,
            "scan" => Self::Scan,
            "start" => Self::Start { index },
            "pin-chat" | "unpin-chat" => Self::Pin {
                chat: TaskId(id()?),
                pinned: key == "pin-chat",
            },
            "rename-chat" => Self::RenameChat(TaskId(id()?)),
            "delete-chat" => Self::DeleteChat(TaskId(id()?)),
            "cancel-chat-change" | "confirm-chat-change" => Self::FinishEdit {
                chat: TaskId(id()?),
                confirm: key == "confirm-chat-change",
            },
            "send" => Self::Send,
            "stop" => Self::Stop,
            "attach" => Self::Attach,
            "remove-file" => Self::RemoveFile(index),
            "recover" => Self::Recover(id()?),
            "read-reply" => Self::ReadReply(id()?),
            "quit" | "stay" => Self::Quit(key == "quit"),
            "pending" => Self::Pending,
            "left" => Self::ShowLeft,
            "right" => Self::ToggleRight,
            "status" => Self::Status,
            "later" => Self::Later,
            "allow" | "decline" => Self::Decide {
                request: ApprovalId(id()?),
                allowed: key == "allow",
            },
            "roster" => Self::Roster,
            "close-roster" => Self::CloseRoster,
            "room" => Self::Room(id()?),
            "member" => Self::Member(AgentId(id()?)),
            "back" => Self::Back,
            "team-tab" => Self::TeamTab(match index {
                0 => View::Team,
                1 => View::Rooms,
                2 => View::Members,
                _ => return Err(invalid()),
            }),
            "timeline-mode" => Self::TeamMode(match index {
                0 => Mode::All,
                1 => Mode::Messages,
                2 => Mode::Work,
                3 => Mode::Failed,
                _ => return Err(invalid()),
            }),
            "filter-member" => Self::FilterMember(index),
            "clear-filters" => Self::ClearFilters,
            "refresh-team" => Self::RefreshTeam,
            "expand-all" | "collapse-all" => Self::AllMessages(key == "expand-all"),
            "origin" | "quote" => Self::Jump { message: id()? },
            "return" => Self::Return,
            "group" => Self::Group(id()?),
            "expand" => Self::Expand { entry: id()? },
            "edit" | "duplicate" => Self::Edit {
                agent: AgentId(index),
                duplicate: key == "duplicate",
            },
            "disable" | "enable" => Self::Disabled(AgentId(id()?), key == "disable"),
            "cancel" => Self::Cancel,
            "folder" => Self::Folder,
            "routes" => Self::Routes { index },
            "apply-route" => Self::ApplyRoute { index },
            "save" => Self::Save,
            _ => bail!(tr!("Unknown desktop action “{}”.", key)),
        })
    }
}

pub(super) enum Modal {
    Quit,
    Preview,
    ChatEdit(TaskId),
    Route,
    Agent,
    Permission,
    Search,
    None,
}

impl Modal {
    pub fn current(d: &Desk) -> Self {
        if d.get_quitting() {
            Self::Quit
        } else if d.get_file_open() {
            Self::Preview
        } else if d.get_chat_edit_id() > 0 {
            Self::ChatEdit(TaskId(d.get_chat_edit_id() as Id))
        } else if d.get_route_open() {
            Self::Route
        } else if d.get_form() {
            Self::Agent
        } else if d.get_review() > 0 {
            Self::Permission
        } else if d.get_searching() {
            Self::Search
        } else {
            Self::None
        }
    }

    pub fn allows(&self, action: Action) -> bool {
        use Action::*;
        if matches!(self, Self::Quit) {
            return matches!(action, Quit(_));
        }
        if matches!(action, Quit(_)) {
            return false;
        }
        if action == RetrySaving {
            return true;
        }
        match self {
            Self::Quit | Self::Preview => false,
            Self::ChatEdit(id) => matches!(action, FinishEdit { chat, .. } if *id == chat),
            Self::Route => matches!(action, ApplyRoute { .. }),
            Self::Agent => matches!(
                action,
                Save | Cancel | Folder | Routes { .. } | ApplyRoute { .. }
            ),
            Self::Permission => matches!(action, Decide { .. } | Later | Stop),
            Self::Search => matches!(
                action,
                DismissSearch
                    | Navigate(Destination::OpenResult { .. })
                    | Pin { .. }
                    | RenameChat(_)
                    | DeleteChat(_)
            ),
            Self::None => !matches!(
                action,
                FinishEdit { .. }
                    | Navigate(Destination::OpenResult { .. })
                    | DismissSearch
                    | Decide { .. }
                    | Save
                    | Folder
                    | Cancel
                    | Routes { .. }
                    | ApplyRoute { .. }
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_arguments_cannot_turn_into_ids_or_indices() {
        for key in [
            "delete-chat",
            "allow",
            "open-result",
            "select",
            "edit",
            "page",
        ] {
            assert!(Action::decode(key, -1).is_err());
        }
        for key in ["delete-chat", "allow", "confirm-chat-change", "invalid"] {
            assert!(Action::decode(key, 0).is_err());
        }
        assert_eq!(
            Action::decode("select", 0).unwrap(),
            Action::Navigate(Destination::Select(TaskId(0)))
        );
        assert!(Action::decode("page", 3).is_err());
        assert!(Action::decode("language", 3).is_err());
        assert!(Action::decode("team-tab", 3).is_err());
        assert_eq!(
            Action::decode("allow", i32::MAX).unwrap(),
            Action::Decide {
                request: ApprovalId(i32::MAX as usize),
                allowed: true,
            }
        );
    }

    #[test]
    fn modals_limit_valid_actions_to_the_current_operation() {
        let confirm = Action::decode("confirm-chat-change", 3).unwrap();
        assert!(Modal::ChatEdit(TaskId(3)).allows(confirm));
        assert!(!Modal::ChatEdit(TaskId(2)).allows(confirm));
        assert!(!Modal::None.allows(confirm));
        let hit = Action::decode("open-result", 0).unwrap();
        assert!(Modal::Search.allows(hit));
        assert!(!Modal::Permission.allows(hit));
        assert!(!Modal::Search.allows(Action::Send));
        assert!(Modal::Permission.allows(Action::Stop));
        assert!(!Modal::Route.allows(Action::Save));
        assert!(Modal::Agent.allows(Action::Save));
    }
}
