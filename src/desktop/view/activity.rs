//! Project public history into a readable sequence without rewriting entries.
//! Every disclosure still points at the original event ID, including search hits.
use super::{View, local_day};
use slint::SharedString;
use together::{
    domain::{Activity, ActivityKind, Body, Id, Status, Task},
    tr,
};

#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Line {
    pub id: Id,
    pub group: Id,
    pub summary: SharedString,
    pub run_info: bool,
}

fn matches_template(title: &str, templates: [&str; 2]) -> bool {
    templates.iter().any(|t| {
        t.split_once("{}")
            .or_else(|| t.split_once("{:?}"))
            .is_some_and(|(before, after)| {
                title
                    .strip_prefix(before)
                    .and_then(|s| s.strip_suffix(after))
                    .is_some_and(|value| !value.is_empty())
            })
    })
}

// Older snapshots have only a localized title. Restrict the fallback to known
// application records. Do not reinterpret arbitrary tool titles.
pub(super) fn kind(a: &Activity) -> ActivityKind {
    use ActivityKind::*;
    if a.kind != Other || a.status != Status::Info || permission(a) {
        return a.kind;
    }
    let title = a.title.as_str();
    if tr!(@all "Progress update").contains(&title) {
        Progress
    } else if tr!(@all "Reasoning summary").contains(&title) {
        Summary
    } else if tr!(@all "Work plan").contains(&title) {
        Plan
    } else if tr!(@all "Turn complete").contains(&title) {
        TurnComplete
    } else if tr!(@all "Processing").iter().any(|p| title.starts_with(p))
        && matches_template(&a.detail, tr!(@all "Message IDs: {:?}"))
    {
        TurnStart
    } else if a.key.ends_with("/usage")
        || tr!(@all "Work instructions").contains(&title)
        || [
            tr!(@all "Model · {}"),
            tr!(@all "Reasoning effort · {}"),
            tr!(@all "Tokens this turn: {}"),
            tr!(@all "Session tokens: {}"),
            tr!(@all "Context used: {} tokens"),
        ]
        .into_iter()
        .any(|pair| matches_template(title, pair))
    {
        RunInfo
    } else {
        Other
    }
}

pub(super) fn permission(a: &Activity) -> bool {
    a.key.contains("/permission/") || a.key.starts_with("permission/")
}

// A failed tool attempt is distinct from a failed turn or a delivery error.
// Older engines recorded a call ID but no kind. Keep unclassified failures
// without a call ID visible, since those can affect the whole task.
pub(super) fn operation(a: &Activity) -> bool {
    use ActivityKind::*;
    if !matches!(a.status, Status::Success | Status::Failed) || permission(a) {
        return false;
    }
    match a.kind {
        Read | Search | List | Command | Edit | Tool | Mcp => true,
        Other => {
            let has_call_id = !a.key.is_empty() && a.key.rsplit('/').next() != Some("usage");
            a.status == Status::Success || has_call_id
        }
        _ => false,
    }
}

fn run_metadata(a: &Activity) -> Option<ActivityKind> {
    use ActivityKind::*;
    // Older Codex adapters marked automatic retries as failures.
    if a.kind == Other
        && a.status == Status::Failed
        && a.key.is_empty()
        && tr!(@all "Engine retrying").contains(&a.title.as_str())
    {
        return Some(RunInfo);
    }
    if a.status != Status::Info || permission(a) {
        return None;
    }
    match kind(a) {
        k @ (TurnStart | RunInfo | TurnComplete) => Some(k),
        _ => None,
    }
}

fn count_label(kind: ActivityKind, n: usize) -> String {
    use ActivityKind::*;
    match (kind, n) {
        (Read, 1) => tr!("1 file read").into(),
        (Read, _) => tr!("{} file reads", n),
        (Search, 1) => tr!("1 search").into(),
        (Search, _) => tr!("{} searches", n),
        (List, 1) => tr!("1 folder listing").into(),
        (List, _) => tr!("{} folder listings", n),
        (Command, 1) => tr!("1 command").into(),
        (Command, _) => tr!("{} commands", n),
        (Edit, 1) => tr!("1 file edit").into(),
        (Edit, _) => tr!("{} file edits", n),
        (Mcp | Tool, 1) => tr!("1 tool call").into(),
        (Mcp | Tool, _) => tr!("{} tool calls", n),
        (_, 1) => tr!("1 completed action").into(),
        _ => tr!("{} completed actions", n),
    }
}

#[derive(Default)]
struct Operations {
    first: usize,
    counts: Vec<(ActivityKind, usize)>,
    failed: bool,
}

impl Operations {
    fn add(&mut self, lines: &mut Vec<Line>, id: Id, action: &Activity) {
        if self.counts.is_empty() {
            self.first = lines.len();
        }
        self.failed |= action.status == Status::Failed;
        let kind = if action.kind == ActivityKind::Mcp {
            ActivityKind::Tool
        } else {
            action.kind
        };
        if let Some((_, n)) = self.counts.iter_mut().find(|(k, _)| *k == kind) {
            *n += 1;
        } else {
            self.counts.push((kind, 1));
        }
        lines.push(Line {
            id,
            group: lines.get(self.first).map_or(id, |r| r.id),
            ..Line::default()
        });
    }

    fn finish(&mut self, lines: &mut [Line]) {
        // A failed edit does not imply that a file was changed. Count
        // attempts without claiming success or inferring a later recovery.
        if std::mem::take(&mut self.failed) {
            let n = lines.len() - self.first;
            lines[self.first].summary = if n == 1 {
                tr!("1 action").into()
            } else {
                tr!("{} actions", n).into()
            };
            self.counts.clear();
            return;
        }
        if let Some(summary) = self
            .counts
            .drain(..)
            .map(|(k, n)| count_label(k, n))
            .reduce(|a, b| tr!("{} · {}", a, b))
        {
            lines[self.first].summary = summary.into();
        }
    }
}

fn finish_run(lines: &mut Vec<Line>, run: &mut Vec<Line>) {
    if let Some(first) = run.first_mut() {
        first.summary = tr!("Run details").into();
        lines.append(run);
    }
}

// Group before filtering. A message or a change of actor hidden by a filter
// must still split operations. A member sees only their own history.
pub(super) fn layout(task: &Task, view: View) -> Vec<Line> {
    use ActivityKind::*;
    let mut lines = Vec::new();
    let mut run = Vec::new();
    let mut ops = Operations::default();
    let mut previous = None;
    for e in &task.entries {
        if let View::Member(id) = view
            && !e.visible(id)
        {
            continue;
        }
        if let Body::Work { agent, action } = &e.body {
            if let Some(kind) = run_metadata(action) {
                if kind != RunInfo {
                    ops.finish(&mut lines);
                }
                if matches!(view, View::Member(_)) {
                    if kind == TurnStart {
                        finish_run(&mut lines, &mut run);
                    }
                    run.push(Line {
                        id: e.id,
                        group: run.first().map_or(e.id, |line| line.id),
                        run_info: true,
                        ..Line::default()
                    });
                    if kind == TurnComplete {
                        finish_run(&mut lines, &mut run);
                    }
                }
                continue;
            }
            if operation(action) {
                let current = (*agent, local_day(e));
                if previous != Some(current) {
                    ops.finish(&mut lines);
                }
                previous = Some(current);
                ops.add(&mut lines, e.id, action);
                continue;
            }
        }
        ops.finish(&mut lines);
        lines.push(Line {
            id: e.id,
            ..Line::default()
        });
    }
    ops.finish(&mut lines);
    finish_run(&mut lines, &mut run);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use together::{domain::HOST, i18n::Language};

    #[test]
    fn legacy_run_information_is_recognized_across_languages_without_hiding_failures() {
        for language in [Language::En, Language::Zh] {
            language.activate();
            for (title, detail, expected) in [
                (
                    "开始处理 · 1 条消息",
                    "消息编号 [1]",
                    ActivityKind::TurnStart,
                ),
                (
                    "Processing · Messages: 1",
                    "Message IDs: [1]",
                    ActivityKind::TurnStart,
                ),
                ("Model · example", "", ActivityKind::RunInfo),
                ("思考强度 · 最高", "", ActivityKind::RunInfo),
                ("本轮 134 Token", "", ActivityKind::RunInfo),
                ("Context used: 34 tokens", "", ActivityKind::RunInfo),
                ("Work instructions", "details", ActivityKind::RunInfo),
                ("本轮结束", "", ActivityKind::TurnComplete),
                ("工作计划", "核对记录", ActivityKind::Plan),
                ("Progress update", "Reviewing", ActivityKind::Progress),
                ("Processing the file", "", ActivityKind::Other),
                ("Model not available", "", ActivityKind::Other),
            ] {
                assert_eq!(kind(&Activity::new(title, detail, Status::Info)), expected);
                assert_eq!(
                    kind(&Activity::new(title, detail, Status::Failed)),
                    ActivityKind::Other
                );
            }
        }
    }

    #[test]
    fn mixed_operations_preserve_boundaries_and_do_not_infer_tool_purpose() {
        use ActivityKind::*;
        let mut t = Task::new(1, "test");
        let mut add = |agent, kind, status, key: &str| {
            t.activity(
                agent,
                Activity {
                    kind,
                    key: key.into(),
                    ..Activity::new("unclassified", "", status)
                },
            )
        };
        add(HOST, Read, Status::Success, "");
        add(HOST, Command, Status::Success, "");
        add(HOST, Read, Status::Success, "");
        add(HOST, Search, Status::Success, "");
        add(HOST, Other, Status::Success, "permission/1");
        add(HOST, Tool, Status::Success, "");
        add(2, Tool, Status::Success, "");
        add(HOST, Other, Status::Success, "");
        add(HOST, Command, Status::Stopped, "");
        add(HOST, Plan, Status::Info, "");
        add(HOST, Command, Status::Running, "");
        add(HOST, Command, Status::Failed, "");
        add(HOST, Read, Status::Success, "");
        add(HOST, Read, Status::Success, "");
        let tomorrow = t.entries.last().unwrap().time + 86_400_000;
        t.entries.last_mut().unwrap().time = tomorrow;
        Language::Zh.activate();
        let rows = layout(&t, View::Team);
        assert_eq!(
            rows.iter().map(|l| l.group).collect::<Vec<_>>(),
            [1, 1, 1, 1, 0, 6, 7, 8, 0, 0, 0, 12, 12, 14]
        );
        assert_eq!(
            rows[0].summary,
            "已读取文件 2 次 · 已运行 1 条命令 · 已搜索 1 次"
        );
        assert_eq!(rows[7].summary, "已完成 1 次操作");
        assert_eq!(rows[11].summary, "共执行 2 次操作");
        Language::En.activate();
        let rows = layout(&t, View::Team);
        assert_eq!(rows[0].summary, "2 file reads · 1 command · 1 search");
        assert_eq!(rows[5].summary, "1 tool call");
        assert_eq!(rows[7].summary, "1 completed action");
        assert_eq!(rows[11].summary, "2 actions");
    }

    #[test]
    fn historical_calls_and_retries_do_not_swallow_a_blocked_turn() {
        let mut task = Task::new(1, "test");
        let mut failed = |key: &str, title: &str| {
            task.activity(
                HOST,
                Activity {
                    key: key.into(),
                    ..Activity::new(title, "detail", Status::Failed)
                },
            )
        };
        let call = failed("old-edit", "edit");
        let retry = failed("", tr!(@all "Engine retrying")[1]);
        let permission = failed("permission/42", "edit");
        let terminal = failed("", "Run failed");
        let usage = failed("usage", "usage");
        Language::En.activate();
        let rows = layout(&task, View::Team);
        assert_eq!(
            rows.iter().map(|l| l.id).collect::<Vec<_>>(),
            [call, permission, terminal, usage]
        );
        assert_eq!(rows[0].summary, "1 action");
        assert!(rows[1..].iter().all(|l| l.group == 0));
        let member = layout(&task, View::Member(HOST));
        assert!(member.iter().any(|l| l.id == retry && l.run_info));
        assert!(member.iter().any(|l| l.id == terminal && l.group == 0));
    }
}
