use super::*;

// Acceptance cases A05, A06, B02, B04.
#[test]
fn ordinary_members_can_discover_and_talk_privately() {
    let (mut t, host) = start();
    let users = call(&mut t, host, json!({"action":"discover"}));
    assert!(!users.to_string().contains("不可公开"));
    assert_eq!(t.members.len(), 1);
    let room = call(
        &mut t,
        host,
        json!({"action":"direct","to":2,"text":"请核对"}),
    )["room"]
        .clone();
    let dev = t.schedule(&team())[0].ticket;
    assert_eq!(
        call(&mut t, dev, json!({"action":"discover"}))[0]["manager"],
        true
    );
    let priv_msg = call(
        &mut t,
        dev,
        json!({"action":"direct","to":3,"text":"机密原文"}),
    );
    let h = call(&mut t, host, json!({"action":"history"}));
    assert!(!h.to_string().contains("机密原文"));
    assert_eq!(h["rooms"].as_array().unwrap().len(), 1);
    assert!(
        !call(&mut t, dev, json!({"action":"history"}))
            .to_string()
            .contains("用户原话")
    );
    rejected(
        &mut t,
        host,
        json!({"action":"post","room":priv_msg["room"],"text":"插话"}),
    );
    rejected(
        &mut t,
        dev,
        json!({"action":"post","room":room,"quote":priv_msg["message"],"text":"泄漏"}),
    );
    assert_eq!(
        room,
        call(
            &mut t,
            dev,
            json!({"action":"direct","to":1,"text":"转达结论"})
        )["room"]
    );
    assert_eq!(t.rooms.len(), 2);
}
// Acceptance cases B05.
#[test]
fn membership_windows_and_dissolution() {
    let (mut t, h) = start();
    call(&mut t, h, json!({"action":"direct","to":2,"text":"来检查"}));
    let d = t.schedule(&team())[0].ticket;
    let room = call(
        &mut t,
        d,
        json!({"action":"create","title":"检查","members":[3]}),
    )["room"]
        .clone();
    let before = call(
        &mut t,
        d,
        json!({"action":"post","room":room,"text":"入群前"}),
    );
    call(
        &mut t,
        d,
        json!({"action":"invite","room":room,"members":[4]}),
    );
    rejected(
        &mut t,
        d,
        json!({"action":"post","room":room,"text":"早期","quote":before["message"]}),
    );
    call(
        &mut t,
        d,
        json!({"action":"post","room":room,"text":"参与期间"}),
    );
    let j = t.schedule(&team());
    let late = j
        .iter()
        .find(|j| j.ticket.actor == AgentId(4))
        .unwrap()
        .ticket;
    call(&mut t, late, json!({"action":"leave","room":room}));
    call(
        &mut t,
        d,
        json!({"action":"post","room":room,"text":"离开后"}),
    );
    let h = call(&mut t, late, json!({"action":"history"})).to_string();
    assert!(!h.contains("入群前") && !h.contains("离开后") && h.contains("参与期间"));
    call(&mut t, d, json!({"action":"dissolve","room":room}));
    rejected(
        &mut t,
        d,
        json!({"action":"post","room":room,"text":"失败"}),
    );
    assert!(t.room(room.as_u64().unwrap() as usize).unwrap().closed);
}
// Acceptance cases B06, B07, C01–C05.
#[test]
fn fanout_batch_quote_silence() {
    let (mut t, h) = start();
    call(
        &mut t,
        h,
        json!({"action":"create","title":"群","members":[2,3,4,5,5]}),
    );
    let msg = call(&mut t, h, json!({"action":"post","room":1,"text":"请核对"}));
    let jobs = t.schedule(&team());
    assert_eq!(jobs.len(), 4);
    let d = jobs[0].ticket;
    t.members.get_mut(&2).unwrap().session = Some("原生会话".into());
    call(
        &mut t,
        h,
        json!({"action":"post","room":1,"text":"一","mention":[2]}),
    );
    call(&mut t, h, json!({"action":"direct","to":2,"text":"二"}));
    call(
        &mut t,
        jobs[1].ticket,
        json!({"action":"post","room":1,"text":"三","mention":[2],"quote":msg["message"]}),
    );
    assert_eq!(t.members[&2].pending.len(), 3);
    assert_eq!(t.members[&3].pending.len(), 1);
    assert_eq!(t.members[&5].pending.len(), 2);
    assert!(t.schedule(&team()).is_empty());
    let n = t.entries.iter().filter(|e| e.chat().is_some()).count();
    for _ in 0..10 {
        let _ = t.entries.iter().filter(|e| e.visible(2)).count();
    }
    t.finish(&team(), d, Ok("[SILENT]".into()));
    assert_eq!(t.entries.iter().filter(|e| e.chat().is_some()).count(), n);
    let next = t.schedule(&team());
    assert_eq!(next.len(), 1);
    let v: Value = serde_json::from_str(&next[0].input).unwrap();
    let batch = v["new_messages"].as_array().unwrap();
    assert_eq!(batch.len(), 3);
    assert_eq!(batch[2]["quote"]["text"], "请核对");
    assert_eq!(batch[2]["quote"]["from_id"], HOST);
    assert_eq!(batch[2]["quote"]["from"], "成员1");
    assert_eq!(batch[2]["from"], 3);
    assert_eq!(batch[2]["mention"], json!([2]));
    assert_eq!(batch[1]["group"], false);
    assert_eq!(v["self_id"], 2);
    assert_eq!(v["rooms"].as_array().unwrap().len(), 2);
    assert_eq!(v["rooms"][0]["title"], "群");
    assert_eq!(v["rooms"][0]["members"], json!([1, 2, 3, 4, 5]));
    assert_eq!(v["rooms"][1]["members"], json!([1, 2]));
    assert!(batch.iter().all(|m| m.get("audience").is_none()));
    let cards: Vec<_> = team()[..5].iter().map(Agent::public).collect();
    assert_eq!(v["participants"], Value::Array(cards));
    assert_eq!(next[0].input.matches("可公开").count(), 5);
    assert!(!next[0].input.contains("不可公开"));
    assert_eq!(next[0].session.as_deref(), Some("原生会话"));
}

#[test]
fn disabled_peer_keeps_history_but_cannot_be_contacted_or_scheduled() {
    let (mut task, ticket) = start();
    let mut agents = team();
    let room = call(
        &mut task,
        ticket,
        json!({"action":"create","members":[2,3],"title":"room"}),
    )["room"]
        .as_u64()
        .unwrap() as usize;
    call(
        &mut task,
        ticket,
        json!({"action":"direct","to":2,"text":"before"}),
    );
    let peer = task.schedule(&agents)[0].ticket;
    task.finish(&agents, peer, Ok(String::new()));
    agents[1].disabled = true;
    let discover = task.handle(&agents, ticket, Request::Discover).unwrap();
    assert!(discover.as_array().unwrap().iter().all(|v| v["id"] != 2));
    for req in [
        json!({"action":"direct","to":2,"text":"x"}),
        json!({"action":"post","room":2,"text":"x"}),
        json!({"action":"create","title":"x","members":[2]}),
        json!({"action":"invite","room":room,"members":[2]}),
        json!({"action":"post","room":room,"text":"x","mention":[2]}),
    ] {
        assert!(
            task.handle(&agents, ticket, serde_json::from_value(req).unwrap())
                .is_err()
        );
    }
    task.handle(
        &agents,
        ticket,
        Request::Post {
            room,
            text: "during".into(),
            mention: vec![],
            quote: None,
        },
    )
    .unwrap();
    let jobs = task.schedule(&agents);
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].ticket.actor.0, 3);
    let hit = search_team(&task, "during").remove(0).message.unwrap();
    assert!(!hit.visible(2));
    assert!(search_chats([&task], "during").is_empty());
    agents[1].disabled = false;
    assert!(task.schedule(&agents).is_empty());
    call(
        &mut task,
        ticket,
        json!({"action":"direct","to":2,"text":"after"}),
    );
    let ticket = task.schedule(&agents)[0].ticket;
    let history = task
        .handle(
            &agents,
            ticket,
            Request::History {
                room: None,
                before: None,
            },
        )
        .unwrap()
        .to_string();
    assert!(history.contains("before") && history.contains("after") && !history.contains("during"));
}

#[test]
fn delayed_failure_does_not_queue_work_for_a_disabled_requester() {
    let (mut task, host) = start();
    let mut agents = team();
    call(
        &mut task,
        host,
        json!({"action":"direct","to":2,"text":"review"}),
    );
    let requester = task.schedule(&agents)[0].ticket;
    call(
        &mut task,
        requester,
        json!({"action":"direct","to":3,"text":"verify"}),
    );
    let worker = task.schedule(&agents)[0].ticket;
    task.finish(&agents, requester, Ok("[SILENT]".into()));
    agents[1].disabled = true;
    task.finish(&agents, worker, Err("failed".into()));
    assert!(task.members[&2].pending.is_empty());
    assert!(task.entries.iter().any(
        |e| matches!(&e.body, Body::Work {agent: 2, action} if action.status == Status::Failed)
    ));
    agents[1].disabled = false;
    assert!(task.schedule(&agents).is_empty());
}
