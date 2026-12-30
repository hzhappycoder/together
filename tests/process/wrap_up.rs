use super::*;
use together::i18n::Language;

fn peer(r: &mut Runtime, path: &str) {
    let mut peer = r.profile().agents[1].clone();
    peer.engine = Engine {
        kind: Kind::Codex,
        path: fixture(path),
    };
    r.save_agent(peer).unwrap();
}

#[test]
fn steering_is_scoped_and_an_unsupported_request_still_waits_for_a_safe_finish() {
    for (language, prompt) in [
        (Language::Zh, "wrap-ok"),
        (Language::En, "wrap-unsupported"),
    ] {
        let (dir, mut r) = setup();
        language.activate();
        peer(&mut r, "engine.py");
        let id = r.send(0, prompt.into()).unwrap();
        wait(&mut r, |r| r.chats()[&id].active() == 0);
        let t = &r.chats()[&id];
        assert_eq!(answers(t), ["consolidated"], "{t:?}");
        assert_eq!(t.sequence, 3);
        assert!(
            !t.wrapping_up()
                && t.members
                    .values()
                    .all(|m| m.error.is_empty() && !m.unconfirmed)
        );
        let unread = t.first_unread.unwrap();
        drop(r);
        let mut r = Runtime::open(dir.path()).unwrap();
        assert_eq!(
            r.chat(id).unwrap().unread_replies().collect::<Vec<_>>(),
            [unread]
        );
        r.mark_read(id, unread).unwrap();
        drop(r);
        let mut r = Runtime::open(dir.path()).unwrap();
        assert!(r.chat(id).unwrap().first_unread.is_none());
        r.send(id, "next question".into()).unwrap();
        wait(&mut r, |r| r.chats()[&id].active() == 0);
        assert_eq!(answers(&r.chats()[&id]), ["consolidated", "next question"]);
    }
}

#[test]
fn acp_tool_results_request_wrap_up_without_canceling_the_running_prompt() {
    let (_dir, mut r) = setup();
    let id = r.send(0, "wrap-acp".into()).unwrap();
    wait(&mut r, |r| r.chats()[&id].wrapping_up());
    assert!(answers(&r.chats()[&id]).is_empty() && !r.chats()[&id].unread);
    std::fs::write(r.profile().agents[1].cwd.join("finish"), "").unwrap();
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    let t = &r.chats()[&id];
    assert_eq!(answers(t), ["consolidated"], "{t:?}");
    assert_eq!(t.sequence, 3);
    assert_eq!(t.rooms.len(), 1);
}

#[test]
fn user_stop_remains_immediate_and_no_review_runs_after_stop() {
    let (_dir, mut r) = setup();
    peer(&mut r, "engine.py");
    let id = r.send(0, "wrap-stop".into()).unwrap();
    wait(&mut r, |r| {
        r.chats()[&id].entries.iter().any(|e| matches!(&e.body,Body::Work{action,..} if action.title.contains("holding") || action.detail.contains("holding")))
    });
    assert!(r.chats()[&id].wrapping_up());
    r.stop(id);
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    let t = &r.chats()[&id];
    assert_eq!(t.state, State::Stopped);
    assert_eq!(t.sequence, 2);
    assert!(answers(t).is_empty() && !t.unread && !t.wrapping_up());
}

#[test]
#[ignore = "requires installed codex and python3, uses isolated loopback provider"]
fn installed_codex_receives_a_scoped_steer_and_can_report_during_wrap_up() {
    let (_dir, mut r) = setup();
    Language::En.activate();
    peer(&mut r, "local_codex.py");
    let cwd = r.profile().agents[1].cwd.clone();
    std::fs::write(cwd.join("wrap-up"), "").unwrap();
    let id = r.send(0, "wrap-local".into()).unwrap();
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    let t = &r.chats()[&id];
    assert_eq!(answers(t), ["consolidated"], "{t:?}");
    assert!(
        t.members
            .values()
            .all(|m| m.error.is_empty() && !m.unconfirmed)
    );
    let log = std::fs::read_to_string(cwd.join("protocol.jsonl")).unwrap();
    let last: serde_json::Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    let history = last["history"].as_array().unwrap();
    let steered = history
        .iter()
        .filter(|m| {
            m["role"] == "user"
                && m.to_string()
                    .contains("The assistant is wrapping up this request.")
        })
        .count();
    assert_eq!(steered, 1, "{log}");
    assert!(
        history
            .iter()
            .any(|m| m["type"] == "function_call_output" && m.to_string().contains("wrap_up"))
    );
}

#[test]
fn advisory_steering_waits_for_the_in_flight_command_to_finish() {
    let (_dir, mut r) = setup();
    peer(&mut r, "engine.py");
    let id = r.send(0, "wrap-command".into()).unwrap();
    wait(&mut r, |r| {
        r.chats()[&id].entries.iter().any(|e| {
            matches!(&e.body,Body::Work{action,..} if action.status==Status::Running &&
            (action.title.contains("writing-report") || action.detail.contains("writing-report")))
        })
    });
    std::fs::write(r.profile().agents[0].cwd.join("wrap-now"), "").unwrap();
    wait(&mut r, |r| r.chats()[&id].wrapping_up());
    assert!(answers(&r.chats()[&id]).is_empty());
    std::fs::write(r.profile().agents[1].cwd.join("check"), "").unwrap();
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    let t = &r.chats()[&id];
    assert_eq!(answers(t), ["consolidated"]);
    assert!(t.entries.iter().any(|e| matches!(&e.body,Body::Work{agent:2,action}
        if action.status==Status::Success && (action.title.contains("writing-report") || action.detail.contains("writing-report")))));
}
