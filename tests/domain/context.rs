use super::*;
use together::i18n::Language;

fn inbox(jobs: &[Job], actor: Id) -> Value {
    let job = jobs
        .iter()
        .find(|j| j.ticket.actor == AgentId(actor))
        .unwrap();
    serde_json::from_str(&job.input).unwrap()
}

#[test]
fn main_chat_and_private_messages_share_one_assistant_card_without_exposing_the_task() {
    for (language, user, limit) in [
        (Language::Zh, "用户", "只能答复用户"),
        (Language::En, "User", "only reply to the user"),
    ] {
        language.activate();
        let (mut t, host) = start();
        call(
            &mut t,
            host,
            json!({"action":"direct","to":2,"text":"检查"}),
        );
        t.finish(&team(), host, Ok(String::new()));
        let mut agents = team();
        agents[0].engine.kind = Kind::Aider;
        let jobs = t.schedule(&agents);
        let peer = inbox(&jobs, 2);
        assert!(
            peer["participants"][0]["contact"]
                .as_str()
                .unwrap()
                .contains(limit)
        );
        assert!(!peer.to_string().contains("话题"));
        t.send_user("补充".into()).unwrap();
        call(
            &mut t,
            jobs[0].ticket,
            json!({"action":"direct","to":1,"text":"结果"}),
        );
        let host = inbox(&t.schedule(&agents), HOST);
        assert_eq!(
            host["participants"][0],
            json!({"id":0,"name":user,"user":true})
        );
        assert_eq!(host["participants"].as_array().unwrap().len(), 3);
        assert_eq!(host["new_messages"][0]["room"], MAIN);
        assert_eq!(host["new_messages"][1]["room"], 1);
        assert!(!host.to_string().contains("用户原话"));
    }
}

#[test]
fn direct_messages_include_only_the_pair_and_refresh_public_cards_each_turn() {
    let mut agents = team();
    agents[0].intro = "公开介绍\nI coordinate reviews.".into();
    agents[0].model = "private-model".into();
    agents[0].cwd = "/private-workspace".into();
    agents[1].intro.clear();
    let (mut t, host) = start();
    call(
        &mut t,
        host,
        json!({"action":"create","title":"别的群","members":[2,3]}),
    );
    call(
        &mut t,
        host,
        json!({"action":"direct","to":2,"text":"核对"}),
    );
    let first = t.schedule(&agents);
    let input = inbox(&first, 2);
    assert_eq!(input["self_id"], 2);
    assert_eq!(
        input["rooms"],
        json!([{"id":2,"group":false,"members":[1,2],"title":"","closed":false}])
    );
    assert_eq!(
        input["participants"],
        json!([
            {"id":1,"name":"成员1","intro":"公开介绍\nI coordinate reviews.","manager":true},
            {"id":2,"name":"成员2","intro":"","manager":false}
        ])
    );
    for hidden in [
        "private-model",
        "private-workspace",
        "不可公开",
        "别的群",
        "用户原话",
        "成员3",
    ] {
        assert!(!first[0].input.contains(hidden));
    }
    let dev = first[0].ticket;
    let history = t
        .handle(
            &agents,
            dev,
            Request::History {
                room: Some(2),
                before: None,
            },
        )
        .unwrap();
    assert_eq!(history["rooms"], input["rooms"]);
    assert_eq!(history["participants"], input["participants"]);
    assert_eq!(history["messages"], input["new_messages"]);
    t.finish(&agents, dev, Ok(String::new()));
    agents[0].intro = "更新过的名片".into();
    call(
        &mut t,
        host,
        json!({"action":"direct","to":2,"text":"再核对"}),
    );
    let second = inbox(&t.schedule(&agents), 2);
    assert_eq!(second["participants"][0]["intro"], "更新过的名片");
    assert_eq!(
        input["participants"][0]["intro"],
        "公开介绍\nI coordinate reviews."
    );
    assert!(!serde_json::to_string(&t).unwrap().contains("名片"));
}

#[test]
fn queued_messages_distinguish_original_audiences_from_current_members() {
    let (mut t, host) = start();
    call(
        &mut t,
        host,
        json!({"action":"create","title":"相册","members":[2,3]}),
    );
    call(
        &mut t,
        host,
        json!({"action":"post","room":1,"text":"开始"}),
    );
    let jobs = t.schedule(&team());
    let (dev, qa) = (jobs[0].ticket, jobs[1].ticket);
    let reply = call(
        &mut t,
        qa,
        json!({"action":"post","room":1,"text":"旧结论","mention":[2]}),
    );
    call(&mut t, qa, json!({"action":"leave","room":1}));
    t.finish(&team(), dev, Ok(String::new()));
    let next = t.schedule(&team());
    let sent = inbox(&next, 2);
    assert_eq!(sent["new_messages"][0]["audience"], json!([1, 2, 3]));
    assert_eq!(sent["rooms"][0]["members"], json!([1, 2]));
    assert_eq!(sent["participants"][2]["id"], 3);

    call(
        &mut t,
        host,
        json!({"action":"post","room":1,"text":"请复核","quote":reply["message"]}),
    );
    call(
        &mut t,
        host,
        json!({"action":"invite","room":1,"members":[4]}),
    );
    call(
        &mut t,
        host,
        json!({"action":"post","room":1,"text":"欢迎","mention":[4]}),
    );
    call(&mut t, host, json!({"action":"dissolve","room":1}));
    t.finish(&team(), next[0].ticket, Ok(String::new()));
    let jobs = t.schedule(&team());
    let current = inbox(&jobs, 2);
    assert_eq!(current["rooms"][0]["closed"], true);
    assert_eq!(current["rooms"][0]["members"], json!([1, 2, 4]));
    assert_eq!(current["new_messages"][0]["audience"], json!([1, 2]));
    assert_eq!(current["new_messages"][0]["quote"]["from_id"], 3);
    assert_eq!(current["participants"][2], team()[2].public());
    assert_eq!(current["participants"][3], team()[3].public());
    let joined = inbox(&jobs, 4);
    assert_eq!(joined["new_messages"].as_array().unwrap().len(), 1);
    assert!(!joined.to_string().contains("旧结论"));
    assert!(!joined.to_string().contains("成员3"));
}

#[test]
fn former_members_keep_message_context_without_learning_later_group_changes() {
    let (mut t, host) = start();
    call(
        &mut t,
        host,
        json!({"action":"create","title":"原群","members":[2,3]}),
    );
    call(
        &mut t,
        host,
        json!({"action":"post","room":1,"text":"开始"}),
    );
    let dev = t.schedule(&team())[0].ticket;
    call(
        &mut t,
        host,
        json!({"action":"post","room":1,"text":"退出前","mention":[3]}),
    );
    call(&mut t, dev, json!({"action":"leave","room":1}));
    call(
        &mut t,
        host,
        json!({"action":"invite","room":1,"members":[4]}),
    );
    call(
        &mut t,
        host,
        json!({"action":"post","room":1,"text":"退出后"}),
    );
    call(&mut t, host, json!({"action":"dissolve","room":1}));
    t.finish(&team(), dev, Ok(String::new()));
    let jobs = t.schedule(&team());
    let history = call(&mut t, jobs[0].ticket, json!({"action":"history","room":1}));
    let batch = inbox(&jobs, 2);
    assert_eq!(batch["new_messages"][0]["audience"], json!([1, 2, 3]));
    assert_eq!(batch["new_messages"][0]["text"], "退出前");
    for v in [batch, history] {
        assert_eq!(
            v["rooms"],
            json!([{"id":1,"group":true,"title":"原群","left":true}])
        );
        assert_eq!(v["participants"].as_array().unwrap().len(), 3);
        assert!(!v.to_string().contains("退出后"));
        assert!(!v.to_string().contains("成员4"));
    }
}
