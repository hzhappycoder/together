use super::*;

#[test]
fn expired_session_does_not_trap_the_conversation_or_replay_failed_inputs() {
    for (kind, prompt) in [(Kind::Codex, "codex-alone"), (Kind::OpenCode, "acp-alone")] {
        let (tmp, mut r) = setup();
        let mut agent = r.profile().agents[0].clone();
        agent.engine.kind = kind;
        agent.effort.clear();
        r.save_agent(agent).unwrap();
        let id = r.send(0, prompt.into()).unwrap();
        wait(&mut r, |r| r.chats()[&id].active() == 0);
        drop(r);
        let store = together::store::Store::open(tmp.path()).unwrap();
        let mut task = store.load().unwrap().1.remove(&id).unwrap();
        task.members.get_mut(&HOST).unwrap().session = Some("expired".into());
        store.task(&task).unwrap();
        drop(store);
        let mut r = Runtime::open(tmp.path()).unwrap();
        r.send(id, "不应重放".into()).unwrap();
        wait(&mut r, |r| r.chats()[&id].active() == 0);
        let m = &r.chats()[&id].members[&HOST];
        assert!(m.session.is_none() && m.error.contains(together::tr!("Could not resume the previous session. This turn did not run. Send a new message in the same chat.")));
        assert_eq!(answers(&r.chats()[&id]), [prompt]);
        drop(r);
        let mut r = Runtime::open(tmp.path()).unwrap();
        assert_eq!(r.chats()[&id].active(), 0);
        r.send(id, prompt.into()).unwrap();
        wait(&mut r, |r| r.chats()[&id].active() == 0);
        let t = &r.chats()[&id];
        assert_eq!(answers(t), [prompt, prompt]);
        assert!(t.members[&HOST].session.is_some() && t.members[&HOST].error.is_empty());
        assert_eq!(
            t.entries
                .iter()
                .filter_map(Entry::chat)
                .filter(|m| m.text == "不应重放")
                .count(),
            1
        );
    }
}
#[test]
fn native_protocols_talk_and_resume() {
    let (_dir, mut r) = setup();
    // Exercise English ACP instructions and the separate MCP process with Chinese user content.
    together::i18n::Language::En.activate();
    let e = &r.profile().agents[0].engine;
    engine::probe(e, Default::default()).unwrap();
    assert_eq!(
        engine::models(e, Default::default()).unwrap()[0].efforts,
        ["low"]
    );
    let id = r.send(0, "start".into()).unwrap();
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    let t = &r.chats()[&id];
    assert_eq!(answers(t), ["已核对"], "{t:?}");
    assert!(t.unread);
    assert_eq!(t.rooms.len(), 1);
    assert!(!serde_json::to_string(t).unwrap().contains("PRIVATE"));
    assert_eq!(t.members[&2].session.as_deref(), Some("acp"));
    r.send(id, "slow".into()).unwrap();
    for n in 1..=3 {
        r.send(id, n.to_string()).unwrap();
    }
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    assert_eq!(answers(&r.chats()[&id]), ["已核对", "slow", "3 条"]);
}

#[test]
fn team_summaries_plans_and_tools_survive_reload_without_private_reasoning() {
    use together::i18n::Language;
    for language in [Language::Zh, Language::En] {
        let (dir, mut runtime) = setup();
        runtime.set_language(language).unwrap();
        language.activate();
        let id = runtime.send(0, "team-events".into()).unwrap();
        wait(&mut runtime, |r| r.chats()[&id].active() == 0);
        drop(runtime);
        let runtime = Runtime::open(dir.path()).unwrap();
        let task = &runtime.chats()[&id];
        assert_eq!(answers(task), ["已核对"]);
        let activities = |member, kind| {
            task.entries
                .iter()
                .filter_map(move |e| match &e.body {
                    Body::Work { agent, action } if *agent == member && action.kind == kind => {
                        Some(action)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let summaries = activities(HOST, ActivityKind::Summary);
        assert!(activities(HOST, ActivityKind::RunInfo).iter().any(|a| {
            a.title == together::tr!("Engine retrying")
                && a.detail == "temporary outage"
                && a.status == Status::Info
        }));
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].title, together::tr!("Reasoning summary"));
        assert!(summaries[0].detail.contains("Review the baseline."));
        assert!(summaries[0].detail.contains(together::tr!("[redacted]")));
        assert_eq!(
            activities(HOST, ActivityKind::Plan)[0].detail,
            together::tr!("In progress · {}", "Check results")
        );
        assert_eq!(
            activities(HOST, ActivityKind::Progress)[0].detail,
            "Reading the report."
        );
        assert_eq!(
            activities(2, ActivityKind::Plan)[0].detail,
            together::tr!("Pending · {}", "Verify rows")
        );
        let progress = activities(2, ActivityKind::Progress);
        assert_eq!(progress.len(), 2);
        assert_eq!(progress[0].detail, "先核对请求数。");
        assert_eq!(progress[1].detail, "再核对失败数。");
        assert_eq!(activities(2, ActivityKind::Search).len(), 1);
        // Projecting intermediate updates must not consume or edit the reply.
        assert!(activities(2, ActivityKind::TurnOutput).iter().any(|a| {
            a.title == together::tr!("Turn output")
                && a.detail == "先核对请求数。再核对失败数。检查结束。"
        }));
        for (actor, input, output) in [(HOST, "cat report", "42 rows"), (2, "limit", "Verified")] {
            let tools = activities(actor, ActivityKind::Read);
            assert_eq!(tools.len(), 1);
            assert_eq!(tools[0].status, Status::Success);
            assert!(tools[0].detail.contains(input) && tools[0].detail.contains(output));
        }
        assert!(!serde_json::to_string(task).unwrap().contains("PRIVATE"));
    }
}

#[test]
fn codex_signals_thinking_then_publishes_only_the_completed_summary() {
    let (_dir, mut r) = setup();
    let workspace = r.profile().agents[0].cwd.clone();
    let id = r.send(0, "live-codex".into()).unwrap();
    wait(&mut r, |r| {
        r.chats()[&id].members[&HOST].phase == TurnPhase::Thinking
    });
    let summary = |e: &Entry| matches!(&e.body, Body::Work {action, ..} if action.kind == ActivityKind::Summary);
    assert!(!r.chats()[&id].entries.iter().any(summary));
    std::fs::write(workspace.join("complete-summary"), "").unwrap();
    wait(&mut r, |r| r.chats()[&id].entries.iter().any(summary));
    let task = &r.chats()[&id];
    assert_eq!(task.active(), 1);
    assert_eq!(task.members[&HOST].phase, TurnPhase::Working);
    assert!(!serde_json::to_string(task).unwrap().contains("PRIVATE"));
    std::fs::write(workspace.join("finish-live"), "").unwrap();
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    assert_eq!(answers(&r.chats()[&id]), ["done"]);
}
