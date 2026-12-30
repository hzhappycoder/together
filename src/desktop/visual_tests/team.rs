use super::*;
use slint::Model;
use std::cell::RefCell;
use together::{domain::*, i18n::Language, store::Store};

fn history(dir: &tempfile::TempDir) -> Task {
    Language::Zh.activate();
    let mut p = chats::chat_profile(dir);
    p.layout.hide_right = false;
    p.layout.right = 532.;
    p.current = 1;
    let store = Store::open(dir.path()).unwrap();
    for name in ["运维专家", "开发专家", "数据库专家"] {
        store
            .save_agent(
                &mut p,
                Agent {
                    name: name.into(),
                    engine: fixture(Kind::Codex),
                    ..Default::default()
                },
            )
            .unwrap();
    }
    let agents = &p.agents;
    let mut t = Task::new(1, "生产系统巡检");
    t.send_user("请检查今天的生产系统。".into()).unwrap();
    let host = t.schedule(agents)[0].ticket;
    let direct = |to, text: &str| Request::Direct {
        to,
        text: text.into(),
        quote: None,
    };
    t.activity(
        HOST,
        Activity {
            kind: ActivityKind::Summary,
            ..Activity::new(
                "思考摘要",
                "先对比昨天的记录，确认今天新增的异常。\n核实告警范围。",
                Status::Info,
            )
        },
    );
    t.handle(agents, host, direct(2, "请检查接口错误和慢查询。"))
        .unwrap();
    let ops = t.schedule(agents)[0].ticket;
    t.activity(
        2,
        Activity {
            kind: ActivityKind::Plan,
            ..Activity::new(
                "工作计划",
                "检查今日告警和日志，与昨日基线对比。",
                Status::Info,
            )
        },
    );
    t.handle(agents, ops, direct(3, "上传接口异常，帮忙核对一下。"))
        .unwrap();
    let dev = t.schedule(agents)[0].ticket;
    let read = |t: &mut Task, actor, n| {
        t.activity(
            actor,
            Activity {
                kind: ActivityKind::Read,
                ..Activity::new(
                    format!("读取 report-{n}.log"),
                    format!("结果 {n}"),
                    Status::Success,
                )
            },
        )
    };
    read(&mut t, 3, 1);
    read(&mut t, 3, 2);
    read(&mut t, 2, 3);
    read(&mut t, 3, 4);
    t.handle(
        agents,
        dev,
        Request::Create {
            title: "接口排查".into(),
            members: vec![2, 4],
        },
    )
    .unwrap();
    read(&mut t, 3, 5);
    read(&mut t, 3, 6);
    t.handle(
        agents,
        dev,
        Request::Post {
            room: 3,
            text: "请检查慢查询日志。".into(),
            mention: vec![4],
            quote: None,
        },
    )
    .unwrap();
    let db = t.schedule(agents)[0].ticket;
    for i in 7..=10 {
        read(&mut t, 4, i);
    }
    t.activity(
        4,
        Activity {
            key: "permission/1".into(),
            ..Activity::new("授权请求 · 执行查询", "查询日报", Status::Info)
        },
    );
    t.activity(
        4,
        Activity {
            kind: ActivityKind::Tool,
            ..Activity::new("查询执行计划", "没有访问权限", Status::Failed)
        },
    );
    t.handle(
        agents,
        db,
        direct(
            3,
            "已核对日志。\n检查了四个文件。\n两次超时。\n无法核对执行计划。",
        ),
    )
    .unwrap();
    for job in [dev, ops, db, host] {
        t.finish(agents, job, Ok(String::new()));
    }
    for job in t.schedule(agents) {
        t.finish(agents, job.ticket, Ok(String::new()));
    }
    t.send_user("请汇总。".into()).unwrap();
    let next = t.schedule(agents)[0].ticket;
    t.finish(
        agents,
        next,
        Ok("已核对日志，数据库执行计划仍待确认。".into()),
    );
    use chrono::TimeZone;
    let start = chrono::Local
        .with_ymd_and_hms(2026, 12, 29, 9, 2, 0)
        .unwrap()
        .timestamp_millis();
    for e in &mut t.entries {
        e.time = start + e.id as i64 * 60_000;
    }
    store.task(&t).unwrap();
    t
}

#[test]
fn team_timeline_preserves_order_filters_links_and_expansions() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let task = history(&dir);
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, dir.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    let d = ui.global::<Desk>();
    ui.show().unwrap();
    let action = |key: &str, n| d.invoke_action(key.into(), n);
    let row = |n| d.get_events().iter().find(|e| e.id == n).unwrap();
    let ids = || {
        d.get_events()
            .iter()
            .map(|r| r.id as Id)
            .collect::<Vec<_>>()
    };
    let snapshot = || serde_json::to_string(&state.borrow().runtime.chats()[&1]).unwrap();
    let before = snapshot();
    assert_eq!(d.get_active().row_count(), 0);
    assert_eq!(
        d.get_logs().iter().map(|l| l.person.id).collect::<Vec<_>>(),
        [1, 2, 3, 4]
    );
    for item in d.get_logs().iter() {
        let n = task
            .entries
            .iter()
            .filter(|e| matches!(e.body,Body::Work{agent,..} if agent==item.person.id as Id))
            .count();
        assert_eq!(item.count, format!("{n} 条记录"));
        assert_eq!(item.person.state, "本轮结束");
    }
    assert_eq!(d.get_view(), TeamView::Progress);
    frame(&ui, "team-home-zh", 1440, 860);
    click(&ui, 1118., 34.);
    assert_eq!(d.get_view(), TeamView::Members);
    frame(&ui, "team-members-zh", 1440, 860);
    click(&ui, 1120., 307.);
    assert_eq!(d.get_watching().id, 4);
    action("back", 0);
    frame(&ui, "team-members-restored", 1440, 860);
    click(&ui, 960., 34.);
    assert_eq!(d.get_view(), TeamView::Progress);
    let public = task.entries.iter().filter(|e|!matches!(&e.body,Body::Work{action,..} if matches!(action.kind,ActivityKind::TurnStart|ActivityKind::TurnComplete|ActivityKind::RunInfo))).map(|e|e.id).collect::<Vec<_>>();
    assert_eq!(ids(), public);
    let summary = d
        .get_events()
        .iter()
        .find(|r| r.label == "思考摘要")
        .unwrap();
    assert!(
        summary.narrative
            && summary.narrative_label == "思考摘要"
            && summary.body.starts_with("先对比")
            && summary.blocks.row_count() > 0
            && summary.author.id == 1
    );
    assert!(d.get_events().iter().any(|e| e.permission && !e.folded));
    assert!(d.get_events().iter().any(|e| e.bad
        && e.body == "没有访问权限"
        && e.folded
        && e.group_label == "共执行 1 次操作"));
    let dm = d
        .get_events()
        .iter()
        .find(|r| r.text.starts_with("已核对日志。"))
        .unwrap();
    assert_eq!(
        dm.direct_people.iter().map(|p| p.id).collect::<Vec<_>>(),
        [4, 3]
    );
    assert!(
        d.get_events()
            .iter()
            .any(|e| e.label.contains("接口排查") && e.author.id == 3)
    );
    let group = d
        .get_events()
        .iter()
        .find(|r| r.group_label == "已读取文件 4 次")
        .unwrap();
    assert_eq!(group.group_label, "已读取文件 4 次");
    assert_eq!(d.get_events().iter().filter(|r| r.folded).count(), 11);
    d.set_side_follow(false);
    d.set_side_pos(0.);
    frame(&ui, "team-top-zh", 1440, 860);
    // The avatar opens the sender. The rest of the header leads to the conversation.
    click(&ui, 942., 502.);
    assert_eq!((d.get_view(), d.get_watching().id), (TeamView::Member, 2));
    action("back", 0);
    frame(&ui, "team-after-avatar", 1440, 860);
    click(&ui, 1405., 502.);
    assert_eq!(d.get_view(), TeamView::Chat);
    action("back", 0);
    frame(&ui, "team-after-origin", 1440, 860);
    assert!(row(summary.id).narrative && row(summary.id).blocks.row_count() > 0);
    action("group", group.id);
    action("expand", group.id + 1);
    action("expand", dm.id);
    d.set_side_pos(-335.);
    action("origin", dm.id);
    assert_eq!(d.get_view(), TeamView::Chat);
    assert!(row(dm.id).expanded);
    action("back", 0);
    assert_eq!(d.get_side_pos(), -335.);
    assert!(row(dm.id).expanded && row(group.id).group_open && row(group.id + 1).expanded);
    action("member", 4);
    assert!(row(group.id).folded && !row(dm.id).expanded);
    action("back", 0);
    action("group", group.id);
    action("refresh-team", 0);
    assert_eq!(d.get_side_pos(), -335.);
    action("timeline-mode", 2);
    action("filter-member", 3);
    assert!(
        d.get_events()
            .iter()
            .all(|r| r.kind == "work" && r.author.id == 3 && r.folded)
    );
    assert!(!d.get_events().iter().any(|r| r.bad));
    action("filter-member", 4);
    assert!(d.get_events().iter().any(|r| r.bad && r.folded));
    assert!(row(group.id).folded);
    d.set_side_follow(false);
    d.set_side_pos(0.);
    frame(&ui, "team-work-zh", 1440, 860);
    click(&ui, 1407., 34.);
    frame(&ui, "team-filter-zh", 1440, 860);
    click(&ui, 1210., 83.);
    press(&ui, platform::Key::Escape);
    assert_eq!(d.get_team_mode(), 1);
    let expected = task
        .entries
        .iter()
        .filter(|e| e.chat().is_some() && (e.visible(3) || e.visible(4)))
        .map(|e| e.id)
        .collect::<Vec<_>>();
    assert_eq!(ids(), expected);
    assert!(!d.get_events().iter().any(|r| r.bad));
    action("language", 2);
    d.set_theme(2);
    frame(&ui, "team-messages-en", 760, 710);
    assert_eq!(d.get_heading(), "Progress");
    assert_eq!(
        saved_profile(&state.borrow().runtime).language,
        Language::En
    );
    assert_eq!(ids(), expected);
    click(&ui, 735., 34.);
    frame(&ui, "team-filter-en", 760, 710);
    click(&ui, 570., 134.);
    assert_eq!(d.get_selected_count(), 0);
    click(&ui, 565., 185.);
    assert_eq!(d.get_selected_count(), 1);
    click(&ui, 565., 225.);
    assert_eq!(d.get_selected_count(), 2);
    press(&ui, platform::Key::Escape);
    action("timeline-mode", 0);
    action("filter-member", 0);
    assert_eq!(ids(), public);
    action("team-tab", 1);
    frame(&ui, "team-home-en", 760, 560);
    action("team-tab", 0);
    assert!(row(summary.id).narrative && row(summary.id).label == "思考摘要");
    assert_eq!(row(summary.id).narrative_label, "Reasoning summary");
    action("timeline-mode", 2);
    action("filter-member", 4);
    frame(&ui, "team-work-en", 760, 710);
    action("new", 0);
    action("select", 1);
    assert_eq!(
        (d.get_view(), d.get_team_mode(), d.get_selected_count()),
        (TeamView::Progress, 2, 1)
    );
    assert!(d.get_events().iter().all(|r| r.author.id == 4));
    action("language", 1);
    assert_eq!(d.get_heading(), "进展");
    assert_eq!(snapshot(), before);
}

#[test]
fn failed_edits_stay_inside_the_action_count_until_requested() {
    use chrono::TimeZone;
    platform::set_platform(Box::new(Headless)).unwrap();
    Language::Zh.activate();
    let dir = tempfile::tempdir().unwrap();
    let mut p = chats::chat_profile(&dir);
    p.layout.hide_right = false;
    p.layout.right = 532.;
    p.current = 1;
    let mut task = Task::new(1, "云相册同步服务巡检");
    let mut failures = Vec::new();
    {
        let store = Store::open(dir.path()).unwrap();
        store
            .save_agent(
                &mut p,
                Agent {
                    name: "云相册运维专家".into(),
                    engine: fixture(Kind::Codex),
                    ..Default::default()
                },
            )
            .unwrap();
        let a = &p.agents;
        let direct = |to, s: &str| Request::Direct {
            to,
            text: s.into(),
            quote: None,
        };
        task.send_user("帮我进行今天的生产巡检。".into()).unwrap();
        let host = task.schedule(a)[0].ticket;
        task.handle(
            a,
            host,
            direct(2, "请核对今天的运行情况，并把报告存入知识库。"),
        )
        .unwrap();
        task.finish(a, host, Ok(String::new()));
        let ops = task.schedule(a)[0].ticket;
        task.activity(
            2,
            Activity {
                kind: ActivityKind::Progress,
                ..Activity::new(
                    "公开进展",
                    "我会检查各项服务，再和昨天的记录对照。",
                    Status::Info,
                )
            },
        );
        for i in 1..=61 {
            // One legacy call without a kind and one typed call, both with an ID.
            let (kind, title, detail, status) = match i {
                52 => (
                    ActivityKind::Other,
                    "edit",
                    "未找到要替换的段落。",
                    Status::Failed,
                ),
                53 => (
                    ActivityKind::Edit,
                    "edit",
                    "文件已更新，请重新读取。",
                    Status::Failed,
                ),
                61 => (
                    ActivityKind::Edit,
                    "保存报告",
                    "巡检报告.md",
                    Status::Success,
                ),
                _ => (ActivityKind::Read, "读取记录", "巡检记录", Status::Success),
            };
            let id = task.activity(
                2,
                Activity {
                    kind,
                    key: format!("call-{i}"),
                    ..Activity::new(title, detail, status.clone())
                },
            );
            if status == Status::Failed {
                failures.push(id as i32);
            }
        }
        task.handle(a, ops, direct(HOST, "巡检已完成，报告已存入知识库。"))
            .unwrap();
        task.finish(a, ops, Ok("已向管家汇报巡检结果。".into()));
        let host = task.schedule(a)[0].ticket;
        task.finish(a, host, Ok("今日巡检已完成，报告已存入知识库。".into()));
        let start = chrono::Local
            .with_ymd_and_hms(2026, 12, 29, 12, 15, 0)
            .unwrap()
            .timestamp_millis();
        for e in &mut task.entries {
            e.time = start + e.id as i64 * 20_000;
        }
        store.task(&task).unwrap();
    }
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, dir.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    let d = ui.global::<Desk>();
    ui.show().unwrap();
    d.set_theme(2);
    let action = |key: &str, n| d.invoke_action(key.into(), n);
    let group = || {
        d.get_events()
            .iter()
            .find(|e| !e.group_label.is_empty())
            .unwrap()
    };
    let failed = || {
        d.get_events()
            .iter()
            .filter(|e| e.bad && !e.folded)
            .map(|e| e.id)
            .collect::<Vec<_>>()
    };
    let output_id = d
        .get_events()
        .iter()
        .find(|e| e.label == "本轮输出")
        .unwrap()
        .id;
    let output = || d.get_events().iter().find(|e| e.id == output_id).unwrap();
    let check_default = || {
        assert_eq!(d.get_failure(), 0);
        assert!(d.get_status().is_empty() && failed().is_empty());
        assert_eq!(group().group_label, "共执行 61 次操作");
        assert_eq!(d.get_events().iter().filter(|e| e.folded).count(), 61);
        assert_eq!(output().label, "本轮输出");
        assert!(output().has_detail && !output().bad && output().status.is_empty());
    };
    frame(&ui, "action-summary-zh", 1360, 820);
    check_default();
    action("group", group().id);
    assert_eq!(failed(), failures);
    assert_eq!(d.get_events().iter().filter(|e| e.success).count(), 59);
    action("group", group().id);
    click(&ui, 1327., 34.);
    frame(&ui, "action-filter-zh", 1360, 820);
    click(&ui, 1290., 83.);
    press(&ui, platform::Key::Escape);
    hover(&ui, 650., 200.);
    assert_eq!(d.get_team_mode(), 3);
    assert_eq!(failed(), failures);
    assert_eq!(d.get_events().row_count(), 2);
    assert!(
        d.get_events()
            .iter()
            .all(|e| !e.grouped && e.status == "失败")
    );
    frame(&ui, "failed-actions-zh", 1360, 820);
    action("expand", failures[1]);
    assert!(
        d.get_events()
            .row_data(1)
            .unwrap()
            .blocks
            .iter()
            .any(|b| b.text.contains("文件已更新"))
    );
    action("filter-member", 1);
    assert_eq!(d.get_events().row_count(), 0);
    action("filter-member", 2);
    assert_eq!(failed(), failures);
    action("language", 2);
    assert_eq!(d.get_team_mode(), 3);
    assert!(
        d.get_events()
            .iter()
            .all(|e| e.status == "Failed" && e.label == "edit")
    );
    frame(&ui, "failed-actions-en", 760, 710);
    action("clear-filters", 0);
    assert_eq!(group().group_label, "61 actions");
    assert!(failed().is_empty());
    assert_eq!(output().label, "Turn output");
    action("expand", output().id);
    assert!(
        output()
            .blocks
            .iter()
            .any(|b| b.text == "已向管家汇报巡检结果。")
    );
    frame(&ui, "turn-output-en", 760, 710);
    action("language", 1);
    check_default();
}

#[test]
fn team_timeline_follows_a_live_tool_and_keeps_it_on_stop() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut p = chats::chat_profile(&dir);
    p.layout.hide_right = false;
    p.agents[0].engine = fixture(Kind::OpenCode);
    Store::open(dir.path()).unwrap().profile(&p).unwrap();
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, dir.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    let d = ui.global::<Desk>();
    ui.show().unwrap();
    until(|| !d.get_scanning());
    d.set_draft("script_with_ack".into());
    d.invoke_action("send".into(), 0);
    assert_eq!(d.get_view(), TeamView::Progress);
    d.invoke_action("timeline-mode".into(), 2);
    d.set_side_follow(false);
    until(|| {
        d.get_events()
            .iter()
            .any(|r| r.running && r.label == "工具调用")
    });
    let log = || d.get_logs().row_data(0).unwrap();
    assert!(log().running && log().person.state.starts_with("execute demo.py"));
    let tool = d.get_events().iter().find(|r| r.running).unwrap();
    assert!(!tool.folded && tool.author.id == 1 && !d.get_side_follow());
    d.invoke_action("expand".into(), tool.id);
    let open = d.get_events().iter().find(|r| r.id == tool.id).unwrap();
    assert!(
        open.blocks
            .row_data(0)
            .unwrap()
            .text
            .starts_with("execute demo.py")
    );
    d.invoke_action("stop".into(), 0);
    until(|| !d.get_busy());
    let row = d.get_events().iter().find(|r| r.id == tool.id).unwrap();
    assert!(row.expanded && row.bad && !row.running);
    assert!(!log().running && log().person.bad);
    assert!(!d.get_side_follow());
}

#[test]
fn progress_pairs_public_updates_with_their_tools_and_keeps_raw_records_searchable() {
    use ActivityKind::*;
    use chrono::TimeZone;
    platform::set_platform(Box::new(Headless)).unwrap();
    Language::Zh.activate();
    let dir = tempfile::tempdir().unwrap();
    let mut p = chats::chat_profile(&dir);
    p.layout.hide_right = false;
    p.layout.right = 532.;
    p.current = 1;
    let mut t = Task::new(1, "云相册上传服务巡检");
    let (read, command, model_id);
    {
        let store = Store::open(dir.path()).unwrap();
        store
            .save_agent(
                &mut p,
                Agent {
                    name: "云相册运维专家".into(),
                    engine: fixture(Kind::Codex),
                    ..Default::default()
                },
            )
            .unwrap();
        let agents = &p.agents;
        let direct = |to, text: &str| Request::Direct {
            to,
            text: text.into(),
            quote: None,
        };
        t.send_user("请进行今日的云相册上传服务巡检。".into())
            .unwrap();
        let host = t.schedule(agents)[0].ticket;
        t.handle(
            agents,
            host,
            direct(2, "请检查今天的生产系统，告诉我哪些异常需要跟进。"),
        )
        .unwrap();
        t.finish(agents, host, Ok(String::new()));
        let ops = t.schedule(agents)[0].ticket;
        let mut add = |kind, title: &str, detail: &str, status| {
            t.activity(
                2,
                Activity {
                    kind,
                    ..Activity::new(title, detail, status)
                },
            ) as i32
        };
        model_id = add(RunInfo, "模型 · example-model", "", Status::Info);
        add(RunInfo, "工作指令", "请检查最新的巡检记录。", Status::Info);
        add(
            Progress,
            "公开进展",
            "我先看看今天的上传服务有没有异常。",
            Status::Info,
        );
        read = add(Read, "读取巡检清单", "巡检/日常检查项.md", Status::Success);
        add(Read, "读取请求统计", "巡检/requests.json", Status::Success);
        command = add(
            Command,
            "统计失败请求",
            "jq '{total, failed: (.errors | add)}' 巡检/requests.json\n{\"total\":8000,\"failed\":20}",
            Status::Success,
        );
        add(
            Progress,
            "公开进展",
            "8,000 次请求中有 20 次失败。我再查查它们是不是出于同一个原因。",
            Status::Info,
        );
        add(
            Search,
            "查找系统内部错误",
            "HTTP 500 · 18 条记录",
            Status::Success,
        );
        add(
            Search,
            "查找网关错误",
            "HTTP 502 · 2 条记录",
            Status::Success,
        );
        add(
            Progress,
            "公开进展",
            "无法查看上传日志，还不能确认哪些用户受到了影响。",
            Status::Info,
        );
        add(RunInfo, "本轮 12460 Token", "", Status::Info);
        t.handle(
            agents,
            ops,
            direct(
                HOST,
                "巡检报告已存入知识库。上传团队还需核实这 20 次失败的原因。",
            ),
        )
        .unwrap();
        t.finish(agents, ops, Ok(String::new()));
        let host = t.schedule(agents)[0].ticket;
        t.finish(
            agents,
            host,
            Ok(concat!(
                "巡检已完成，报告已存入知识库。\n\n",
                "## 需要跟进的异常\n\n",
                "上传服务今天收到 8,000 次请求，其中 20 次失败，失败率为 0.25%。\n\n",
                "- 18 次是服务内部错误，建议上传团队核对应用日志。\n",
                "- 2 次是网关错误，建议检查当时的下游服务响应。\n\n",
                "本次巡检未能查看上传日志，暂时无法确认受影响的用户数量。"
            )
            .into()),
        );
        let start = chrono::Local
            .with_ymd_and_hms(2026, 12, 29, 9, 23, 0)
            .unwrap()
            .timestamp_millis();
        for e in &mut t.entries {
            e.time = start + e.id as i64 * 60_000;
        }
        store.task(&t).unwrap();
    }
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, dir.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    let d = ui.global::<Desk>();
    ui.show().unwrap();
    d.set_theme(2);
    d.set_side_follow(false);
    d.set_side_pos(0.);
    let action = |key: &str, n| d.invoke_action(key.into(), n);
    let row = |n| d.get_events().iter().find(|r| r.id == n).unwrap();
    let frame = |name| frame(&ui, name, 1440, 900);
    frame("progress-zh");
    assert_eq!(d.get_view(), TeamView::Progress);
    assert!(
        !d.get_events()
            .iter()
            .any(|r| r.id == model_id || r.run_info)
    );
    assert_eq!(d.get_events().iter().filter(|r| r.byline).count(), 1);
    assert_eq!(d.get_events().iter().filter(|r| r.narrative).count(), 3);
    assert_eq!(row(read).group_label, "已读取文件 2 次 · 已运行 1 条命令");
    assert!(row(command).folded);
    click(&ui, 1100., 390.);
    assert!(!row(command).folded && row(command).blocks.row_count() == 0);
    ui.window().take_snapshot().unwrap();
    click(&ui, 1090., 486.);
    hover(&ui, 800., 330.);
    frame("progress-operations-zh");
    assert!(row(command).blocks.iter().any(|b| b.text.contains("jq ")));
    action("team-tab", 1);
    frame("progress-chats-zh");
    assert_eq!(d.get_rooms().row_count(), 1);
    click(&ui, 1100., 110.);
    frame("progress-room-zh");
    assert_eq!(d.get_heading(), "管家与云相册运维专家");
    assert_eq!(d.get_back_label(), "返回会话列表");
    click(&ui, 936., 96.);
    assert_eq!(d.get_view(), TeamView::Chats);
    action("team-tab", 2);
    frame("progress-members-zh");
    click(&ui, 1100., 176.);
    hover(&ui, 800., 330.);
    frame("progress-member-zh");
    assert!(row(model_id).folded && row(model_id).run_info);
    assert!(!row(command).expanded && row(command).folded);
    action("team-tab", 0);
    assert!(row(command).expanded && !row(command).folded);
    action("team-search", 0);
    d.set_query("example-model".into());
    d.invoke_change("query".into());
    until(|| !d.get_search_pending());
    assert_eq!(d.get_search_results().row_count(), 1);
    action("open-result", 0);
    assert_eq!(d.get_watching().id, 2);
    assert!(row(model_id).expanded && !row(model_id).folded);
    frame("progress-run-zh");
    action("back", 0);
    assert!(d.get_searching() && d.get_query() == "example-model");
    frame("progress-search-restored");
    press(&ui, platform::Key::Escape);
    assert!(!d.get_searching());
    assert_eq!(d.get_view(), TeamView::Progress);
    assert!(row(command).expanded && !row(command).folded);
    action("language", 2);
    d.set_theme(1);
    frame("progress-operations-en");
    assert_eq!(
        saved_profile(&state.borrow().runtime).language,
        Language::En
    );
    assert_eq!(row(read).group_label, "2 file reads · 1 command");
    assert!(row(command).expanded && row(command).label == "统计失败请求");
}

#[test]
fn opening_a_search_hit_on_a_later_page_restores_the_hit_and_the_member_log() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut p = chats::chat_profile(&dir);
    p.current = 1;
    p.layout.hide_right = false;
    let mut t = Task::new(1, "检查日报");
    t.send_user("检查日报".into()).unwrap();
    let ticket = t.schedule(&p.agents)[0].ticket;
    for n in 0..80 {
        t.activity(
            HOST,
            Activity {
                kind: ActivityKind::Read,
                ..Activity::new(format!("日报 {n}"), format!("第 {n} 项"), Status::Success)
            },
        );
    }
    t.finish(&p.agents, ticket, Ok("检查完成".into()));
    {
        let store = Store::open(dir.path()).unwrap();
        store.profile(&p).unwrap();
        store.task(&t).unwrap();
    }
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, dir.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    let d = ui.global::<Desk>();
    ui.show().unwrap();
    let action = |key: &str, n| d.invoke_action(key.into(), n);
    action("team-tab", 2);
    action("member", 1);
    frame(&ui, "progress-search-before", 900, 650);
    let original = (d.get_side_pos(), d.get_side_follow());
    action("team-search", 0);
    d.set_query("日报".into());
    d.invoke_change("query".into());
    until(|| !d.get_search_pending());
    frame(&ui, "progress-search-first-page", 900, 650);
    for _ in 0..69 {
        press(&ui, platform::Key::DownArrow);
    }
    let id = d.get_search_results().row_data(69).unwrap().message;
    let row = || d.get_events().iter().find(|e| e.id == id).unwrap();
    assert!(row().folded);
    press(&ui, platform::Key::Return);
    assert!(row().expanded && !row().folded);
    assert_eq!(d.get_back_label(), "返回搜索结果");
    frame(&ui, "progress-search-hit", 900, 650);
    action("back", 0);
    assert_eq!(d.get_view(), TeamView::Member);
    assert!(d.get_searching() && d.get_query() == "日报");
    assert_eq!(d.get_search_selection(), 69);
    assert_eq!(d.get_search_results().row_data(69).unwrap().message, id);
    assert_eq!((d.get_side_pos(), d.get_side_follow()), original);
    assert!(row().folded && !row().expanded);
    frame(&ui, "progress-search-later-page", 900, 650);
    press(&ui, platform::Key::Return);
    assert!(row().expanded && !row().folded && !d.get_searching());
    action("return", 0);
    assert!(row().folded && !row().expanded);
    assert_eq!(d.get_back_label(), "返回成员列表");
    action("back", 0);
    assert_eq!(d.get_view(), TeamView::Members);
}

#[test]
fn progress_shows_the_active_peer_between_tools_without_adding_history() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut p = chats::chat_profile(&dir);
    p.layout.hide_right = false;
    p.layout.right = 532.;
    Store::open(dir.path())
        .unwrap()
        .save_agent(
            &mut p,
            Agent {
                name: "运维专家".into(),
                engine: fixture(Kind::OpenCode),
                ..Default::default()
            },
        )
        .unwrap();
    let advance = |name| std::fs::write(p.agents[1].cwd.join(name), "").unwrap();
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, dir.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    let d = ui.global::<Desk>();
    ui.show().unwrap();
    until(|| !d.get_scanning());
    let action = |name: &str, id| d.invoke_action(name.into(), id);
    let live = || {
        d.get_live_indices()
            .iter()
            .map(|i| d.get_active().row_data(i as usize).unwrap())
            .collect::<Vec<_>>()
    };
    d.set_draft("请进行今日的系统巡检".into());
    action("send", 0);
    until(|| {
        d.get_active().row_count() == 1
            && d.get_events()
                .iter()
                .any(|r| r.group_label == "已运行 3 条命令")
    });
    let group = d.get_events().iter().find(|r| r.grouped).unwrap();
    assert_eq!(live()[0].id, 2);
    assert_eq!(live()[0].state, "工作中");
    let count = d.get_events().row_count();
    action("group", group.id);
    advance("begin-thinking");
    until(|| live().iter().any(|p| p.state == "正在思考"));
    assert_eq!(d.get_events().row_count(), count);
    assert!(d.get_events().iter().any(|r| r.group_open));
    frame(&ui, "live-thinking-zh", 1440, 760);
    action("timeline-mode", 1);
    assert!(live().is_empty());
    action("timeline-mode", 3);
    assert!(live().is_empty());
    action("timeline-mode", 2);
    action("filter-member", 1);
    assert!(live().is_empty());
    action("filter-member", 2);
    assert_eq!(live().len(), 1);
    action("filter-member", 0);
    action("timeline-mode", 0);
    action("language", 2);
    assert_eq!(live()[0].state, "Thinking");
    frame(&ui, "live-thinking-en", 760, 620);
    action("member", 2);
    assert_eq!(d.get_subtitle(), "Thinking");
    assert!(live().is_empty());
    action("back", 0);
    action("language", 1);
    advance("begin-command");
    until(|| {
        d.get_events()
            .iter()
            .any(|r| r.running && r.status == "正在执行")
    });
    assert!(live().is_empty());
    assert!(d.get_active().row_data(0).unwrap().executing);
    assert!(
        d.get_events()
            .iter()
            .any(|r| r.running && r.label == "cat reports/alerts.log")
    );
    frame(&ui, "live-command-zh", 1440, 760);
    advance("end-command");
    until(|| live().iter().any(|p| p.state == "正在生成文字"));
    let progress = || d.get_events().iter().find(|r| r.narrative).unwrap();
    assert_eq!(progress().narrative_label, "公开进展");
    assert!(progress().body.starts_with("今天有两条告警"));
    assert_eq!(d.get_messages().row_count(), 1);
    frame(&ui, "live-update-zh", 1440, 760);
    action("language", 2);
    assert_eq!(progress().narrative_label, "Progress update");
    assert_eq!(live()[0].state, "Generating text");
    frame(&ui, "live-update-en", 760, 620);
    advance("finish-live");
    until(|| !d.get_busy());
    assert!(live().is_empty());
    assert_eq!(
        saved_profile(&state.borrow().runtime).language,
        Language::En
    );
    let snapshot = serde_json::to_string(&state.borrow().runtime.chats()[&1]).unwrap();
    assert!(!snapshot.contains("PRIVATE"));
    assert_eq!(d.get_messages().row_count(), 2);
}
