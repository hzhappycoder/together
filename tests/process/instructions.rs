mod detection;

use super::{
    adapters::{prepared, turn},
    *,
};
use serde_json::{Value, json};
use std::{fs, path::Path};
use together::{domain::InstructionMode as Mode, i18n::Language};

fn with_engine(kind: Kind) -> (tempfile::TempDir, Runtime) {
    let (dir, mut r) = prepared(kind, "normal");
    let mut agent = r.profile().agents[0].clone();
    agent.instruction = "ROLE_345".into();
    agent.connection = Connection::Fixed;
    r.save_agent(agent).unwrap();
    (dir, r)
}

fn scenario(r: &Runtime, case: Value) {
    fs::write(
        r.profile().agents[0].cwd.join("scenario.json"),
        case.to_string(),
    )
    .unwrap();
}

fn records(r: &Runtime) -> Vec<Value> {
    fs::read_to_string(r.profile().agents[0].cwd.join("routing.jsonl"))
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect()
}

fn check_turn(r: &mut Runtime, id: Id, case: Value, mode: Mode, channel: &str) -> Id {
    scenario(r, case);
    let count = r.chats().get(&id).map_or(0, |t| answers(t).len());
    let id = turn(r, id);
    let task = &r.chats()[&id];
    assert_eq!(answers(task).len(), count + 1, "{task:?}");
    assert_eq!(task.members[&HOST].instruction_mode, Some(mode));
    assert!(!serde_json::to_string(task).unwrap().contains("ROLE_345"));
    let logs = records(r);
    let last = logs.last().unwrap();
    assert_eq!(
        logs.iter().filter(|m| m.get("user").is_some()).count(),
        count + 1
    );
    assert_eq!(
        last.to_string().matches("ROLE_345").count(),
        usize::from(!channel.is_empty()),
        "{last}"
    );
    if !channel.is_empty() {
        assert!(
            last[channel].as_str().unwrap().contains("ROLE_345"),
            "{last}"
        );
    }
    let user = last["user"].as_str().unwrap();
    let batch = if mode == Mode::Inline {
        user.rsplit_once("\n\n").unwrap().1
    } else {
        user
    };
    assert_eq!(
        serde_json::from_str::<Value>(batch).unwrap()["new_messages"][0]["text"],
        "secret_input"
    );
    assert_eq!(last.to_string().matches("secret_input").count(), 1);
    for path in logs.iter().filter_map(|m| m["file"].as_str()) {
        assert!(!Path::new(path).exists());
    }
    id
}

#[test]
fn opencode_negotiates_each_time_including_after_restart() {
    let (dir, mut r) = with_engine(Kind::OpenCode);
    Language::Zh.activate();
    let current = json!({"name":"OpenCode","version":"2.6.7","load":true});
    let mut capable = current.clone();
    capable["standard"] = json!({});
    let id = check_turn(&mut r, 0, capable, Mode::Acp, "standard");
    let logs = records(&r);
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0]["method"], "session/new");
    check_turn(&mut r, id, current.clone(), Mode::OpenCode, "startup");
    let logs = records(&r);
    assert_eq!(logs[2]["method"], "session/load");
    let first_file = logs[1]["file"].clone();
    assert!(first_file.is_string());
    drop(r);
    let mut r = Runtime::open(dir.path()).unwrap();
    assert_eq!(
        r.chats()[&id].members[&HOST].instruction_mode,
        Some(Mode::OpenCode)
    );
    check_turn(&mut r, id, current, Mode::OpenCode, "startup");
    assert_eq!(records(&r)[3]["file"], first_file);
    Language::En.activate();
    check_turn(
        &mut r,
        id,
        json!({"name":"OpenCode","version":"2.3.1","standard":false}),
        Mode::Inline,
        "user",
    );
    check_turn(
        &mut r,
        id,
        json!({"name":"OpenCode","version":"dev","standard":{"mode":{"override":{}}}}),
        Mode::Acp,
        "standard",
    );
    let logs = records(&r);
    let last = logs.last().unwrap();
    assert_eq!(last["method"], "session/resume");
    assert!(last["standard"].as_str().unwrap().contains("Your name is"));
    let entries: Vec<_> = r.chats()[&id]
        .entries
        .iter()
        .filter_map(|e| match &e.body {
            Body::Work { action, .. }
                if matches!(action.title.as_str(), "Work instructions" | "工作指令") =>
            {
                Some(action.title.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        entries,
        [
            "工作指令",
            "工作指令",
            "Work instructions",
            "Work instructions"
        ]
    );
}

#[test]
fn unsupported_session_field_can_fall_back_but_turn_errors_never_replay() {
    let (_dir, mut r) = with_engine(Kind::OpenCode);
    let mut case = json!({"name":"OpenCode","version":"2.6.7","standard":{}});
    let id = check_turn(&mut r, 0, case.clone(), Mode::Acp, "standard");
    case["reject"] = json!("Unsupported systemPrompt field");
    check_turn(&mut r, id, case.clone(), Mode::OpenCode, "startup");
    assert_eq!(records(&r)[1]["rejected"], "session/resume");
    case["reject"] = Value::Null;
    case["fail_turn"] = json!(true);
    scenario(&r, case);
    turn(&mut r, id);
    assert_eq!(answers(&r.chats()[&id]).len(), 2);
    assert_eq!(records(&r).len(), 5);
    assert_eq!(
        r.chats()[&id].members[&HOST].session.as_deref(),
        Some("saved")
    );
}

#[test]
fn only_explicit_capabilities_or_recognized_builds_get_a_separate_prompt() {
    for (name, version) in [
        ("OpenCode", "3.0.0"),
        ("OpenCode", "2.9.0-beta.1"),
        ("fork", "2.6.7"),
    ] {
        let (_dir, mut r) = with_engine(Kind::OpenCode);
        check_turn(
            &mut r,
            0,
            json!({"name":name,"version":version,"standard":true}),
            Mode::Inline,
            "user",
        );
        assert_eq!(records(&r).len(), 1);
    }
    let (_dir, mut r) = with_engine(Kind::Gemini);
    let mut case = json!({"name":"Gemini","version":"dev","standard":{}});
    let id = check_turn(&mut r, 0, case.clone(), Mode::Acp, "standard");
    case["reject"] = json!("unknown parameter systemPrompt");
    check_turn(&mut r, id, case.clone(), Mode::Inline, "user");
    assert_eq!(records(&r)[1]["rejected"], "session/resume");
    case["reject"] = json!("Authentication required for systemPrompt");
    scenario(&r, case);
    turn(&mut r, id);
    assert_eq!(records(&r).len(), 4);
    assert_eq!(
        r.chats()[&id].members[&HOST].session.as_deref(),
        Some("saved")
    );
    assert_eq!(answers(&r.chats()[&id]).len(), 2);
}

#[test]
fn native_file_options_and_old_clients() {
    for (kind, flag) in [
        (Kind::Claude, "--append-system-prompt-file"),
        (Kind::OpenClaude, "--append-system-prompt-file"),
        (Kind::Pi, "--append-system-prompt"),
    ] {
        let (_dir, mut r) = with_engine(kind);
        let case = json!({"old_cli":false});
        let id = check_turn(&mut r, 0, case.clone(), Mode::AppendFile, "startup");
        check_turn(&mut r, id, case, Mode::AppendFile, "startup");
        assert_eq!(records(&r)[0]["flag"], flag);
        let (_dir, mut r) = with_engine(kind);
        let id = check_turn(&mut r, 0, json!({"old_cli":true}), Mode::Inline, "user");
        if kind != Kind::Pi {
            // The old session's snapshot does not contain separate work instructions.
            check_turn(&mut r, id, json!({"old_cli":false}), Mode::Inline, "user");
        }
    }
}

#[test]
fn acp_launch_options_kimi_binding_and_goose_extension() {
    for (kind, version, flag) in [
        (Kind::MiniMax, "0.6.3", "--append-system-prompt-file"),
        (Kind::Omp, "19.8.14", "--append-system-prompt"),
        (Kind::Kimi, "dev", "--agent-file"),
    ] {
        let (_dir, mut r) = if kind == Kind::Kimi {
            detection::checked(kind, "file")
        } else {
            with_engine(kind)
        };
        let mut case = json!({"name":format!("{kind:?}"),"version":version});
        let mode = if kind == Kind::Kimi {
            Mode::KimiAgent
        } else {
            Mode::AppendFile
        };
        let id = check_turn(&mut r, 0, case.clone(), mode, "startup");
        let logs = records(&r);
        assert_eq!(logs[0]["flag"], flag);
        if kind == Kind::Kimi {
            assert!(
                logs[1]["startup"]
                    .as_str()
                    .unwrap()
                    .contains("${base_prompt}")
            );
            case["standard"] = json!({});
            check_turn(&mut r, id, case, mode, "");
            assert_eq!(records(&r).len(), 3);
        } else {
            case["old_cli"] = json!(true);
            check_turn(&mut r, id, case, Mode::Inline, "user");
        }
    }
    let (_dir, mut r) = with_engine(Kind::Goose);
    let mut case = json!({"name":"goose","version":"1.33.0"});
    let id = check_turn(&mut r, 0, case.clone(), Mode::Goose, "extension");
    case["no_goose"] = json!(true);
    check_turn(&mut r, id, case, Mode::Inline, "user");
}

#[test]
fn concurrent_members_share_a_workspace_but_never_instruction_files() {
    let (_dir, mut r) = with_engine(Kind::OpenCode);
    let workspace = r.profile().agents[0].cwd.clone();
    let mut agent = r.profile().agents[1].clone();
    agent.cwd = workspace.clone();
    agent.engine = r.profile().agents[0].engine.clone();
    agent.instruction = "ROLE_678".into();
    r.save_agent(agent).unwrap();
    scenario(
        &r,
        json!({"name":"OpenCode","version":"2.3.2","share_workspace":true}),
    );
    let id = r.send(0, "secret_input".into()).unwrap();
    wait(&mut r, |r| {
        workspace.join("active").is_file() || r.chats()[&id].active() == 0
    });
    assert_eq!(r.chats()[&id].active(), 2, "{:?}", r.chats()[&id]);
    let logs = records(&r);
    let paths: Vec<_> = logs
        .iter()
        .filter_map(|m| m["file"].as_str())
        .map(Path::new)
        .collect();
    assert_eq!(paths.len(), 2);
    assert_ne!(paths[0], paths[1]);
    for (path, marker) in paths.iter().zip(["ROLE_345", "ROLE_678"]) {
        let text = fs::read_to_string(path).unwrap();
        assert!(text.contains(marker));
        assert_eq!(text.matches("ROLE_").count(), 1);
        assert!(!text.contains("secret_input") && !text.contains("check_672"));
    }
    r.stop(id);
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    assert!(paths.iter().all(|p| !p.parent().unwrap().exists()));
    assert!(!workspace.join("together.md").exists());
    assert_eq!(records(&r).len(), 4);
}
