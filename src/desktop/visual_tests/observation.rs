use super::*;

#[test]
fn observe_and_follow() {
    use slint::Model;
    use std::cell::RefCell;
    use together::{
        domain::*,
        store::{Profile, Store},
    };
    platform::set_platform(Box::new(Headless)).unwrap();
    let temp = tempfile::tempdir().unwrap();
    {
        let store = Store::open(temp.path()).unwrap();
        let mut p = Profile {
            current: 1,
            ..Default::default()
        };
        for (name, intro) in [
            (
                "管家",
                "接收你的要求，按需与伙伴核实信息，最后把结果和依据交给你。",
            ),
            (
                "云相册需求",
                "对照业务文档，梳理不同入口的规则，找出需要确认的分歧。",
            ),
            (
                "云相册开发",
                "沿调用路径检查代码，说明状态判断、实现位置和影响范围。",
            ),
            (
                "云相册测试",
                "根据业务场景准备测试数据，复现边界问题并记录结果。",
            ),
            (
                "代码评审",
                "独立检查改动，重点关注回归风险和遗漏的异常分支。",
            ),
            (
                "教学助手",
                "整理课程资料，按已有教案模板准备课堂例题和课后练习。",
            ),
        ] {
            store
                .save_agent(
                    &mut p,
                    Agent {
                        name: name.into(),
                        engine: Engine {
                            kind: Kind::Codex,
                            path: test_engine(),
                        },
                        intro: intro.into(),
                        ..Default::default()
                    },
                )
                .unwrap();
        }
        let a = &p.agents;
        let mut t = Task::new(1, "云相册批量上传分析");
        t.send_user(
            "帮我查一下，部分照片上传成功后还能不能取消？先说清楚原因，暂时不要改代码。".into(),
        )
        .unwrap();
        let host = t.schedule(a)[0].ticket;
        t.handle(
            a,
            host,
            Request::Direct {
                to: 2,
                text: "请查阅示例文档，先确定业务入口。".into(),
                quote: None,
            },
        )
        .unwrap();
        let req = t.schedule(a)[0].ticket;
        t.handle(
            a,
            req,
            Request::Create {
                title: "上传规则讨论".into(),
                members: vec![3, 4],
            },
        )
        .unwrap();
        t.handle(
            a,
            req,
            Request::Post {
                room: 2,
                text: "先确认入口。用户可能要取消单张上传，也可能想取消整个批次。".into(),
                mention: vec![],
                quote: None,
            },
        )
        .unwrap();
        let members = t.schedule(a);
        let dev = members[0].ticket;
        let qa = members[1].ticket;
        let m = t
            .handle(
                a,
                dev,
                Request::Post {
                    room: 2,
                    text: "我找到了两个入口，判断条件不同。".into(),
                    mention: vec![],
                    quote: None,
                },
            )
            .unwrap();
        for i in 1..=20 {
            t.activity(
                3,
                Activity {
                    kind: Default::default(),
                    key: i.to_string(),
                    title: format!("读取 rules-{i}.md"),
                    detail: format!("第 {i} 个文件的返回值"),
                    status: if i == 19 {
                        Status::Failed
                    } else {
                        Status::Success
                    },
                },
            );
        }
        t.handle(
            a,
            qa,
            Request::Post {
                room: 2,
                text: "能帮忙核对移动端吗？".into(),
                mention: vec![3],
                quote: Some(m["message"].as_u64().unwrap() as usize),
            },
        )
        .unwrap();
        t.handle(
            a,
            dev,
            Request::Direct {
                to: 4,
                text: "能提供一下移动端入口吗？".into(),
                quote: None,
            },
        )
        .unwrap();
        t.handle(
            a,
            qa,
            Request::Post {
                room: 2,
                text: "移动端的入口也需要核对。".into(),
                mention: vec![],
                quote: None,
            },
        )
        .unwrap();
        for actor in [req, dev, qa] {
            t.finish(a, actor, Ok(String::new()));
        }
        for j in t.schedule(a) {
            t.finish(a, j.ticket, Ok(String::new()));
        }
        t.finish(a, host,Ok("我找到了两个可能的入口，想先和你确认一下。\n\n- 取消单张上传\n- 取消整个批次\n\n你想查的是哪一个？".into()));
        t.send_user("取消整个批次，只看部分照片上传成功的情况。".into())
            .unwrap();
        let host = t.schedule(a)[0].ticket;
        t.finish(a, host,Ok("## 核对范围\n\n| 入口 | 状态 | 结果 | 证据 |\n|---|---|---|---|\n|整批上传|部分照片上传成功|待核实|示例文档|\n\n```rust\nlet status = check_upload_status(sample.album_id, sample.photo_id, sample.batch_reference);\n```".into()));
        store.task(&t).unwrap();
    }
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::new(&ui, temp.path()).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    ui.show().unwrap();
    let d = ui.global::<Desk>();
    let before = serde_json::to_string(state.borrow().runtime.chats()).unwrap();
    frame(&ui, "workbench", 1440, 900);
    assert_eq!(d.get_view(), TeamView::Progress);
    click(&ui, 1155., 34.);
    assert_eq!(d.get_view(), TeamView::Chats);
    frame(&ui, "team-chat-list", 1440, 900);
    let group = d.get_rooms().row_data(0).unwrap();
    assert!(group.group && group.title == "上传规则讨论");
    assert!(group.preview.starts_with("云相册测试"));
    d.set_rooms(Default::default());
    d.set_logs(Default::default());
    click(&ui, 1371., 34.);
    assert_eq!(d.get_rooms().row_data(0).unwrap().preview, group.preview);
    assert!(d.get_logs().row_count() == 4 && d.get_roster().row_count() == 0);
    d.invoke_action("team-search".into(), 0);
    d.set_query("第 19 个文件".into());
    d.invoke_change("query".into());
    until(|| !d.get_search_pending());
    assert_eq!(d.get_search_results().row_count(), 1);
    let hit = d.get_search_results().row_data(0).unwrap();
    assert!(hit.title.contains("云相册开发"));
    d.invoke_action("open-result".into(), 0);
    assert_eq!(d.get_watching().id, 3);
    let record = d
        .get_events()
        .iter()
        .find(|row| row.id == hit.message)
        .unwrap();
    assert!(record.bad && record.expanded && !record.folded);
    d.invoke_action("expand".into(), hit.message);
    let group = d.get_events().iter().find(|row| row.group_open).unwrap();
    d.invoke_action("group".into(), group.id);
    d.invoke_action("back".into(), 0);
    assert_eq!(d.get_query(), "第 19 个文件");
    assert!(d.get_searching());
    d.invoke_action("dismiss-search".into(), 0);
    frame(&ui, "review-return", 1440, 900);
    d.invoke_action("search".into(), 0);
    d.set_query("移动端的入口".into());
    d.invoke_change("query".into());
    until(|| !d.get_search_pending());
    assert_eq!(d.get_search_results().row_count(), 0);
    d.invoke_action("dismiss-search".into(), 0);
    d.invoke_action("team-search".into(), 0);
    d.set_query("移动端的入口".into());
    d.invoke_change("query".into());
    until(|| !d.get_search_pending());
    let group_hit = d.get_search_results().row_data(0).unwrap();
    assert!(group_hit.title.contains("云相册测试") && group_hit.title.contains("上传规则讨论"));
    frame(&ui, "review-group-search", 1440, 900);
    d.invoke_action("open-result".into(), 0);
    assert_eq!(d.get_view(), TeamView::Chat);
    assert_eq!(d.get_jump(), group_hit.message);
    d.invoke_action("back".into(), 0);
    assert_eq!(d.get_view(), TeamView::Chats);
    assert_eq!(d.get_query(), "移动端的入口");
    d.invoke_action("dismiss-search".into(), 0);
    frame(&ui, "review-chats", 1440, 900);
    click(&ui, 1170., 104.);
    assert_eq!(d.get_view(), TeamView::Chat);
    frame(&ui, "group", 1440, 900);
    assert!(!d.get_can_expand_all() && !d.get_can_collapse_all());
    let quote = d.get_events().iter().find(|e| e.quote > 0).unwrap().quote;
    d.invoke_action("quote".into(), quote);
    // A fast renderer can finish all snapshots before the reader's locate timer.
    ui.window().take_snapshot().unwrap();
    until(|| d.get_jump() == 0);
    frame(&ui, "quote", 1440, 900);
    assert!(d.get_can_return());
    assert_eq!(d.get_highlighted(), quote);
    d.invoke_action("return".into(), 0);
    d.invoke_action("member".into(), 3);
    assert_eq!(d.get_view(), TeamView::Member);
    assert_eq!(
        d.get_events()
            .iter()
            .filter(|e| e.label.starts_with("读取"))
            .count(),
        20
    );
    let group = d
        .get_events()
        .iter()
        .find(|e| !e.group_label.is_empty())
        .unwrap();
    assert!(group.folded && group.group_label.contains("20"));
    assert!(d.get_events().iter().any(|e| e.bad && e.folded));
    frame(&ui, "timeline-folded", 1440, 900);
    let original = (d.get_side_pos(), d.get_side_follow());
    d.invoke_action("team-search".into(), 0);
    d.set_query("第 19 个文件".into());
    d.invoke_change("query".into());
    until(|| !d.get_search_pending());
    d.invoke_action("open-result".into(), 0);
    assert!(d.get_can_return());
    assert!(
        d.get_events()
            .iter()
            .any(|e| e.id == hit.message && e.expanded && !e.folded)
    );
    d.invoke_action("return".into(), 0);
    assert!(
        d.get_events()
            .iter()
            .any(|e| e.id == hit.message && !e.expanded && e.folded)
    );
    assert_eq!((d.get_side_pos(), d.get_side_follow()), original);
    d.invoke_action("group".into(), group.id);
    assert!(
        d.get_events()
            .iter()
            .any(|e| e.bad && !e.folded && e.id == hit.message)
    );
    assert!(
        !d.get_events()
            .iter()
            .find(|e| e.id == group.id)
            .unwrap()
            .folded
    );
    frame(&ui, "timeline", 1440, 900);
    ui.window()
        .dispatch_event(platform::WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(1234., 540.),
            delta_x: 0.,
            delta_y: 300.,
        });
    platform::update_timers_and_animations();
    assert!(!d.get_side_follow());
    let pos = d.get_side_pos();
    let item = d
        .get_events()
        .iter()
        .find(|e| e.label.starts_with("读取 rules-11."))
        .unwrap();
    d.invoke_action("expand".into(), item.id);
    let private = d.get_events().iter().find(|e| e.room == 3).unwrap();
    d.invoke_action("origin".into(), private.id);
    ui.window().take_snapshot().unwrap();
    until(|| d.get_jump() == 0);
    frame(&ui, "private", 1440, 900);
    assert_eq!(d.get_view(), TeamView::Chat);
    assert_eq!(d.get_highlighted(), private.id);
    d.invoke_action("back".into(), 0);
    assert_eq!(d.get_side_pos(), pos);
    assert!(
        d.get_events()
            .iter()
            .find(|e| e.id == item.id)
            .unwrap()
            .expanded
    );
    d.invoke_action("new".into(), 0);
    d.invoke_action("select".into(), 1);
    assert_eq!(d.get_view(), TeamView::Member);
    assert_eq!(d.get_side_pos(), pos);
    d.invoke_action("back".into(), 0);
    assert_eq!(d.get_view(), TeamView::Chat);
    d.invoke_action("back".into(), 0);
    assert_eq!(d.get_view(), TeamView::Chats);
    assert_eq!(
        serde_json::to_string(state.borrow().runtime.chats()).unwrap(),
        before
    );
    d.set_theme(2);
    d.invoke_action("page".into(), 1);
    frame(&ui, "cards", 1440, 900);
    d.invoke_action("page".into(), 2);
    frame(&ui, "settings", 820, 570);
}

#[test]
fn direct_chat_previews_follow_the_last_sender_and_keep_one_room() {
    use slint::Model;
    use std::cell::RefCell;
    use together::{domain::*, i18n::Language, store::Store};
    platform::set_platform(Box::new(Headless)).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let mut profile = super::chats::chat_profile(&temp);
    profile.current = 1;
    profile.layout.hide_right = false;
    profile.layout.right = 698.;
    let mut task = Task::new(1, "请进行今日的云相册上传服务巡检");
    {
        let store = Store::open(temp.path()).unwrap();
        for name in ["云相册运维专家", "Production Database Reviewer"] {
            store
                .save_agent(
                    &mut profile,
                    Agent {
                        name: name.into(),
                        engine: fixture(Kind::Codex),
                        ..Default::default()
                    },
                )
                .unwrap();
        }
        let agents = &profile.agents;
        task.send_user(task.title.clone()).unwrap();
        let host = task.schedule(agents)[0].ticket;
        let send = |to, text: &str| Request::Direct {
            to,
            text: text.into(),
            quote: None,
        };
        task.handle(agents, host, send(2, "请核对昨日的数据库巡检记录。"))
            .unwrap();
        let ops = task.schedule(agents)[0].ticket;
        task.handle(agents, ops, send(3, "昨日备份是否完成？"))
            .unwrap();
        let db = task.schedule(agents)[0].ticket;
        task.handle(agents, db, send(2, "昨日备份已完成，校验通过。"))
            .unwrap();
        task.handle(
            agents,
            host,
            send(2, "你好，请协助进行今日的云相册上传服务巡检。"),
        )
        .unwrap();
        for ticket in [db, ops] {
            task.finish(agents, ticket, Ok(String::new()));
        }
        for job in task.schedule(agents) {
            task.finish(agents, job.ticket, Ok(String::new()));
        }
        task.finish(agents, host, Ok("已核对昨日备份，校验通过。".into()));
        store.task(&task).unwrap();
    }
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, temp.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    ui.show().unwrap();
    let d = ui.global::<Desk>();
    d.invoke_action("team-tab".into(), 1);
    frame(&ui, "direct-zh", 1440, 780);
    let rooms = d.get_rooms();
    assert_eq!(rooms.row_count(), 2);
    let first = rooms.row_data(0).unwrap();
    assert_eq!(first.title, "管家 发给 云相册运维专家 的私聊消息");
    assert!(first.preview.starts_with("你好"));
    let reply = rooms.row_data(1).unwrap();
    assert_eq!(
        reply.people.iter().map(|p| p.id).collect::<Vec<_>>(),
        [3, 2]
    );
    assert_eq!(reply.preview, "昨日备份已完成，校验通过。");
    d.invoke_action("language".into(), 2);
    d.set_theme(2);
    frame(&ui, "direct-narrow-en", 760, 610);
    assert_eq!(
        saved_profile(&state.borrow().runtime).language,
        Language::En
    );
    assert_eq!(
        d.get_rooms().row_data(1).unwrap().title,
        "Direct message from Production Database Reviewer to 云相册运维专家"
    );
    click(&ui, 538., 181.);
    assert_eq!(d.get_view(), TeamView::Chat);
    assert_eq!(
        d.get_heading(),
        "云相册运维专家 and Production Database Reviewer"
    );
    assert_eq!(d.get_back_label(), "Back to chats");
    assert_eq!(
        d.get_events()
            .iter()
            .map(|e| e.author.id)
            .collect::<Vec<_>>(),
        [2, 3]
    );
    frame(&ui, "direct-detail-en", 760, 610);
}

#[test]
fn script_titles_keep_one_row_and_open_the_original_command() {
    use slint::Model;
    use std::cell::RefCell;
    use together::{
        domain::{Activity, HOST, Status, Task},
        i18n::Language,
        store::Store,
    };
    platform::set_platform(Box::new(Headless)).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let script = format!(
        "execute python - <<'PY'\r\n{}print('last line')\nPY",
        "    print('测试，用于核对工作记录的换行与缩进')\n".repeat(73)
    );
    let short = "run\n第二行";
    let mut task = Task::new(1, "检查运行情况");
    let mut profile = super::chats::chat_profile(&temp);
    profile.current = 1;
    profile.layout.hide_right = false;
    task.send_user("检查运行情况".into()).unwrap();
    let ticket = task.schedule(&profile.agents)[0].ticket;
    task.finish(
        &profile.agents,
        ticket,
        Ok("| File | Result |\n|---|---|\n| example | OK |".into()),
    );
    let short_id = task.activity(HOST, Activity::new(short, "", Status::Success)) as i32;
    task.activity(
        HOST,
        Activity::new("read\tfile\u{2028}test\u{2029}ok", "", Status::Success),
    );
    let long_id = task.activity(HOST, Activity::new(&script, "done", Status::Success)) as i32;
    {
        let store = Store::open(temp.path()).unwrap();
        store.profile(&profile).unwrap();
        store.task(&task).unwrap();
    }
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, temp.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    let d = ui.global::<Desk>();
    ui.show().unwrap();
    d.invoke_action("member".into(), HOST as i32);
    let row = |id| d.get_events().iter().find(|e| e.id == id).unwrap();
    assert!(row(short_id).folded);
    d.invoke_action("group".into(), short_id);
    assert!(!row(short_id).folded && !row(long_id).folded);
    for (lang, width, status) in [("zh", 1440, "成功"), ("en", 760, "Success")] {
        if lang == "en" {
            d.invoke_action("language".into(), 2);
        }
        assert!(row(long_id).label.starts_with("execute python"));
        assert!(row(long_id).label.ends_with('…'));
        assert_eq!(row(long_id).status, status);
        for e in d.get_events().iter().filter(|e| e.id >= short_id) {
            assert!(e.label.chars().count() <= 101);
            assert!(!e.label.contains(['\n', '\r', '\t', '\u{2028}', '\u{2029}']));
            assert!(e.has_detail && !e.expanded && e.blocks.row_count() == 0);
        }
        frame(&ui, &format!("script-rows-{lang}"), width, 600);
        d.invoke_action("expand".into(), short_id);
        assert_eq!(row(short_id).blocks.row_data(0).unwrap().text, short);
        frame(&ui, &format!("script-detail-{lang}"), width, 600);
        d.invoke_action("expand".into(), short_id);
    }
    assert_eq!(
        saved_profile(&state.borrow().runtime).language,
        Language::En
    );
    d.invoke_action("team-search".into(), 0);
    d.set_query("last line".into());
    d.invoke_change("query".into());
    until(|| !d.get_search_pending());
    assert_eq!(d.get_search_results().row_count(), 1);
    d.invoke_action("open-result".into(), 0);
    assert_eq!(
        row(long_id).blocks.row_data(0).unwrap().text.as_str(),
        format!("{script}\ndone")
    );
}

#[test]
fn live_script_preview_matches_the_running_row_until_stopped() {
    use slint::Model;
    use std::cell::RefCell;
    use together::{domain::Kind, store::Store};
    platform::set_platform(Box::new(Headless)).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let mut profile = super::chats::chat_profile(&temp);
    profile.agents[0].engine = fixture(Kind::OpenCode);
    profile.layout.hide_right = false;
    Store::open(temp.path()).unwrap().profile(&profile).unwrap();
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, temp.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    let d = ui.global::<Desk>();
    ui.show().unwrap();
    until(|| !d.get_scanning());
    d.set_draft("script_with_ack".into());
    d.invoke_action("send".into(), 0);
    until(|| {
        d.get_active()
            .iter()
            .any(|p| p.state.starts_with("execute demo.py"))
    });
    let label = d.get_logs().row_data(0).unwrap().person.state;
    assert!(label.ends_with('…') && !label.contains('\n'));
    assert_eq!(d.get_active().row_data(0).unwrap().state, label);
    d.invoke_action("status".into(), 0);
    let action = || d.get_events().iter().find(|e| e.label == label).unwrap();
    let id = action().id;
    assert!(action().has_detail && !action().expanded);
    d.invoke_action("stop".into(), 0);
    until(|| !d.get_busy());
    assert_eq!(action().id, id);
    assert!(action().bad);
}

#[test]
fn refresh_team_preserves_progress_and_reading_state() {
    use slint::Model;
    use std::cell::RefCell;
    use together::{domain::Kind, i18n::Language, store::Store};
    platform::set_platform(Box::new(Headless)).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let mut profile = super::chats::chat_profile(&temp);
    profile.agents[0].engine = fixture(Kind::OpenCode);
    profile.layout.hide_right = false;
    Store::open(temp.path()).unwrap().profile(&profile).unwrap();
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, temp.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    let d = ui.global::<Desk>();
    ui.show().unwrap();
    until(|| !d.get_scanning());
    d.set_draft("script_with_ack".into());
    d.invoke_action("send".into(), 0);
    until(|| {
        d.get_active()
            .iter()
            .any(|p| p.state.starts_with("execute demo.py"))
    });
    let progress = || d.get_active().row_data(0).unwrap();
    let stamp = || state.borrow().runtime.chats()[&(d.get_task() as usize)].members[&1].last_update;
    let original = stamp();
    let label = d.get_logs().row_data(0).unwrap().person.state;
    d.set_draft("保留这段草稿".into());
    d.invoke_action("team-tab".into(), 2);
    frame(&ui, "refresh-team-zh", 1440, 720);
    until(|| progress().updated.ends_with("秒前更新"));
    d.set_logs(Default::default());
    click(&ui, 1371., 34.);
    assert_eq!(d.get_logs().row_data(0).unwrap().person.state, label);
    assert_eq!(stamp(), original);
    assert!(progress().updated.ends_with("秒前更新"));
    assert_eq!(d.get_draft(), "保留这段草稿");
    assert_eq!(d.get_messages().row_count(), 1);
    d.invoke_action("language".into(), 2);
    d.set_reduced(true);
    d.set_theme(2);
    frame(&ui, "refresh-team-en", 760, 600);
    assert_eq!(
        saved_profile(&state.borrow().runtime).language,
        Language::En
    );
    assert!(progress().updated.starts_with("Updated ") && progress().updated.ends_with("s ago"));
    assert_eq!(progress().state, label);
    d.invoke_action("status".into(), 0);
    let action = || d.get_events().iter().find(|e| e.label == label).unwrap();
    d.invoke_action("expand".into(), action().id);
    frame(&ui, "refresh-log-en", 760, 600);
    d.set_side_follow(false);
    d.set_side_pos(-75.);
    d.set_heading(Default::default());
    click(&ui, 705., 34.);
    assert!(action().expanded && !d.get_heading().is_empty());
    assert_eq!(
        (d.get_view(), d.get_side_pos(), d.get_side_follow()),
        (TeamView::Member, -75., false)
    );
    assert_eq!(stamp(), original);
    d.invoke_action("stop".into(), 0);
    until(|| !d.get_busy());
    assert_eq!(d.get_active().row_count(), 0);
}

#[test]
fn search_opens_a_large_tool_result_and_scrolls_to_its_last_line() {
    use slint::Model;
    use std::cell::RefCell;
    use together::{
        domain::{Activity, HOST, Status, Task},
        store::Store,
    };
    platform::set_platform(Box::new(Headless)).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let mut profile = super::chats::chat_profile(&temp);
    profile.current = 1;
    profile.layout.hide_right = false;
    profile.layout.right = 755.;
    profile.layout.theme = 1;
    let mut task = Task::new(1, "检查配置");
    task.send_user("检查配置".into()).unwrap();
    let ticket = task.schedule(&profile.agents)[0].ticket;
    task.finish(&profile.agents, ticket, Ok("检查完成".into()));
    let result = format!(
        "+ first visible line\n{}\n- last visible line",
        "日志内容 abcdefg ".repeat(3500)
    );
    let id = task.activity(HOST, Activity::new("execute", &result, Status::Success)) as i32;
    {
        let store = Store::open(temp.path()).unwrap();
        store.profile(&profile).unwrap();
        store.task(&task).unwrap();
    }
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, temp.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    let d = ui.global::<Desk>();
    ui.show().unwrap();
    d.invoke_action("team-search".into(), 0);
    assert_eq!(d.get_search_results().row_data(0).unwrap().message, id);
    frame(&ui, "activity-search", 1440, 900);
    click(&ui, 660., 414.);
    assert!(!d.get_searching());
    frame(&ui, "activity-first", 1440, 900);
    assert_eq!(d.get_view(), TeamView::Member);
    until(|| d.get_jump() == 0);
    assert!(
        d.get_events()
            .iter()
            .any(|r| r.id == id && r.expanded && r.long_detail)
    );
    let colors = || {
        let image = ui.window().take_snapshot().unwrap();
        let mut green = 0;
        let mut red = 0;
        for row in image
            .as_slice()
            .chunks_exact(image.width() as usize)
            .skip(136)
        {
            for pixel in &row[image.width() as usize - d.get_right() as usize + 46..] {
                green += usize::from(pixel.g.saturating_sub(pixel.r) > 50);
                red += usize::from(pixel.r.saturating_sub(pixel.g) > 60);
            }
        }
        (green, red)
    };
    let (green, red) = colors();
    assert!(
        green > 10 && red == 0,
        "first line: {green} green, {red} red"
    );
    d.set_side_follow(true);
    frame(&ui, "activity-last", 1440, 900);
    let (green, red) = colors();
    assert!(
        red > 10 && green == 0,
        "last line: {green} green, {red} red"
    );
    let wide = d.get_side_pos();
    d.set_right(320.);
    frame(&ui, "activity-last-narrow", 760, 600);
    assert!(d.get_side_pos() < wide && colors().1 > 10);
}

#[test]
fn activity_wrapping_preserves_graphemes_blank_lines_and_diff_colors() {
    use slint::Model;
    let parts = model(vec![
        Block {
            kind: "add".into(),
            text: "ab中e\u{301}👩‍💻\r\n\nabcde".into(),
            ..Default::default()
        },
        Block {
            kind: "del".into(),
            text: "\tx\u{2028}尾".into(),
            ..Default::default()
        },
    ]);
    let lines = view::activity_lines(parts.clone(), 4);
    let rendered = lines
        .iter()
        .map(|line| (line.kind.to_string(), line.text.to_string()))
        .collect::<Vec<_>>();
    let expected = ["ab中", "e\u{301}👩‍💻", "", "abcd", "e", "    ", "x", "尾"];
    assert_eq!(rendered.len(), expected.len());
    for (i, text) in expected.iter().enumerate() {
        assert_eq!(rendered[i].0, if i < 5 { "add" } else { "del" });
        assert_eq!(rendered[i].1, *text);
    }
    assert_eq!(parts.row_data(1).unwrap().text, "\tx\u{2028}尾");
}

#[test]
fn preview_height_counts_wrapped_lines_with_mixed_fonts_and_display_scaling() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let ui = App::new().unwrap();
    view::preview::bind(&ui);
    let d = ui.global::<Desk>();
    for scale_factor in [1., 1.5, 2.] {
        ui.window()
            .dispatch_event(platform::WindowEvent::ScaleFactorChanged { scale_factor });
        for family in ["", "Arial"] {
            let height =
                |text: &str, width| d.invoke_preview_height(text.into(), width, 15., family.into());
            for three in [
                "First\nSecond\nThird",
                "收到。\n已记录。\n稍后复核。",
                "First\n已记录。\nThird",
            ] {
                assert_eq!(height(three, 360.), 0.);
                let collapsed = height(&format!("{three}\nFourth"), 360.);
                assert!(collapsed > 0.);
                assert_eq!(height(&format!("{three}\n第四行\nFifth"), 360.), collapsed);
            }
            let paragraph = "Review 审阅 ".repeat(5);
            assert_eq!(height(&paragraph, 500.), 0.);
            assert!(height(&paragraph, 70.) > 0.);
        }
    }
}

#[test]
fn teamwork_folds_messages_and_goes_home_without_losing_the_room() {
    use slint::Model;
    use std::cell::RefCell;
    use together::{domain::*, i18n::Language, store::Store};
    platform::set_platform(Box::new(Headless)).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let mut profile = super::chats::chat_profile(&temp);
    profile.current = 1;
    profile.layout.hide_right = false;
    profile.layout.right = 520.;
    let mut task = Task::new(1, "生产巡检");
    let (first, second, short, wrap);
    let report = "已核实业务入口，检查结果与报告一致。";
    {
        let store = Store::open(temp.path()).unwrap();
        store
            .save_agent(
                &mut profile,
                Agent {
                    name: "运维专家".into(),
                    engine: fixture(Kind::Codex),
                    ..Default::default()
                },
            )
            .unwrap();
        let agents = &profile.agents;
        task.send_user("请核实巡检记录".into()).unwrap();
        let host = task.schedule(agents)[0].ticket;
        let mut send = |text: String, quote| {
            task.handle(agents, host, Request::Direct { to: 2, text, quote })
                .unwrap()["message"]
                .as_u64()
                .unwrap() as usize
        };
        first = send(
            concat!(
                "## 巡检结论\n\n已核对上传记录。\n\n",
                "- 同步状态一致\n- 未发现重复上传\n- 建议继续观察\n\n",
                "后续请按操作手册核实。"
            )
            .into(),
            None,
        );
        second = send(report.repeat(15), Some(first));
        short = send("收到。\n已记录。\n稍后复核。".into(), None);
        wrap = send("核实巡检报告".repeat(10), None);
        task.finish(agents, host, Ok("已完成。".into()));
        for job in task.schedule(agents) {
            task.finish(agents, job.ticket, Ok(String::new()));
        }
        store.task(&task).unwrap();
    }
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, temp.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    ui.show().unwrap();
    let d = ui.global::<Desk>();
    let before = serde_json::to_string(state.borrow().runtime.chats()).unwrap();
    let action = |key: &str, id: usize| d.invoke_action(key.into(), id as i32);
    let row = |id: usize| d.get_events().iter().find(|r| r.id == id as i32).unwrap();
    action("room", 1);
    frame(&ui, "fold-zh", 1440, 780);
    assert!(row(first).has_detail && row(second).has_detail && !row(short).has_detail);
    assert!(d.get_can_expand_all() && !d.get_can_collapse_all());
    assert!(!row(first).expanded && !row(second).expanded);
    assert!(!row(wrap).has_detail);
    // Compare the actual previews with three lines measured independently by
    // the renderer, including an explicit break and a single wrapped paragraph.
    use i_slint_core::items::{ComplexText, TextHorizontalAlignment, TextOverflow, TextWrap};
    let buttons = button_bounds(&ui, together::tr!("Show full message"));
    assert_eq!(buttons.len(), 2);
    let three_lines = row(first)
        .body
        .lines()
        .take(3)
        .collect::<Vec<_>>()
        .join("\n");
    for (id, sample, button) in [
        (first, three_lines, buttons[0]),
        (second, [report; 3].join("\n"), buttons[1]),
    ] {
        let body = row(id).body;
        let preview = visible_bounds(&ui, |item| {
            item.downcast::<ComplexText>().is_some_and(|text| {
                let text = text.as_pin_ref();
                text.text() == body
                    && matches!(
                        text.horizontal_alignment(),
                        TextHorizontalAlignment::Start | TextHorizontalAlignment::Left
                    )
                    && text.wrap() == TextWrap::WordWrap
                    && text.overflow() == TextOverflow::Elide
            })
        });
        assert_eq!(preview.len(), 1);
        let rect = preview[0];
        let expected = text_size(&ui, &sample);
        assert!(
            expected.height > 0. && (rect.height() - expected.height).abs() <= 1.,
            "{rect:?} vs {expected:?}"
        );
        assert!(rect.width() >= expected.width && rect.max_y() <= button.min_y());
        assert!((rect.min_x() - button.min_x()).abs() <= 1.);
    }
    assert_eq!(row(first).body.lines().count(), 4);
    assert!(!row(first).body.contains("后续请按操作手册"));
    let expand = buttons[0].center();
    click(&ui, expand.x, expand.y);
    frame(&ui, "fold-mixed", 1440, 780);
    assert!(row(first).expanded && !row(second).expanded);
    assert!(d.get_can_expand_all() && d.get_can_collapse_all());
    action("language", 2);
    d.set_theme(2);
    frame(&ui, "fold-mixed-narrow", 760, 710);
    assert!(row(wrap).has_detail);
    let expand_all = button_bounds(&ui, together::tr!("Expand all"))[0].center();
    click(&ui, expand_all.x, expand_all.y);
    assert!(row(first).expanded && row(second).expanded && !row(short).expanded);
    assert!(row(wrap).expanded);
    assert!(!d.get_can_expand_all() && d.get_can_collapse_all());
    frame(&ui, "fold-narrow-en", 760, 710);
    assert_eq!(
        saved_profile(&state.borrow().runtime).language,
        Language::En
    );
    assert!(row(first).expanded && row(second).expanded);
    d.set_side_follow(false);
    d.set_side_pos(-91.);
    d.set_heading(Default::default());
    click(&ui, 705., 34.);
    assert!(!d.get_heading().is_empty());
    assert!(row(first).expanded && row(second).expanded);
    assert_eq!(d.get_side_pos(), -91.);
    action("member", 2);
    action("back", 0);
    assert_eq!(d.get_side_pos(), -91.);
    assert!(row(first).expanded);
    action("member", 2);
    action("origin", second);
    action("member", 1);
    frame(&ui, "fold-member-narrow", 760, 710);
    assert_eq!(d.get_view(), TeamView::Member);
    click(&ui, 480., 34.);
    assert_eq!(d.get_view(), TeamView::Progress);
    assert_eq!(d.get_jump(), 0);
    assert!(!d.get_can_return());
    action("room", 1);
    assert!(row(first).expanded && row(second).expanded);
    assert_eq!(d.get_side_pos(), -91.);
    action("back", 0);
    assert_eq!(d.get_view(), TeamView::Progress);
    action("room", 1);
    frame(&ui, "fold-restored", 1440, 780);
    assert!(!row(wrap).has_detail);
    action("collapse-all", 0);
    assert!(!row(first).expanded && !row(second).expanded);
    action("new", 0);
    action("select", 1);
    assert_eq!(d.get_view(), TeamView::Chat);
    assert!(!row(first).expanded);
    action("quote", first);
    assert!(row(first).expanded && d.get_can_return());
    action("return", 0);
    assert!(!row(first).expanded);
    click(&ui, 963., 32.);
    assert_eq!(d.get_view(), TeamView::Progress);
    action("team-search", 0);
    d.set_query("后续请按操作手册".into());
    d.invoke_change("query".into());
    until(|| !d.get_search_pending());
    action("open-result", 0);
    assert!(row(first).expanded);
    assert_eq!(d.get_jump(), first as i32);
    assert_eq!(
        serde_json::to_string(state.borrow().runtime.chats()).unwrap(),
        before
    );
}

#[test]
fn member_messages_show_direction_and_fold_independently_of_the_room() {
    use slint::Model;
    use std::cell::RefCell;
    use together::{domain::*, i18n::Language, store::Store};
    platform::set_platform(Box::new(Headless)).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let mut profile = super::chats::chat_profile(&temp);
    profile.current = 1;
    profile.layout.hide_right = false;
    profile.layout.right = 552.;
    let mut task = Task::new(1, "生产系统巡检");
    let (request, reply);
    {
        let store = Store::open(temp.path()).unwrap();
        store
            .save_agent(
                &mut profile,
                Agent {
                    name: "云相册运维专家".into(),
                    engine: fixture(Kind::Codex),
                    ..Default::default()
                },
            )
            .unwrap();
        let agents = &profile.agents;
        task.send_user("请进行今天的生产系统巡检。".into()).unwrap();
        let host = task.schedule(agents)[0].ticket;
        request = task
            .handle(
                agents,
                host,
                Request::Direct {
                    to: 2,
                    text: concat!(
                        "请核对今天的巡检报告，重点检查以下几项。\n\n",
                        "- 应用实例是否在线\n- 核心接口是否有超时\n- 定时任务是否按时完成\n\n",
                        "请列出需要继续跟进的事项。"
                    )
                    .into(),
                    quote: None,
                },
            )
            .unwrap()["message"]
            .as_u64()
            .unwrap() as Id;
        task.finish(agents, host, Ok(String::new()));
        let ops = task.schedule(agents)[0].ticket;
        let report = concat!(
            "巡检报告已完成，所有应用实例在线，定时任务均已按时完成。上传接口在早高峰出现了几次超时，",
            "重试后均已成功。已核对相关上传记录，没有重复保存。建议下午再复查一次接口延迟，",
            "并持续跟踪下游服务的响应时间。请同时记录 upload latency 和 retry count 的变化。"
        );
        reply = task
            .handle(
                agents,
                ops,
                Request::Direct {
                    to: HOST,
                    text: report.into(),
                    quote: Some(request),
                },
            )
            .unwrap()["message"]
            .as_u64()
            .unwrap() as Id;
        task.finish(agents, ops, Ok(String::new()));
        let host = task.schedule(agents)[0].ticket;
        task.finish(
            agents,
            host,
            Ok("巡检完成。上传接口早高峰出现过超时，重试后均已成功。".into()),
        );
        store.task(&task).unwrap();
    }
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, temp.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    ui.show().unwrap();
    let d = ui.global::<Desk>();
    let before = serde_json::to_string(state.borrow().runtime.chats()).unwrap();
    let action = |key: &str, id: Id| d.invoke_action(key.into(), id as i32);
    let row = |id: Id| d.get_events().iter().find(|r| r.id == id as i32).unwrap();
    let direction = |id| {
        row(id)
            .direct_people
            .iter()
            .map(|p| p.id)
            .collect::<Vec<_>>()
    };
    action("member", HOST);
    frame(&ui, "member-direct-zh", 1440, 850);
    assert_eq!(direction(request), [1, 2]);
    assert_eq!(direction(reply), [2, 1]);
    assert_eq!(row(reply).label, "云相册运维专家 发给 管家 的私聊消息");
    assert!(!row(request).expanded && !row(reply).expanded);
    assert!(!row(request).body.contains("跟进"));
    assert!(row(request).text.contains("跟进"));
    assert!(!d.get_can_expand_all() && !d.get_can_collapse_all());
    let expand = button_bounds(&ui, together::tr!("Show full message"))[0].center();
    click(&ui, expand.x, expand.y);
    assert!(row(request).expanded && !row(reply).expanded);
    assert_eq!(d.get_view(), TeamView::Member);
    frame(&ui, "member-direct-open", 1440, 850);
    let collapse = button_bounds(&ui, together::tr!("Collapse message"))[0].center();
    click(&ui, collapse.x, collapse.y);
    assert!(!row(request).expanded);
    action("expand", request);
    action("member", 2);
    assert!(!row(request).expanded);
    assert_eq!(direction(request), [1, 2]);
    action("back", 0);
    assert!(row(request).expanded);

    action("expand", request);
    frame(&ui, "member-direct-closed", 1440, 850);
    let origin = button_bounds(
        &ui,
        &together::tr!("Go to original message: {}", row(request).label),
    )[0]
    .center();
    click(&ui, origin.x, origin.y);
    assert_eq!(d.get_view(), TeamView::Chat);
    assert!(row(request).expanded);
    assert_eq!(d.get_jump(), request as i32);
    // The same paragraph can fit in three lines with narrower fallback fonts.
    // Check bulk expansion at the narrow width used for the member view below.
    frame(&ui, "member-direct-origin", 760, 850);
    assert!(row(reply).has_detail && d.get_can_expand_all());
    action("expand-all", 0);
    assert!(row(reply).expanded);
    action("back", 0);
    assert!(!row(request).expanded && !row(reply).expanded);
    action("language", 2);
    d.set_theme(2);
    frame(&ui, "member-direct-en", 760, 850);
    assert_eq!(
        saved_profile(&state.borrow().runtime).language,
        Language::En
    );
    assert_eq!(
        row(reply).label,
        "Direct message from 云相册运维专家 to 管家"
    );
    // The reply wraps without explicit line breaks.
    let buttons = button_bounds(&ui, together::tr!("Show full message"));
    assert_eq!(buttons.len(), 2);
    let expand = buttons[1].center();
    click(&ui, expand.x, expand.y);
    assert!(row(reply).expanded && !row(request).expanded);
    frame(&ui, "member-direct-open-en", 760, 850);
    action("origin", reply);
    frame(&ui, "member-direct-origin-en", 760, 850);
    action("collapse-all", 0);
    assert!(!row(reply).expanded);
    action("back", 0);
    assert!(row(reply).expanded && !row(request).expanded);
    assert_eq!(
        serde_json::to_string(state.borrow().runtime.chats()).unwrap(),
        before
    );
}
