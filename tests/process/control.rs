use super::*;

#[test]
fn chat_changes_survive_restart_without_deleting_files_or_reusing_ids() {
    let (tmp, mut r) = setup();
    let a = r.send(0, "first".into()).unwrap();
    let b = r.send(0, "second".into()).unwrap();
    let file = r.profile().agents[0].cwd.join("keep.txt");
    std::fs::write(&file, "work").unwrap();
    let parent = tempfile::tempdir().unwrap();
    let target = r.migration_target(parent.path()).unwrap();
    assert!(r.begin_migration(target.clone()).is_err());
    assert!(!target.exists());
    assert!(r.delete_chat(b).is_err());
    r.set_pinned(a, true).unwrap();
    r.rename_chat(a, "  新标题  ").unwrap();
    wait(&mut r, |r| r.chats().values().all(|t| t.active() == 0));
    assert!(r.rename_chat(a, " \n ").is_err());
    assert!(r.rename_chat(a, "a\nb").is_err());
    r.select_chat(b).unwrap();
    r.delete_chat(b).unwrap();
    assert!(r.chat(b).is_err());
    drop(r);

    let mut r = Runtime::open(tmp.path()).unwrap();
    assert_eq!(r.profile().current, 0);
    assert!(!tmp.path().join(format!("tasks/{b}.json")).exists());
    assert_eq!(std::fs::read_to_string(file).unwrap(), "work");
    let chat = r.chat(a).unwrap();
    assert!(chat.pinned);
    assert_eq!(chat.title, "新标题");
    assert_eq!(answers(chat), ["first"]);
    let next = r.send(0, "third".into()).unwrap();
    assert!(next > b);
    wait(&mut r, |r| r.chats()[&next].active() == 0);
    assert_eq!(answers(&r.chats()[&next]), ["third"]);
}

#[test]
fn stop_one_process_group() {
    let (_dir, mut r) = setup();
    let a = r.send(0, "hold".into()).unwrap();
    wait(&mut r, |r| {
        r.chats()[&a]
            .entries
            .iter()
            .any(|e| matches!(&e.body,Body::Work{action,..} if action.status==Status::Running))
    });
    let port = r.profile().agents[0].cwd.join("helper-port");
    wait(&mut r, |_| {
        port.exists() && std::fs::metadata(&port).unwrap().len() > 0
    });
    let addr = (
        std::net::Ipv4Addr::LOCALHOST,
        std::fs::read_to_string(port)
            .unwrap()
            .trim()
            .parse::<u16>()
            .unwrap(),
    );
    assert!(std::net::TcpListener::bind(addr).is_err());
    r.send(a, "排队".into()).unwrap();
    let b = r.send(0, "slow".into()).unwrap();
    r.stop(a);
    assert_eq!(r.chats()[&a].state, State::Stopping);
    wait(&mut r, |r| r.chats().values().all(|t| t.active() == 0));
    assert_eq!(r.chats()[&a].state, State::Unconfirmed);
    assert!(r.chats()[&a].members[&HOST].unconfirmed);
    assert!(answers(&r.chats()[&a]).is_empty());
    assert_eq!(answers(&r.chats()[&b]), ["slow"]);
    wait(&mut r, |_| std::net::TcpListener::bind(addr).is_ok());
    r.send(a, "继续".into()).unwrap();
    wait(&mut r, |r| r.chats()[&a].active() == 0);
    assert_eq!(answers(&r.chats()[&a]), ["继续"]);
    assert!(!r.chats()[&a].members[&HOST].unconfirmed);
}

#[test]
fn stopping_requires_confirmation_of_the_actual_turn() {
    let (_tmp, mut r) = setup();
    let mut agent = r.profile().agents[0].clone();
    agent.effort.clear();
    r.save_agent(agent).unwrap();
    for (kind, text, expected) in [
        (Kind::OpenCode, "no_ack", State::Unconfirmed),
        (Kind::OpenCode, "wrong_ack", State::Unconfirmed),
        (Kind::OpenCode, "with_ack", State::Stopped),
        (Kind::Codex, "codex-ack", State::Stopped),
        (Kind::Codex, "codex-stale", State::Unconfirmed),
    ] {
        let mut agent = r.profile().agents[0].clone();
        agent.engine.kind = kind;
        r.save_agent(agent).unwrap();
        let id = r.send(0, text.into()).unwrap();
        wait(&mut r, |r| {
            r.chats()[&id]
                .entries
                .iter()
                .any(|e| matches!(&e.body,Body::Work{action,..} if action.status==Status::Running))
        });
        r.stop(id);
        wait(&mut r, |r| r.chats()[&id].active() == 0);
        assert_eq!(r.chats()[&id].state, expected);
        assert!(answers(&r.chats()[&id]).is_empty());
    }
}

#[test]
fn permission_answers_are_scoped_single_use_and_cancellable() {
    for (kind, text, accepted) in [
        (Kind::Codex, "permission", "accept"),
        (Kind::Codex, "permission-file", "accept"),
        (Kind::OpenCode, "acp-permission", "once"),
    ] {
        let (_tmp, mut r) = setup();
        let mut agent = r.profile().agents[0].clone();
        agent.engine.kind = kind;
        agent.effort.clear();
        r.save_agent(agent).unwrap();
        let a = r.send(0, text.into()).unwrap();
        let b = r.send(0, text.into()).unwrap();
        wait(&mut r, |r| {
            r.approval(a).is_some() && r.approval(b).is_some()
        });
        let request = r.approval(a).unwrap().id;
        assert!(r.decide(b, request, true).is_err());
        r.decide(a, request, true).unwrap();
        assert!(r.decide(a, request, true).is_err());
        let other = r.approval(b).unwrap().id;
        r.decide(b, other, false).unwrap();
        wait(&mut r, |r| r.chats().values().all(|t| t.active() == 0));
        assert_eq!(answers(&r.chats()[&a]), [accepted]);
        assert_eq!(answers(&r.chats()[&b]), ["decline"]);
        r.send(a, text.into()).unwrap();
        wait(&mut r, |r| r.approval(a).is_some());
        let stale = r.approval(a).unwrap().id;
        r.stop(a);
        assert!(r.decide(a, stale, true).is_err());
        wait(&mut r, |r| r.chats()[&a].active() == 0);
        assert!(r.approval(a).is_none());
        assert_eq!(answers(&r.chats()[&a]), [accepted]);
    }
    let (_tmp, mut r) = setup();
    let id = r.send(0, "permission-secret".into()).unwrap();
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    assert_eq!(answers(&r.chats()[&id]), ["decline"]);
    assert!(
        !serde_json::to_string(&r.chats()[&id])
            .unwrap()
            .contains("PRIVATE_VALUE")
    );
}

#[test]
fn normal_probe_releases_helpers_even_when_they_inherit_stdout() {
    for name in ["inherit", "detached-pipes"] {
        let dir = tempfile::tempdir().unwrap();
        let path = script_path(dir.path(), name);
        std::fs::copy(fixture("probe_helper.py"), &path).unwrap();
        let probe = Engine {
            kind: Kind::Continue,
            path: path.clone(),
        };
        engine::probe(&probe, engine::Cancel::default()).unwrap();
        let port: u16 = std::fs::read_to_string(path.with_extension("port"))
            .unwrap()
            .parse()
            .unwrap();
        let start = Instant::now();
        while std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).is_err() {
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "probe helper kept its socket"
            );
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            !path.with_extension("timeout").exists(),
            "probe waited for helper exit"
        );
    }
}

#[test]
fn oversized_output_fails_before_newline_or_process_exit() {
    let dir = tempfile::tempdir().unwrap();
    let path = script_path(dir.path(), "oversized");
    std::fs::copy(fixture("probe_helper.py"), &path).unwrap();
    let start = Instant::now();
    let error = engine::probe(
        &Engine {
            kind: Kind::Continue,
            path,
        },
        engine::Cancel::default(),
    )
    .unwrap_err();
    assert!(error.to_string().contains("16 MiB"), "{error:#}");
    assert!(start.elapsed() < Duration::from_secs(7));
}
