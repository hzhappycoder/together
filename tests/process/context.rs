use super::*;
use serde_json::{Value, json};
use std::fs;
use together::i18n::Language;

fn group(engine: Engine) -> (tempfile::TempDir, Runtime) {
    let (dir, mut r) = setup();
    let mut agent = r.profile().agents[0].clone();
    agent.instruction = "private-host".into();
    agent.intro = "协调评审".into();
    r.save_agent(agent).unwrap();
    let mut agent = r.profile().agents[1].clone();
    agent.engine = engine;
    agent.instruction = "private-reviewer".into();
    agent.intro = "Review photo counts".into();
    r.save_agent(agent).unwrap();
    let limited = Agent {
        name: "测试".into(),
        intro: "覆盖边界条件".into(),
        instruction: "private-qa".into(),
        engine: Engine {
            kind: Kind::Continue,
            path: fixture("adapters.py"),
        },
        ..Agent::default()
    };
    r.save_agent(limited).unwrap();
    fs::write(r.profile().agents[2].cwd.join("mode"), "group-context").unwrap();
    (dir, r)
}

fn post(r: &mut Runtime, id: Id) -> Id {
    let id = r.send(id, "start-group".into()).unwrap();
    wait(r, |r| r.chats()[&id].active() == 0);
    let t = &r.chats()[&id];
    assert_eq!(t.members.len(), 3, "{t:?}");
    assert!(t.members.values().all(|m| m.error.is_empty()), "{t:?}");
    assert!(t.rooms.iter().all(|r| r.group));
    assert!(
        !t.entries
            .iter()
            .filter_map(Entry::chat)
            .any(|m| m.text == "unsent")
    );
    id
}

fn check_group(batch: &Value, actor: Id, room: Id) {
    assert_eq!(batch["self_id"], actor);
    assert_eq!(
        batch["rooms"],
        json!([{
            "id":room,"group":true,"title":"相册 · Review","members":[1,2,3],"closed":false
        }])
    );
    let message = &batch["new_messages"][0];
    assert_eq!(message["room"], room);
    assert_eq!(message["text"], "请核对照片数量");
    assert_eq!(message["mention"], json!([2]));
    let cards = batch["participants"].as_array().unwrap();
    assert_eq!(cards.len(), 3);
    assert_eq!(cards[0]["manager"], true);
    assert_eq!(cards[0]["intro"], "协调评审");
    assert_eq!(cards[1]["intro"], "Review photo counts");
    assert_eq!(cards[2]["intro"], "覆盖边界条件");
    assert!(!batch.to_string().contains("private-"));
}

#[test]
fn group_cards_reach_acp_and_chat_only_agents_across_language_switch_and_restart() {
    let (dir, mut r) = group(Engine {
        kind: Kind::OpenCode,
        path: fixture("adapters.py"),
    });
    let reviewer = &r.profile().agents[1].cwd;
    fs::write(
        reviewer.join("scenario.json"),
        json!({"name":"OpenCode","version":"2.6.7","standard":{}}).to_string(),
    )
    .unwrap();
    let mut id = 0;
    for (room, lang, hint, restriction) in [
        (1, Language::Zh, "公开名片", "无法主动发起对话"),
        (2, Language::En, "public cards", "cannot initiate chats"),
    ] {
        r.set_language(lang).unwrap();
        r.profile().language.activate();
        id = post(&mut r, id);
        let last = |index: usize| -> Value {
            let log =
                fs::read_to_string(r.profile().agents[index].cwd.join("routing.jsonl")).unwrap();
            serde_json::from_str(log.lines().last().unwrap()).unwrap()
        };
        let acp = last(1);
        let instructions = acp["standard"].as_str().unwrap();
        assert!(instructions.contains(hint) && instructions.contains("private-reviewer"));
        assert!(!instructions.contains("协调评审") && !instructions.contains("相册"));
        let batch = serde_json::from_str(acp["user"].as_str().unwrap()).unwrap();
        check_group(&batch, 2, room);
        assert!(
            batch["participants"][2]["contact"]
                .as_str()
                .unwrap()
                .contains(restriction)
        );
        check_group(&last(2)["user"], 3, room);
        drop(r);
        r = Runtime::open(dir.path()).unwrap();
        assert_eq!(r.profile().language, lang);
        assert_eq!(r.chats()[&id].members[&2].session.as_deref(), Some("saved"));
    }
}

#[test]
#[ignore = "requires installed codex and python3, uses isolated loopback provider"]
fn group_cards_reach_codex_local_provider_before_any_tool_call() {
    let (_dir, mut r) = group(Engine {
        kind: Kind::Codex,
        path: fixture("local_codex.py"),
    });
    post(&mut r, 0);
    let log = fs::read_to_string(r.profile().agents[1].cwd.join("protocol.jsonl")).unwrap();
    let request: Value = serde_json::from_str(log.lines().next().unwrap()).unwrap();
    let history = request["history"].as_array().unwrap();
    let user = history.iter().rev().find(|m| m["role"] == "user").unwrap();
    let batch = serde_json::from_str(user["content"][0]["text"].as_str().unwrap()).unwrap();
    check_group(&batch, 2, 1);
    assert!(history.iter().all(|m| m["type"] != "function_call_output"));
}
