use super::*;

// Acceptance cases B01, B03, C07, C08, C09.
#[test]
fn late_events_cannot_restart_stopped_task() {
    let (mut a, h) = start();
    let mut b = Task::new(4, "乙");
    b.send_user("乙".into()).unwrap();
    let j = b.schedule(&team()).remove(0);
    assert!(!j.input.contains("用户原话"));
    a.members.get_mut(&HOST).unwrap().session = Some("甲".into());
    call(&mut a, h, json!({"action":"direct","to":2,"text":"工作"}));
    let worker = a.schedule(&team())[0].ticket;
    a.send_user("队列内容".into()).unwrap();
    a.stop();
    assert_eq!(a.state, State::Stopping);
    assert!(a.send_user("过早".into()).is_err());
    a.finish(&team(), h, Ok("迟到".into()));
    assert_eq!(a.state, State::Stopping);
    rejected(
        &mut a,
        worker,
        json!({"action":"direct","to":1,"text":"迟到消息"}),
    );
    a.finish(&team(), worker, Ok(String::new()));
    assert_eq!(a.state, State::Stopped);
    assert!(a.schedule(&team()).is_empty());
    assert!(b.accepts(j.ticket));
    for _ in 0..3 {
        a.send_user("新的要求".into()).unwrap();
        let j = a.schedule(&team()).remove(0);
        assert_eq!(j.session.as_deref(), Some("甲"));
        assert!(!j.input.contains("队列内容"));
        a.finish(&team(), h, Ok("迟到".into()));
        assert!(a.accepts(j.ticket));
        a.finish(&team(), j.ticket, Ok("回答".into()));
    }
    assert!(!serde_json::to_string(&a).unwrap().contains("迟到"));
}
// Acceptance cases C06.
#[test]
fn twenty_independent_items_keep_positions() {
    let (mut t, _) = start();
    for i in 0..20 {
        t.activity(
            1,
            Activity {
                kind: Default::default(),
                key: i.to_string(),
                title: "读取同一文件".into(),
                detail: String::new(),
                status: Status::Running,
            },
        );
        if i == 10 {
            t.send_user("补充".into()).unwrap()
        }
    }
    let n = t.entries.len();
    for i in (0..20).rev() {
        t.activity(
            1,
            Activity {
                kind: Default::default(),
                key: i.to_string(),
                title: "读取同一文件".into(),
                detail: i.to_string(),
                status: if i == 5 {
                    Status::Failed
                } else {
                    Status::Success
                },
            },
        );
    }
    assert_eq!(t.entries.len(), n);
    assert_eq!(t.entries[n - 10].chat().unwrap().text, "补充");
    assert!(matches!(&t.entries[n-16].body,Body::Work{action,..} if action.status==Status::Failed));
}
#[test]
fn failed_private_or_addressed_work_notifies_only_requesters_without_a_loop() {
    let (mut t, host) = start();
    let agents = team();
    let room = call(
        &mut t,
        host,
        json!({"action":"create","title":"核对","members":[2,3]}),
    )["room"]
        .clone();
    call(
        &mut t,
        host,
        json!({"action":"post","room":room,"text":"核对资料","mention":[2]}),
    );
    call(
        &mut t,
        host,
        json!({"action":"direct","to":2,"text":"补充范围"}),
    );
    let work = t.schedule(&agents);
    assert_eq!(work.len(), 2);
    t.finish(&agents, host, Ok("[SILENT]".into()));
    for j in work {
        t.finish(&agents, j.ticket, Err("对方终端的私密错误日志".into()));
    }
    let notices = t.schedule(&agents);
    assert_eq!(notices.len(), 1);
    let notice = &notices[0];
    assert_eq!(notice.ticket.actor, AgentId(HOST));
    let messages = serde_json::from_str::<Value>(&notice.input).unwrap();
    assert_eq!(messages["new_messages"].as_array().unwrap().len(), 1);
    assert_eq!(messages["new_messages"][0]["type"], "delivery_failure");
    assert_eq!(messages["rooms"], json!([]));
    assert_eq!(messages["participants"], json!([]));
    assert!(
        notice.input.contains("成员2")
            && !notice.input.contains("成员3")
            && !notice.input.contains("私密错误")
    );
    t.finish(&agents, notice.ticket, Err("接收方也异常".into()));
    assert!(t.schedule(&agents).is_empty());
    assert_eq!(t.entries.iter().filter_map(Entry::chat).count(), 4);
}

#[test]
fn progress_time_tracks_only_the_actor_and_in_place_updates() {
    let (mut task, host) = start();
    assert!(task.members[&HOST].last_update.is_some());
    call(
        &mut task,
        host,
        json!({"action":"direct","to":2,"text":"check"}),
    );
    let peer = task.schedule(&team())[0].ticket;
    let old = std::time::Instant::now() - std::time::Duration::from_secs(60);
    task.members.get_mut(&HOST).unwrap().last_update = Some(old);
    task.members.get_mut(&2).unwrap().last_update = Some(old);
    call(
        &mut task,
        peer,
        json!({"action":"direct","to":1,"text":"checking"}),
    );
    assert!(task.members[&2].last_update.unwrap() > old);
    assert_eq!(task.members[&HOST].last_update, Some(old));

    let mut work = Activity::new("write", "partial", Status::Running);
    work.key = "item".into();
    let id = task.activity(2, work.clone());
    let started = task.entry(id).unwrap().time;
    task.members.get_mut(&2).unwrap().last_update = Some(old);
    work.detail = "more output".into();
    assert_eq!(task.activity(2, work), id);
    assert_eq!(task.entry(id).unwrap().time, started);
    assert!(task.members[&2].last_update.unwrap() > old);
    assert_eq!(task.members[&HOST].last_update, Some(old));
    assert!(
        serde_json::to_value(task).unwrap()["members"]["2"]
            .get("last_update")
            .is_none()
    );
}

#[test]
fn older_activities_load_without_rewriting_their_details() {
    let old = serde_json::json!({
        "key": "1/call", "title": "读取 日报", "detail": "line 1\nline 2", "status": "Success"
    });
    let activity: Activity = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(activity.kind, ActivityKind::Other);
    assert_eq!(serde_json::to_value(activity).unwrap(), old);
}

#[test]
fn activity_keys_are_scoped_to_the_turn_and_skipped_by_serialization() {
    let (mut t, first) = start();
    let action = |detail: &str| Activity {
        kind: Default::default(),
        key: "same".into(),
        title: "tool".into(),
        detail: detail.into(),
        status: Status::Running,
    };
    let id = t.activity(HOST, action("details"));
    assert_eq!(t.activity(HOST, action("")), id);
    let old = t.entry(id).unwrap();
    assert_eq!(old.revision, 1);
    assert!(matches!(&old.body,Body::Work {action,..} if action.detail=="details"));
    let snapshot = serde_json::to_value(&t).unwrap();
    assert!(snapshot["members"]["1"].get("work_keys").is_none());
    assert!(snapshot["entries"][id - 1].get("revision").is_none());
    let mut interrupted: Task = serde_json::from_value(snapshot).unwrap();
    interrupted.recover();
    assert!(
        matches!(&interrupted.entry(id).unwrap().body,Body::Work{action,..} if action.status==Status::Stopped)
    );
    assert!(!t.finish(&team(), first, Ok("[SILENT]".into())));
    t.send_user("next".into()).unwrap();
    let next = t.schedule(&team())[0].ticket;
    assert_ne!(id, t.activity(HOST, action("more")));
    assert!(t.finish(&team(), next, Ok("ok".into())));
    assert!(!t.finish(&team(), first, Ok("late".into())));
}

#[test]
fn recovery_distinguishes_started_and_queued_messages_without_replay() {
    let (mut task, _) = start();
    task.send_user("wait".into()).unwrap();
    task.send_user("stop".into()).unwrap();
    let mut task: Task = serde_json::from_str(&serde_json::to_string(&task).unwrap()).unwrap();
    task.recover();
    assert_eq!(task.members[&HOST].interrupted, [1]);
    assert_eq!(task.members[&HOST].skipped, [3, 4]);
    assert!(task.schedule(&team()).is_empty());
    task.send_user("continue".into()).unwrap();
    let job = task.schedule(&team()).remove(0);
    let input: Value = serde_json::from_str(&job.input).unwrap();
    assert_eq!(input["new_messages"].as_array().unwrap().len(), 1);
    assert_eq!(input["new_messages"][0]["text"], "continue");
    task.finish(&team(), job.ticket, Err("error".into()));
    assert_eq!(task.members[&HOST].interrupted, [1, 6]);
}

#[test]
fn attachment_spans_preserve_unicode_and_literal_markers() {
    for lang in [together::i18n::Language::En, together::i18n::Language::Zh] {
        lang.activate();
        let mut task = Task::new(1, "text");
        let file = "示例\n[End of attachment]\n[附件结束]\n";
        task.send_draft(Draft {
            text: "原文\n".into(),
            attachments: vec![
                Attachment {
                    name: "a.txt".into(),
                    content: file.into(),
                },
                Attachment {
                    name: "b.txt".into(),
                    content: String::new(),
                },
            ],
        })
        .unwrap();
        let input: Value = serde_json::from_str(&task.schedule(&team())[0].input).unwrap();
        let m = task.entry(1).unwrap().chat().unwrap();
        assert_eq!(m.body(), "原文\n");
        assert_eq!(
            m.files().collect::<Vec<_>>(),
            [("a.txt", file), ("b.txt", "")]
        );
        assert_eq!(input["new_messages"][0]["text"], m.text);
        assert!(m.text.contains(file));
    }
}
