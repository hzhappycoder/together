use super::*;

#[test]
fn only_main_chat_messages_count_towards_recency_in_legacy_chats() {
    let (mut t, host) = start();
    t.entries[0].time = 10;
    call(
        &mut t,
        host,
        json!({"action":"direct","to":2,"text":"内部沟通"}),
    );
    t.activity(HOST, Activity::new("工作记录", "", Status::Running));
    assert_eq!(t.last_main_message_time(), 10);
    t.finish(&team(), host, Ok("主对话答复".into()));
    assert!(t.last_main_message_time() > 10);
    let mut legacy = serde_json::to_value(&t).unwrap();
    legacy.as_object_mut().unwrap().remove("pinned");
    let restored: Task = serde_json::from_value(legacy).unwrap();
    assert!(!restored.pinned);
    assert_eq!(
        restored.last_main_message_time(),
        t.last_main_message_time()
    );
}

// Acceptance cases A01, A03, A04, A07, A08, A09, A10.
#[test]
fn reopening_keeps_agent_workspaces_and_skips_interrupted_input() {
    let tmp = tempfile::tempdir().unwrap();
    let mut p = Profile::default();
    let store = Store::open(tmp.path()).unwrap();
    assert!(Store::open(tmp.path()).is_err());
    let mut a = team().remove(0);
    a.id = 0;
    a.engine.path = std::env::current_exe().unwrap();
    store.save_agent(&mut p, a).unwrap();
    assert!(store.load().unwrap().1.is_empty());
    let mut draft = p.agents[0].copy_draft();
    draft.cwd.clear();
    assert_eq!(
        std::fs::read_dir(tmp.path().join("workspaces"))
            .unwrap()
            .count(),
        1
    );
    store.save_agent(&mut p, draft).unwrap();
    assert_ne!(p.agents[0].cwd, p.agents[1].cwd);
    for i in 0..4 {
        let mut a = p.agents[0].copy_draft();
        a.model = format!("model{i}");
        a.name.push_str(&i.to_string());
        store.save_agent(&mut p, a).unwrap();
        assert_eq!(p.agents[0].cwd, p.agents.last().unwrap().cwd);
    }
    let (mut t, _) = start();
    t.send_user("待处理".into()).unwrap();
    store.task(&t).unwrap();
    let (p, t) = store.load().unwrap();
    assert_eq!(p.agents.len(), 6);
    assert_eq!(p.agents.iter().filter(|a| a.id == HOST).count(), 1);
    assert_eq!(t[&3].members.len(), 1);
    assert_eq!(t[&3].state, State::Interrupted);
    assert_eq!(t[&3].active(), 0);
    assert!(!t[&3].members[&1].skipped.is_empty());
}

#[test]
fn corrupt_references_and_duplicate_task_files_are_preserved_for_recovery() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).unwrap();
    let mut profile = Profile::default();
    for n in 1..=2 {
        store
            .save_agent(
                &mut profile,
                Agent {
                    name: format!("测试成员{n}"),
                    engine: Engine {
                        path: std::env::current_exe().unwrap(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            )
            .unwrap();
    }
    let (mut t, h) = start();
    call(&mut t, h, json!({"action":"direct","to":2,"text":"私聊"}));
    store.task(&t).unwrap();
    let first = root.path().join("tasks/3.json");
    let original = std::fs::read(&first).unwrap();
    let other = root.path().join("tasks/4.json");
    std::fs::write(&other, &original).unwrap();
    assert!(store.load().is_err());
    assert_eq!(std::fs::read(&first).unwrap(), original);
    t.id = 4;
    if let Body::Chat(msg) = &mut t.entries[0].body {
        msg.audience.push(2)
    }
    store.task(&t).unwrap();
    let broken = std::fs::read(&other).unwrap();
    assert!(store.load().is_err());
    assert_eq!(std::fs::read(&first).unwrap(), original);
    assert_eq!(std::fs::read(&other).unwrap(), broken);
}

#[test]
fn config_revision_changes_only_the_next_turn_and_does_not_leak_private_instructions() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).unwrap();
    let mut p = Profile::default();
    store
        .save_agent(
            &mut p,
            Agent {
                name: "管家".into(),
                engine: Engine {
                    path: std::env::current_exe().unwrap(),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
    let mut t = Task::new(1, "核对");
    t.send_user("第一条".into()).unwrap();
    let first = t.schedule(&p.agents).remove(0);
    t.members.get_mut(&HOST).unwrap().session = Some("旧会话".into());
    let mut edited = p.agents[0].clone();
    edited.intro = "新的公开名片".into();
    store.save_agent(&mut p, edited).unwrap();
    t.finish(&p.agents, first.ticket, Ok("第一轮".into()));
    t.send_user("下一条".into()).unwrap();
    let next = t.schedule(&p.agents).remove(0);
    assert_eq!(next.session.as_deref(), Some("旧会话"));
    let mut edited = p.agents[0].clone();
    edited.instruction = "新的内部指令".into();
    store.save_agent(&mut p, edited).unwrap();
    assert!(next.agent.instruction.is_empty());
    t.finish(&p.agents, next.ticket, Ok("第二轮".into()));
    t.send_user("继续核实".into()).unwrap();
    let third = t.schedule(&p.agents).remove(0);
    assert!(third.session.is_none() && !third.input.contains("第一条"));
    assert_eq!(third.agent.instruction, "新的内部指令");
    assert!(!third.agent.public().to_string().contains("内部指令"));
    let history = t
        .handle(
            &p.agents,
            third.ticket,
            Request::History {
                room: Some(0),
                before: None,
            },
        )
        .unwrap();
    assert!(history.to_string().contains("第一条"));
}

#[test]
fn invalid_attachment_offsets_never_hide_text_or_overwrite_history() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).unwrap();
    store
        .profile(&Profile {
            agents: team(),
            ..Default::default()
        })
        .unwrap();
    let mut t = Task::new(1, "UTF-8");
    t.send_draft(Draft {
        text: "原文".into(),
        attachments: vec![Attachment {
            name: "范围.txt".into(),
            content: "只读".into(),
        }],
    })
    .unwrap();
    let path = root.path().join("tasks/1.json");
    store.task(&t).unwrap();
    assert!(store.load().is_ok());
    let mut snapshot = serde_json::to_value(&t).unwrap();
    snapshot["entries"][0]["body"]["Chat"]["files"][0]["boundary"] = json!(1);
    let invalid = serde_json::to_vec(&snapshot).unwrap();
    std::fs::write(&path, &invalid).unwrap();
    assert!(store.load().is_err());
    assert_eq!(std::fs::read(&path).unwrap(), invalid);
}

#[test]
fn legacy_creation_defaults_survive_edits_and_failed_creations_until_the_next_creation() {
    use together::runtime::Runtime;

    let tmp = tempfile::tempdir().unwrap();
    let store = Store::open(tmp.path()).unwrap();
    let mut agents = team();
    let last = agents.last_mut().unwrap();
    last.engine.path = std::env::current_exe().unwrap();
    last.model = "custom-model".into();
    last.effort = "high".into();
    let expected = together::store::AgentDefaults::from(&*last);
    store
        .profile(&Profile {
            agents,
            ..Default::default()
        })
        .unwrap();

    drop(store);
    let mut runtime = Runtime::open(tmp.path()).unwrap();
    let mut edit = runtime.profile().agents.last().unwrap().clone();
    edit.model.clear();
    edit.effort.clear();
    runtime.save_agent(edit.clone()).unwrap();
    edit.id = 0;
    assert!(runtime.save_agent(edit.clone()).is_err());
    assert_eq!(runtime.profile().agent_defaults.as_ref(), Some(&expected));
    drop(runtime);
    let mut runtime = Runtime::open(tmp.path()).unwrap();
    assert_eq!(runtime.profile().agent_defaults.as_ref(), Some(&expected));

    edit.name = "Use engine defaults".into();
    runtime.save_agent(edit).unwrap();
    let saved = runtime.profile().agent_defaults.as_ref().unwrap();
    assert!(saved.model.is_empty() && saved.effort.is_empty());
}
