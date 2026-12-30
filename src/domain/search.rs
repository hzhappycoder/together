//! User-facing searches. These results never enter an agent inbox.
use super::{Entry, MAIN, Task};
use regex::RegexBuilder;

pub struct ChatMatch<'a> {
    pub task: &'a Task,
    pub message: Option<&'a Entry>,
    pub offset: usize,
    pub time: i64,
}

/// Return one row per matching message. A title match without a matching message
/// opens the conversation at its saved reading position, as does an empty query.
pub fn search_chats<'a>(
    tasks: impl IntoIterator<Item = &'a Task>,
    query: &str,
) -> Vec<ChatMatch<'a>> {
    search(tasks, query, false)
}

pub fn search_team<'a>(task: &'a Task, query: &str) -> Vec<ChatMatch<'a>> {
    search([task], query, true)
}

fn search<'a>(
    tasks: impl IntoIterator<Item = &'a Task>,
    query: &str,
    team: bool,
) -> Vec<ChatMatch<'a>> {
    let query = query.trim();
    // Keep byte offsets in the original UTF-8 text, even for Unicode case pairs
    // with different lengths. Fall back to literal search for oversized patterns.
    let pattern = (!query.is_empty())
        .then(|| {
            RegexBuilder::new(&regex::escape(query))
                .case_insensitive(true)
                .build()
                .ok()
        })
        .flatten();
    let find = |s: &str| match &pattern {
        Some(re) => re.find(s).map(|m| m.start()),
        None => s.find(query),
    };
    let mut results = Vec::new();
    for task in tasks {
        let before = results.len();
        if team || !query.is_empty() {
            for entry in &task.entries {
                let offset = match &entry.body {
                    super::Body::Chat(m) if (m.room != MAIN) == team => find(&m.text),
                    super::Body::Work { action, .. } if team => {
                        let title = action.display_title();
                        find(title).or_else(|| find(&action.detail).map(|n| n + title.len() + 1))
                    }
                    _ => None,
                };
                if let Some(offset) = offset {
                    results.push(ChatMatch {
                        task,
                        message: Some(entry),
                        offset,
                        time: entry.time,
                    });
                }
            }
        }
        if !team
            && results.len() == before
            && let Some(offset) = find(&task.title)
        {
            results.push(ChatMatch {
                task,
                message: None,
                offset,
                time: task.last_main_message_time(),
            });
        }
    }
    results.sort_unstable_by_key(|hit| {
        // A tool may echo the same text as a direct or group message. Lead
        // with the original conversation for a keyword search.
        let conversation =
            team && !query.is_empty() && hit.message.is_some_and(|e| e.chat().is_some());
        std::cmp::Reverse((
            conversation,
            hit.time,
            hit.task.id,
            hit.message.map(|e| e.id),
        ))
    });
    results
}
