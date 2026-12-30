//! Exercise isolated detection through the same executable as the live session.
use super::*;

pub(super) fn checked(kind: Kind, result: &str) -> (tempfile::TempDir, Runtime) {
    let (dir, mut r) = with_engine(kind);
    let program = script_path(dir.path(), kind.program());
    fs::copy(fixture("instruction_probe.py"), &program).unwrap();
    set_result(dir.path(), result);
    let mut agent = r.profile().agents[0].clone();
    agent.engine.path = program;
    r.save_agent(agent).unwrap();
    (dir, r)
}

fn set_result(dir: &Path, result: &str) {
    fs::write(
        dir.join("check.json"),
        json!({"adapter":fixture("adapters.py"),"result":result}).to_string(),
    )
    .unwrap();
}

fn checks(dir: &Path) -> Vec<Value> {
    fs::read_to_string(dir.join("checks.jsonl"))
        .unwrap_or_default()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect()
}

fn events(dir: &Path) -> Vec<String> {
    checks(dir)
        .iter()
        .map(|item| {
            assert!(
                !Path::new(item["root"].as_str().unwrap()).exists(),
                "{item}"
            );
            item["event"].as_str().unwrap().to_owned()
        })
        .collect()
}

fn evidence(r: &Runtime, id: Id) -> &str {
    r.chats()[&id]
        .entries
        .iter()
        .rev()
        .find_map(|e| match &e.body {
            Body::Work { action, .. }
                if matches!(action.title.as_str(), "工作指令" | "Work instructions") =>
            {
                Some(action.detail.as_str())
            }
            _ => None,
        })
        .unwrap()
}

#[test]
fn current_handshake_wins_and_binary_or_version_changes_force_a_new_check() {
    let (dir, mut r) = checked(Kind::OpenCode, "read");
    let root = dir.path();
    Language::Zh.activate();
    let mut case = json!({"name":"OpenCode","version":"3.1.0-dev","standard":{}});
    let id = check_turn(&mut r, 0, case.clone(), Mode::Acp, "standard");
    assert!(events(root).is_empty());
    case["standard"] = Value::Null;
    check_turn(&mut r, id, case.clone(), Mode::OpenCode, "startup");
    assert!(evidence(&r, id).contains("读取了本机测试指令"));
    let initial = ["debug", "acp", "callback"];
    assert_eq!(events(root), initial);
    drop(r);
    let mut r = Runtime::open(root).unwrap();
    Language::En.activate();
    check_turn(&mut r, id, case.clone(), Mode::OpenCode, "startup");
    assert_eq!(events(root), initial);
    // A known release that discards the file must not use its version fallback.
    set_result(root, "unrecognized");
    case["version"] = json!("2.6.7");
    check_turn(&mut r, id, case.clone(), Mode::Inline, "user");
    assert!(evidence(&r, id).contains("did not support"));
    assert_eq!(&events(root)[3..], ["debug"]);
    // Replace the launcher in place, with the same version and file contents.
    let next = root.join("next");
    fs::copy(fixture("instruction_probe.py"), &next).unwrap();
    fs::rename(&next, &r.profile().agents[0].engine.path).unwrap();
    set_result(root, "config");
    check_turn(&mut r, id, case.clone(), Mode::OpenCode, "startup");
    assert!(evidence(&r, id).contains("recognized the test file"));
    assert_eq!(&events(root)[4..], ["debug", "acp"]);
    fs::write(root.join("package.json"), r#"{"version":"4.0.0"}"#).unwrap();
    check_turn(&mut r, id, case.clone(), Mode::OpenCode, "startup");
    assert_eq!(&events(root)[6..], ["debug", "acp"]);
    case["standard"] = json!({});
    check_turn(&mut r, id, case, Mode::Acp, "standard");
    assert_eq!(events(root).len(), 8);
}

#[test]
fn inconclusive_checks_keep_version_fallback_and_report_uncertainty() {
    let (dir, mut r) = checked(Kind::OpenCode, "unknown");
    Language::En.activate();
    let mut case = json!({"name":"OpenCode","version":"2.6.7"});
    let id = check_turn(&mut r, 0, case.clone(), Mode::OpenCode, "startup");
    assert!(evidence(&r, id).contains("inconclusive"));
    case["version"] = json!("unknown");
    check_turn(&mut r, id, case, Mode::Inline, "user");
    assert!(evidence(&r, id).contains("inconclusive"));
    assert_eq!(events(dir.path()), ["debug", "acp", "debug", "acp"]);
}

#[test]
fn controlled_file_reads_and_prompt_counts_override_release_ranges() {
    for (kind, result, expected) in [
        (Kind::Claude, "file", vec!["missing", "valid"]),
        (Kind::OpenClaude, "file", vec!["missing", "valid"]),
        (Kind::MiniMax, "file", vec!["missing", "valid"]),
        (Kind::Kimi, "file", vec!["missing", "valid"]),
        (Kind::Omp, "file", vec!["extension", "missing", "valid"]),
        (Kind::Omp, "1", vec!["extension"]),
        (Kind::Pi, "1", vec!["extension"]),
    ] {
        let (dir, mut r) = checked(kind, result);
        Language::En.activate();
        let case = if kind.protocol() == Protocol::Acp {
            json!({"name":kind.program(), "version":"dev"})
        } else {
            json!({"old_cli":false})
        };
        let mode = if kind == Kind::Kimi {
            Mode::KimiAgent
        } else {
            Mode::AppendFile
        };
        let id = check_turn(&mut r, 0, case, mode, "startup");
        assert_eq!(events(dir.path()), expected, "{kind:?}");
        let reason = if result == "1" {
            "appeared once"
        } else {
            "rejected a missing file"
        };
        assert!(
            evidence(&r, id).contains(reason),
            "{kind:?} {}",
            evidence(&r, id)
        );
    }
    for (kind, result) in [
        (Kind::Pi, "0"),
        (Kind::Omp, "3"),
        (Kind::Claude, "rejected"),
        (Kind::MiniMax, "rejected"),
    ] {
        let (dir, mut r) = checked(kind, result);
        let case = match kind {
            Kind::MiniMax => json!({"name":"mcode","version":"0.6.3"}),
            Kind::Omp => json!({"name":"omp","version":"19.8.14"}),
            _ => json!({"old_cli":false}),
        };
        check_turn(&mut r, 0, case, Mode::Inline, "user");
        assert_eq!(events(dir.path()).len(), 1);
    }
    let (dir, mut r) = checked(Kind::OpenClaude, "other");
    Language::En.activate();
    let id = check_turn(
        &mut r,
        0,
        json!({"old_cli":false}),
        Mode::AppendFile,
        "startup",
    );
    assert_eq!(events(dir.path()), ["other"]);
    assert!(evidence(&r, id).contains("inconclusive"));
}

#[test]
fn a_rejected_launch_invalidates_the_previous_positive_observation() {
    let (dir, mut r) = checked(Kind::MiniMax, "file");
    let mut case = json!({"name":"mcode", "version":"dev", "old_cli":true});
    let id = check_turn(&mut r, 0, case.clone(), Mode::Inline, "user");
    assert_eq!(events(dir.path()), ["missing", "valid"]);
    case["old_cli"] = json!(false);
    set_result(dir.path(), "rejected");
    check_turn(&mut r, id, case, Mode::Inline, "user");
    assert_eq!(events(dir.path()), ["missing", "valid", "rejected"]);
}

#[test]
fn codex_schema_and_explicit_rejection_select_one_channel_for_the_thread() {
    for (schema, reject, mode) in [
        ("schema", false, Mode::Developer),
        ("omitted", false, Mode::Inline),
        ("fifo", false, Mode::Developer),
        ("schema", true, Mode::Inline),
    ] {
        let (dir, mut r) = checked(Kind::Codex, schema);
        Language::En.activate();
        let mut case = json!({"codex":true});
        if reject {
            case["reject"] = json!("unknown field developerInstructions");
        }
        let inline = mode == Mode::Inline;
        let id = check_turn(
            &mut r,
            0,
            case.clone(),
            mode,
            if inline { "user" } else { "developer" },
        );
        if schema == "fifo" {
            assert!(evidence(&r, id).contains("inconclusive"));
        }
        check_turn(&mut r, id, case, mode, if inline { "user" } else { "" });
        assert_eq!(events(dir.path()), ["schema"]);
        assert_eq!(records(&r).len(), if reject { 3 } else { 2 });
    }
}

#[test]
fn kimi_accepting_a_nonexistent_agent_file_does_not_confirm_support() {
    let (dir, mut r) = checked(Kind::Kimi, "ignored");
    Language::En.activate();
    let case = json!({"name":"Kimi Code CLI","version":"2.11.0"});
    let id = check_turn(&mut r, 0, case.clone(), Mode::Inline, "user");
    assert!(evidence(&r, id).contains("inconclusive"));
    check_turn(&mut r, id, case, Mode::Inline, "user");
    assert_eq!(events(dir.path()), ["ignored"]);
}

#[test]
fn kimi_waits_for_slow_tool_discovery_before_submitting_once() {
    let (_dir, mut r) = checked(Kind::Kimi, "file");
    let wait = std::env::var("KIMI_MCP_STARTUP_WAIT_MS").unwrap_or_else(|_| "5000".into());
    let case =
        json!({"name":"Kimi Code CLI","version":"dev","slow_tools":true,"startup_wait":wait});
    check_turn(&mut r, 0, case, Mode::KimiAgent, "startup");
}

#[test]
fn only_a_checked_kimi_binding_survives_as_a_separate_channel() {
    for verified in [true, false] {
        let (dir, mut r) = checked(Kind::Kimi, "file");
        let case = json!({"name":"Kimi Code CLI","version":"dev"});
        let id = check_turn(&mut r, 0, case.clone(), Mode::KimiAgent, "startup");
        drop(r);
        if !verified {
            let store = together::store::Store::open(dir.path()).unwrap();
            let mut task = store.load().unwrap().1.remove(&id).unwrap();
            task.members.get_mut(&HOST).unwrap().instruction_mode =
                Some(serde_json::from_value(json!("kimi_agent")).unwrap());
            store.task(&task).unwrap();
        }
        let mut r = Runtime::open(dir.path()).unwrap();
        if verified {
            check_turn(&mut r, id, case, Mode::KimiAgent, "");
        } else {
            check_turn(&mut r, id, case, Mode::Inline, "user");
        }
        assert_eq!(records(&r).last().unwrap()["method"], "session/resume");
        assert_eq!(events(dir.path()), ["missing", "valid"]);
    }
}

#[test]
fn a_field_length_error_must_not_retry_with_different_instructions() {
    let (dir, mut r) = checked(Kind::Codex, "schema");
    scenario(
        &r,
        json!({"codex":true,"reject":"developerInstructions exceeds the maximum length"}),
    );
    let id = turn(&mut r, 0);
    assert!(answers(&r.chats()[&id]).is_empty());
    assert_eq!(records(&r), [json!({"rejected":"thread/start"})]);
    assert_eq!(events(dir.path()), ["schema"]);
}

#[test]
fn pi_checks_the_restored_session_before_sending_and_ignores_stale_reports() {
    let (dir, mut r) = checked(Kind::Pi, "1");
    Language::En.activate();
    let id = check_turn(&mut r, 0, json!({"count":1}), Mode::AppendFile, "startup");
    assert!(evidence(&r, id).contains("this session's system prompt"));
    check_turn(
        &mut r,
        id,
        json!({"count":0,"report_id":"other"}),
        Mode::AppendFile,
        "startup",
    );
    check_turn(&mut r, id, json!({"count":0}), Mode::Inline, "user");
    assert!(evidence(&r, id).contains("zero or multiple"));
    check_turn(&mut r, id, json!({"count":1}), Mode::AppendFile, "startup");
    assert_eq!(events(dir.path()), ["extension"]);
}

#[test]
fn goose_uses_its_own_reply_even_without_a_release_number() {
    let (dir, mut r) = checked(Kind::Goose, "unknown");
    let mut case = json!({"name":"goose","version":"nightly"});
    let id = check_turn(&mut r, 0, case.clone(), Mode::Goose, "extension");
    case["no_goose"] = json!(true);
    check_turn(&mut r, id, case, Mode::Inline, "user");
    assert!(events(dir.path()).is_empty());
}

#[test]
fn cancellation_stops_the_check_before_submission_and_leaves_no_cache_entry() {
    let (dir, mut r) = checked(Kind::OpenCode, "hang");
    let case = json!({"name":"OpenCode","version":"dev"});
    scenario(&r, case.clone());
    let id = r.send(0, "secret_input".into()).unwrap();
    wait(&mut r, |_| !checks(dir.path()).is_empty());
    let start = Instant::now();
    r.stop(id);
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    assert!(start.elapsed() < Duration::from_secs(4));
    assert_eq!(events(dir.path()), ["hanging"]);
    assert!(!r.profile().agents[0].cwd.join("routing.jsonl").exists());
    set_result(dir.path(), "read");
    check_turn(&mut r, id, case, Mode::OpenCode, "startup");
    assert_eq!(events(dir.path()), ["hanging", "debug", "acp", "callback"]);
}

#[test]
fn a_timeout_keeps_the_compatibility_rule_without_leaving_a_running_check() {
    let (dir, mut r) = checked(Kind::OpenCode, "hang");
    Language::En.activate();
    let start = Instant::now();
    let id = check_turn(
        &mut r,
        0,
        json!({"name":"OpenCode","version":"2.6.7"}),
        Mode::OpenCode,
        "startup",
    );
    assert!(start.elapsed() < Duration::from_secs(20));
    assert!(evidence(&r, id).contains("inconclusive"));
    assert_eq!(events(dir.path()), ["hanging"]);
}

#[test]
fn replacing_the_program_during_a_check_stops_before_any_submission() {
    let (dir, mut r) = checked(Kind::OpenCode, "pause");
    let case = json!({"name":"OpenCode","version":"dev"});
    scenario(&r, case.clone());
    let id = r.send(0, "secret_input".into()).unwrap();
    wait(&mut r, |_| !checks(dir.path()).is_empty());
    let replacement = dir.path().join("replacement");
    fs::copy(fixture("instruction_probe.py"), &replacement).unwrap();
    fs::rename(replacement, &r.profile().agents[0].engine.path).unwrap();
    fs::write(dir.path().join("release"), "").unwrap();
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    assert!(!r.profile().agents[0].cwd.join("routing.jsonl").exists());
    assert!(answers(&r.chats()[&id]).is_empty());
    set_result(dir.path(), "read");
    check_turn(&mut r, id, case, Mode::OpenCode, "startup");
    assert!(events(dir.path()).ends_with(&["debug".into(), "acp".into(), "callback".into()]));
}

#[test]
fn concurrent_tasks_share_only_the_capability_check() {
    let (dir, mut r) = checked(Kind::OpenCode, "read");
    scenario(&r, json!({"name":"OpenCode","version":"dev"}));
    let first = r.send(0, "first".into()).unwrap();
    let second = r.send(0, "second".into()).unwrap();
    wait(&mut r, |r| {
        [first, second].iter().all(|id| r.chats()[id].active() == 0)
    });
    for id in [first, second] {
        assert_eq!(answers(&r.chats()[&id]), ["ready"]);
        assert_eq!(
            r.chats()[&id].members[&HOST].instruction_mode,
            Some(Mode::OpenCode)
        );
    }
    let logs = records(&r);
    assert_eq!(logs.iter().filter(|v| v.get("user").is_some()).count(), 2);
    assert_eq!(events(dir.path()), ["debug", "acp", "callback"]);
}

#[test]
#[ignore = "set TOGETHER_TEST_CLI to an absolute path. Only the isolated check launches it"]
fn installed_file_option() {
    let program = std::path::PathBuf::from(std::env::var_os("TOGETHER_TEST_CLI").unwrap());
    assert!(program.is_absolute() && program.is_file());
    let kind = [
        Kind::MiniMax,
        Kind::Omp,
        Kind::Claude,
        Kind::OpenClaude,
        Kind::Pi,
    ]
    .into_iter()
    .find(|k| {
        k.programs().iter().any(|name| {
            program.ends_with(name)
                || cfg!(windows)
                    && program
                        .file_stem()
                        .is_some_and(|s| s.eq_ignore_ascii_case(name))
        })
    })
    .unwrap();
    let (dir, mut r) = checked(kind, "installed");
    fs::write(
        dir.path().join("check.json"),
        json!({"adapter":fixture("adapters.py"),"result":"installed","program":program})
            .to_string(),
    )
    .unwrap();
    Language::En.activate();
    scenario(
        &r,
        if kind.protocol() == Protocol::Acp {
            json!({"name":kind.program(),"version":"dev"})
        } else {
            json!({"old_cli":false})
        },
    );
    let id = turn(&mut r, 0);
    assert_eq!(answers(&r.chats()[&id]), ["ready"]);
    let reason = evidence(&r, id);
    eprintln!("{kind:?} {reason}");
    assert!(
        reason.contains("appeared once") || reason.contains("rejected a missing file"),
        "{reason}"
    );
}
