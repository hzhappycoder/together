use super::*;
use std::fs;
use together::i18n::Language;

pub(super) fn prepared(kind: Kind, mode: &str) -> (tempfile::TempDir, Runtime) {
    let (dir, mut r) = setup();
    let mut a = r.profile().agents[0].clone();
    a.effort.clear();
    a.engine = Engine {
        kind,
        path: fixture("adapters.py"),
    };
    fs::write(a.cwd.join("mode"), mode).unwrap();
    r.save_agent(a).unwrap();
    (dir, r)
}

pub(super) fn turn(r: &mut Runtime, id: Id) -> Id {
    let id = r.send(id, "secret_input".into()).unwrap();
    wait(r, |r| r.chats()[&id].active() == 0);
    id
}

#[test]
#[ignore = "requires Node.js on PATH, no installed Pi or model account"]
fn pi_extension_uses_the_platform_endpoint_from_node() {
    let (_dir, mut r) = prepared(Kind::Pi, "node-pi");
    let id = turn(&mut r, 0);
    let task = &r.chats()[&id];
    assert_eq!(answers(task), ["ready"], "{task:?}");
}

#[cfg(windows)]
#[test]
#[ignore = "requires Node.js on PATH, no installed Amp or model account"]
fn npm_launcher_preserves_mcp_json_and_the_local_pipe() {
    let (dir, mut r) = prepared(Kind::Amp, "normal");
    let npm = dir.path().join("中文 & npm tools");
    let entry = npm.join(r"node_modules\amp\cli.mjs");
    fs::create_dir_all(entry.parent().unwrap()).unwrap();
    fs::copy(fixture("amp-npm.mjs"), entry).unwrap();
    let shim = npm.join("amp.cmd");
    fs::write(
        &shim,
        concat!(
            "@echo off\r\n",
            "set \"dp0=%~dp0\"\r\n",
            "if exist \"%dp0%\\node.exe\" (\r\n",
            "  set \"_prog=%dp0%\\node.exe\"\r\n",
            ") else (\r\n",
            "  set \"_prog=node\"\r\n",
            ")\r\n",
            "\"%_prog%\" \"%dp0%\\node_modules\\amp\\cli.mjs\" %*\r\n",
        ),
    )
    .unwrap();
    let mut agent = r.profile().agents[0].clone();
    agent.engine.path = shim;
    r.save_agent(agent).unwrap();
    let id = turn(&mut r, 0);
    let task = &r.chats()[&id];
    assert_eq!(answers(task), ["ready"], "{task:?}");
    assert_eq!(task.members[&HOST].session.as_deref(), Some("T-local"));
}

#[test]
fn every_acp_profile_starts_and_routes_by_session() {
    for &kind in Kind::ALL.iter().filter(|k| k.protocol() == Protocol::Acp) {
        let (_dir, mut r) = prepared(kind, &format!("{kind:?}"));
        let id = turn(&mut r, 0);
        let t = &r.chats()[&id];
        assert_eq!(answers(t), ["ready"], "{kind:?} {t:?}");
        let expected = (!matches!(kind, Kind::Ante | Kind::DeepAgents)).then_some("saved");
        assert_eq!(t.members[&HOST].session.as_deref(), expected);
        let args: Vec<String> =
            serde_json::from_slice(&fs::read(r.profile().agents[0].cwd.join("args")).unwrap())
                .unwrap();
        assert_eq!(args, kind.args());
    }
}

#[test]
fn ante_standalone_and_subcommand_start_without_reusing_a_process_session() {
    for (program, expected) in [("ante", vec!["acp"]), ("ante-acp", vec![])] {
        let (tmp, mut r) = prepared(Kind::Ante, "Ante");
        let path = script_path(tmp.path(), program);
        fs::copy(fixture("adapters.py"), &path).unwrap();
        let mut agent = r.profile().agents[0].clone();
        agent.engine.path = path;
        r.save_agent(agent).unwrap();
        let id = turn(&mut r, 0);
        turn(&mut r, id);
        let t = &r.chats()[&id];
        assert_eq!(answers(t), ["ready", "ready"]);
        assert!(t.members[&HOST].session.is_none());
        let args: Vec<String> =
            serde_json::from_slice(&fs::read(r.profile().agents[0].cwd.join("args")).unwrap())
                .unwrap();
        assert_eq!(args, expected);
    }
}

#[test]
fn vibe_approval_by_id_requires_a_live_call_from_the_same_session() {
    approval_by_id(Kind::Vibe, "split-approval");
}

#[test]
fn codex_acp_split_permission_requires_a_unique_live_call_with_matching_kind() {
    approval_by_id(Kind::CodexAcp, "codex-approval");
}

#[test]
fn crush_approval_needs_pending_title_and_matching_parameter_update() {
    approval_by_id(Kind::Crush, "crush-approval");
}

fn approval_by_id(kind: Kind, mode: &str) {
    let (_dir, mut r) = prepared(kind, mode);
    let id = r.send(0, "secret_input".into()).unwrap();
    wait(&mut r, |r| {
        r.approval(id).is_some() || r.chats()[&id].active() == 0
    });
    let request = r.approval(id).unwrap();
    assert!(request.detail.contains("together_discover"));
    assert!(request.detail.contains("current call"));
    r.decide(id, request.id, true).unwrap();
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    assert_eq!(answers(&r.chats()[&id]), ["ready"]);
}

#[test]
fn acp_resume_only_rejects_another_session_and_preserves_id_on_auth_errors() {
    let (_dir, mut r) = prepared(Kind::DeepSeek, "normal");
    let id = turn(&mut r, 0);
    for mode in ["login", "mismatch", "normal"] {
        fs::write(r.profile().agents[0].cwd.join("mode"), mode).unwrap();
        turn(&mut r, id);
        let t = &r.chats()[&id];
        assert_eq!(t.members[&HOST].session.as_deref(), Some("saved"));
        assert_eq!(answers(t).len(), if mode == "normal" { 2 } else { 1 });
    }
    assert_eq!(answers(&r.chats()[&id]), ["ready", "resumed"]);
}

#[test]
fn team_progress_and_tool_details_stay_out_of_the_final_answer() {
    for kind in [Kind::Claude, Kind::OpenClaude, Kind::Amp, Kind::Pi] {
        let (_dir, mut runtime) = prepared(kind, "activity");
        let id = turn(&mut runtime, 0);
        let task = &runtime.chats()[&id];
        assert_eq!(answers(task), ["ready"], "{kind:?}");
        let work = task
            .entries
            .iter()
            .filter_map(|e| match &e.body {
                Body::Work { action, .. }
                    if matches!(action.kind, ActivityKind::Progress | ActivityKind::Read) =>
                {
                    Some(action)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(work.len(), 2, "{kind:?}");
        assert_eq!(work[0].detail, "Checking records");
        assert_eq!(work[1].status, Status::Success);
        assert!(work[1].detail.contains("records.json") && work[1].detail.contains("42 rows"));
        assert!(
            !serde_json::to_string(task)
                .unwrap()
                .contains("PRIVATE_THOUGHT")
        );
    }
}

#[test]
fn native_streams_probe_discover_resume_and_stop() {
    for kind in [Kind::Claude, Kind::OpenClaude, Kind::Pi, Kind::Amp] {
        let (_dir, mut r) = prepared(kind, "normal");
        let engine = r.profile().agents[0].engine.clone();
        engine::probe(&engine, Default::default()).unwrap();
        if kind != Kind::Amp {
            let models = engine::models(&engine, Default::default()).unwrap();
            assert_eq!(models.len(), 1);
            assert!(models[0].efforts.contains(&"low".into()));
        }
        let id = turn(&mut r, 0);
        let t = &r.chats()[&id];
        assert_eq!(answers(t), ["ready"], "{kind:?} {t:?}");
        let saved = t.members[&HOST].session.clone().unwrap();
        turn(&mut r, id);
        let t = &r.chats()[&id];
        assert_eq!(answers(t), ["ready", "resumed"], "{kind:?} {t:?}");
        assert_eq!(t.members[&HOST].session.as_ref(), Some(&saved));
        let root = r.profile().agents[0].cwd.clone();
        fs::write(root.join("mode"), "hold").unwrap();
        r.send(id, "secret_input".into()).unwrap();
        wait(&mut r, |_| root.join("active").exists());
        r.stop(id);
        wait(&mut r, |r| r.chats()[&id].active() == 0);
        assert_eq!(
            r.chats()[&id].state,
            if kind == Kind::Amp {
                State::Unconfirmed
            } else {
                State::Stopped
            }
        );
        assert_eq!(answers(&r.chats()[&id]), ["ready", "resumed"]);
    }
}

#[test]
fn claude_cannot_acknowledge_cancellation_for_another_session() {
    let (_dir, mut r) = prepared(Kind::Claude, "normal");
    let id = turn(&mut r, 0);
    let root = r.profile().agents[0].cwd.clone();
    fs::write(root.join("mode"), "hold-other").unwrap();
    r.send(id, "secret_input".into()).unwrap();
    wait(&mut r, |_| root.join("active").exists());
    r.stop(id);
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    assert_eq!(r.chats()[&id].state, State::Unconfirmed);
    assert_eq!(answers(&r.chats()[&id]), ["ready"]);
}

#[test]
fn native_tool_approval_is_single_use() {
    for kind in [Kind::Claude, Kind::Pi] {
        let (_dir, mut r) = prepared(kind, "permission");
        let mut id = 0;
        for (language, yes) in [
            (Language::Zh, false),
            (Language::En, false),
            (Language::En, true),
        ] {
            language.activate();
            id = r.send(id, "secret_input".into()).unwrap();
            wait(&mut r, |r| r.approval(id).is_some());
            let request = r.approval(id).unwrap().id;
            r.decide(id, request, yes).unwrap();
            assert!(r.decide(id, request, true).is_err());
            wait(&mut r, |r| r.chats()[&id].active() == 0);
            if !yes {
                let denial = fs::read_to_string(r.profile().agents[0].cwd.join("denial")).unwrap();
                assert_eq!(denial, together::tr!("Permission denied"));
            }
        }
        assert_eq!(answers(&r.chats()[&id]), ["deny", "deny", "allow"]);
    }
}

#[test]
fn acp_localizes_effort_in_activity_but_preserves_wire_values_and_history() {
    let (_dir, mut r) = prepared(Kind::OpenCode, "localized-effort");
    let mut agent = r.profile().agents[0].clone();
    agent.effort = "low".into();
    r.save_agent(agent).unwrap();
    let mut id = 0;
    let mut titles = Vec::new();
    for language in [Language::Zh, Language::En] {
        language.activate();
        id = turn(&mut r, id);
        titles.push(together::tr!(
            "Reasoning effort · {}",
            together::i18n::effort_label("low")
        ));
    }
    let task = &r.chats()[&id];
    assert_eq!(answers(task), ["ready", "resumed"]);
    assert!(!titles[0].contains("low"));
    assert_ne!(titles[0], titles[1]);
    for title in titles {
        assert!(
            task.entries
                .iter()
                .any(|e| matches!(&e.body, Body::Work { action, .. } if action.title == title))
        );
    }
}

#[test]
fn private_file_launchers_use_the_turn_language_in_the_public_prompt() {
    for kind in [Kind::Zulu, Kind::Oz] {
        let (_dir, mut r) = prepared(kind, "normal");
        let mut agent = r.profile().agents[0].clone();
        agent.model = "demo".into();
        r.save_agent(agent).unwrap();
        let path = r.profile().agents[0].cwd.join("launcher_prompt");
        for language in [Language::Zh, Language::En] {
            language.activate();
            let id = r.send(0, "secret_input".into()).unwrap();
            if kind == Kind::Oz {
                wait(&mut r, |r| {
                    r.approval(id).is_some() || r.chats()[&id].active() == 0
                });
                let request = r.approval(id).unwrap().id;
                r.decide(id, request, true).unwrap();
            }
            wait(&mut r, |r| r.chats()[&id].active() == 0);
            assert_eq!(answers(&r.chats()[&id]), ["ready"]);
            let prompt = fs::read_to_string(&path).unwrap();
            let expected = match kind {
                Kind::Oz => {
                    together::tr!("Respond to the request above, following its output format.")
                }
                Kind::Zulu => together::tr!(
                    "Read the attached request.txt and respond to the request in it. Follow its output format."
                ),
                _ => unreachable!(),
            };
            assert_eq!(prompt, expected);
            assert!(!prompt.contains("secret_input"));
        }
    }
}

#[test]
fn native_cli_validates_complete_answers_exit_status_and_session_ownership() {
    for kind in [Kind::CodeArts, Kind::Zulu] {
        let (_dir, mut r) = prepared(kind, "normal");
        let root = r.profile().agents[0].cwd.clone();
        engine::probe(&r.profile().agents[0].engine, Default::default()).unwrap();
        let id = turn(&mut r, 0);
        assert_eq!(answers(&r.chats()[&id]), ["ready"], "{:?}", r.chats()[&id]);
        if kind == Kind::CodeArts {
            let events = r.chats()[&id]
                .entries
                .iter()
                .filter_map(|e| match &e.body {
                    Body::Work { action, .. }
                        if matches!(action.kind, ActivityKind::Progress | ActivityKind::Read) =>
                    {
                        Some(action)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(events.len(), 2);
            assert_eq!(events[0].detail, "unfinished");
            assert_eq!(events[1].title, "read");
            assert!(events[1].detail.contains("42 rows"));
        }
        let saved = r.chats()[&id].members[&HOST].session.clone().unwrap();
        for mode in ["incomplete", "mismatch", "exit-error", "normal"] {
            fs::write(root.join("mode"), mode).unwrap();
            turn(&mut r, id);
            let t = &r.chats()[&id];
            assert_eq!(t.members[&HOST].session.as_ref(), Some(&saved));
            if mode == "normal" {
                assert_eq!(answers(t), ["ready", "resumed"]);
            } else {
                assert_eq!(answers(t), ["ready"], "{kind:?} {mode}");
                assert!(!t.members[&HOST].error.is_empty());
            }
        }
        fs::write(root.join("mode"), "hold").unwrap();
        r.send(id, "secret_input".into()).unwrap();
        wait(&mut r, |_| root.join("active").exists());
        r.stop(id);
        wait(&mut r, |r| r.chats()[&id].active() == 0);
        assert_eq!(r.chats()[&id].state, State::Unconfirmed);
        assert_eq!(answers(&r.chats()[&id]), ["ready", "resumed"]);
        if kind == Kind::Zulu {
            let attachment = fs::read_to_string(root.join("request_path")).unwrap();
            assert!(!std::path::Path::new(&attachment).exists());
        }
    }
}

#[test]
fn ask_is_single_turn_and_exit_failures_are_not_answers() {
    for kind in [Kind::Aider, Kind::Continue] {
        let (_dir, mut r) = prepared(kind, "normal");
        engine::probe(&r.profile().agents[0].engine, Default::default()).unwrap();
        let id = turn(&mut r, 0);
        assert_eq!(answers(&r.chats()[&id]), ["ready"]);
        assert_eq!(r.chats()[&id].members[&HOST].session, None);
        fs::write(r.profile().agents[0].cwd.join("mode"), "exit-error").unwrap();
        turn(&mut r, id);
        assert_eq!(answers(&r.chats()[&id]), ["ready"]);
        assert!(!r.chats()[&id].members[&HOST].error.is_empty());
        let entries = &r.chats()[&id].entries;
        assert_eq!(
            entries
                .iter()
                .filter(|e| matches!(&e.body, Body::Work { action,.. }
            if action.title == together::tr!("Work instructions")))
                .count(),
            1
        );
    }
}

#[test]
fn single_turn_partner_can_choose_to_reply_but_notes_are_never_forwarded() {
    for mode in ["explicit", "ordinary"] {
        let (_dir, mut r) = setup();
        let mut partner = r.profile().agents[1].clone();
        partner.engine = Engine {
            kind: Kind::Continue,
            path: fixture("adapters.py"),
        };
        fs::write(partner.cwd.join("mode"), mode).unwrap();
        r.save_agent(partner).unwrap();
        let id = r.send(0, "start".into()).unwrap();
        wait(&mut r, |r| r.chats()[&id].active() == 0);
        let t = &r.chats()[&id];
        let messages = t
            .entries
            .iter()
            .filter_map(Entry::chat)
            .filter(|m| m.from == 2)
            .collect::<Vec<_>>();
        if mode == "explicit" {
            assert_eq!(answers(t), ["已核对"], "{t:?}");
            assert_eq!(messages.len(), 1);
            assert!(messages[0].quote.is_some());
            assert_eq!(messages[0].text, "证据");
        } else {
            assert!(answers(t).is_empty());
            assert!(messages.is_empty());
            assert!(serde_json::to_string(t).unwrap().contains("普通工作记录"));
        }
    }
}

#[test]
fn rovo_local_service_verifies_session_ask_mode_stream_end_and_cancellation() {
    let (_dir, mut r) = prepared(Kind::Rovo, "normal");
    let mut a = r.profile().agents[0].clone();
    let root = a.cwd.clone();
    engine::probe(&a.engine, Default::default()).unwrap();
    let models = engine::models(&a.engine, Default::default()).unwrap();
    assert_eq!(models[0].name, "demo");
    a.model = models[0].name.clone();
    r.save_agent(a).unwrap();
    let id = turn(&mut r, 0);
    assert_eq!(answers(&r.chats()[&id]), ["ready"], "{:?}", r.chats()[&id]);
    fs::remove_file(root.join("sent")).unwrap();
    for mode in ["auth", "mismatch", "refuse_ask", "incomplete", "tool"] {
        fs::write(root.join("mode"), mode).unwrap();
        turn(&mut r, id);
        let t = &r.chats()[&id];
        assert_eq!(t.members[&HOST].session.as_deref(), Some("rv_one"));
        assert!(!t.members[&HOST].error.is_empty());
        assert_eq!(answers(t), ["ready"]);
        assert_eq!(
            root.join("sent").exists(),
            matches!(mode, "incomplete" | "tool")
        );
    }
    fs::write(root.join("mode"), "normal").unwrap();
    turn(&mut r, id);
    assert_eq!(answers(&r.chats()[&id]), ["ready", "resumed"]);
    for (mode, state) in [
        ("hold", State::Stopped),
        ("unconfirmed", State::Unconfirmed),
    ] {
        fs::write(root.join("mode"), mode).unwrap();
        r.send(id, "secret_input".into()).unwrap();
        wait(&mut r, |_| root.join("active").exists());
        r.stop(id);
        wait(&mut r, |r| r.chats()[&id].active() == 0);
        assert_eq!(r.chats()[&id].state, state);
        assert_eq!(answers(&r.chats()[&id]), ["ready", "resumed"]);
        fs::remove_file(root.join("active")).unwrap();
    }
}

#[test]
fn oz_checks_approval_before_launch_and_only_accepts_final_agent_output() {
    let (_dir, mut r) = prepared(Kind::Oz, "normal");
    let mut a = r.profile().agents[0].clone();
    a.model = "demo".into();
    let root = a.cwd.clone();
    engine::probe(&a.engine, Default::default()).unwrap();
    r.save_agent(a).unwrap();
    let path = root.join("config_path");
    let mut id = 0;
    for mode in ["denied", "incomplete", "exit-error", "normal"] {
        fs::write(root.join("mode"), mode).unwrap();
        id = r.send(id, "secret_input".into()).unwrap();
        wait(&mut r, |r| {
            r.approval(id).is_some() || r.chats()[&id].active() == 0
        });
        let req = r.approval(id).unwrap();
        assert!(req.detail.contains(root.to_str().unwrap()));
        assert!(!path.exists());
        r.decide(id, req.id, mode != "denied").unwrap();
        wait(&mut r, |r| r.chats()[&id].active() == 0);
        let task = &r.chats()[&id];
        assert!(task.members[&HOST].session.is_none());
        if mode == "normal" {
            assert_eq!(answers(task), ["ready"], "{task:?}");
            let calls = task
                .entries
                .iter()
                .filter_map(|e| match &e.body {
                    Body::Work { action, .. } if action.key.ends_with("/lookup") => Some(action),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(calls.len(), 1);
            assert!(
                calls[0].detail.contains("records.json") && calls[0].detail.contains("42 rows")
            );
        } else {
            assert!(answers(task).is_empty());
        }
        if mode != "denied" {
            assert!(task.entries.iter().any(|e| matches!(&e.body,
                Body::Work {action,..} if action.kind==ActivityKind::Progress && action.detail=="working")));
            assert!(task.entries.iter().any(|e| matches!(&e.body,
                Body::Work {action,..} if action.kind==ActivityKind::Tool && action.title=="mcp" && action.status==Status::Success)));
            let config = fs::read_to_string(&path).unwrap();
            assert!(!std::path::Path::new(&config).exists());
            fs::remove_file(&path).unwrap();
        } else {
            assert!(!path.exists());
        }
    }
}
