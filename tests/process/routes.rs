use super::*;
use std::{fs, path::Path};

fn make_executable(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    assert!(together::store::executable(path));
}

fn adapter_fixture(dir: &Path, name: &str, kind: Kind) -> Engine {
    let path = script_path(dir, name);
    fs::copy(fixture("adapters.py"), &path).unwrap();
    Engine { kind, path }
}

fn auto(r: &mut Runtime, primary: Engine) {
    let mut a = r.profile().agents[0].clone();
    a.connection = Connection::Automatic;
    a.engine = primary;
    a.effort.clear();
    r.save_agent(a).unwrap();
}

fn send(r: &mut Runtime, id: Id, message: &str) -> Id {
    let id = r.send(id, message.into()).unwrap();
    wait(r, |r| r.chats()[&id].active() == 0);
    id
}

#[test]
fn automatic_selection_falls_back_before_the_prompt_and_preserves_both_sessions() {
    let (dir, mut r) = setup();
    let adapter = adapter_fixture(dir.path(), "codex-acp", Kind::CodexAcp);
    fs::write(r.profile().agents[0].cwd.join("mode"), "normal").unwrap();
    let native = Engine {
        kind: Kind::Codex,
        path: script_path(dir.path(), "codex"),
    };
    // The preferred program exists but cannot complete a handshake.
    fs::copy(fixture("fail.py"), &native.path).unwrap();
    auto(&mut r, native.clone());
    let found = [adapter.clone(), native.clone()];
    r.update_engines(&found);
    let old = send(&mut r, 0, "secret_input");
    let t = &r.chats()[&old];
    assert_eq!(answers(t), ["ready"], "{t:?}");
    assert_eq!(t.members[&HOST].session.as_deref(), Some("saved"));
    assert_eq!(t.members[&HOST].session_engine(), Some(&adapter));
    fs::remove_file(&native.path).unwrap();
    fs::copy(fixture("engine.py"), &native.path).unwrap();
    r.update_engines(&found);
    let new = send(&mut r, 0, "native");
    assert_eq!(
        r.chats()[&new].members[&HOST].session_engine(),
        Some(&native)
    );
    assert_eq!(
        r.chats()[&new].members[&HOST].session.as_deref(),
        Some("ctx")
    );
    let mut edit = r.profile().agents[0].clone();
    edit.connection = Connection::Fixed;
    edit.engine = adapter.clone();
    r.save_agent(edit).unwrap();
    drop(r);
    let mut r = Runtime::open(dir.path()).unwrap();
    r.update_engines(&found);
    assert_eq!(r.profile().agents[0].engine, adapter);
    send(&mut r, old, "secret_input");
    send(&mut r, new, "native resumed");
    assert_eq!(answers(&r.chats()[&old]), ["ready", "resumed"]);
    assert_eq!(answers(&r.chats()[&new]), ["native", "native resumed"]);
    let third = send(&mut r, 0, "secret_input");
    assert_eq!(
        r.chats()[&third].members[&HOST].session_engine(),
        Some(&adapter)
    );

    // Removing the adapter cannot move its existing session to a newly discovered binary.
    fs::remove_file(&adapter.path).unwrap();
    auto(&mut r, native.clone());
    r.update_engines(&[native]);
    send(&mut r, old, "do not replay");
    let member = &r.chats()[&old].members[&HOST];
    assert_eq!(member.session_engine(), Some(&adapter));
    assert!(!member.error.is_empty());
    assert_eq!(answers(&r.chats()[&old]).len(), 2);
    fs::copy(fixture("adapters.py"), &adapter.path).unwrap();
    send(&mut r, old, "secret_input");
    assert_eq!(answers(&r.chats()[&old]).len(), 3);
}

#[test]
fn claude_pi_and_amp_can_use_either_route_and_resume_their_own_session() {
    for (native, acp) in [
        (Kind::Claude, Kind::ClaudeAcp),
        (Kind::Pi, Kind::PiAcp),
        (Kind::Amp, Kind::AmpAcp),
    ] {
        let (dir, mut r) = setup();
        let adapter = adapter_fixture(dir.path(), acp.program(), acp);
        let primary = Engine {
            kind: native,
            path: script_path(dir.path(), native.program()),
        };
        fs::copy(fixture("fail.py"), &primary.path).unwrap();
        // The fixture rejects collaboration tools for Pi ACP and requires them for native Pi.
        fs::write(r.profile().agents[0].cwd.join("mode"), format!("{acp:?}")).unwrap();
        auto(&mut r, primary.clone());
        let found = [adapter.clone(), primary.clone()];
        r.update_engines(&found);
        let a = send(&mut r, 0, "secret_input");
        assert_eq!(answers(&r.chats()[&a]), ["ready"], "{:?}", r.chats()[&a]);
        assert_eq!(
            r.chats()[&a].members[&HOST].session_engine(),
            Some(&adapter)
        );

        fs::remove_file(&primary.path).unwrap();
        fs::copy(fixture("adapters.py"), &primary.path).unwrap();
        r.update_engines(&found);
        let b = send(&mut r, 0, "secret_input");
        assert_eq!(
            r.chats()[&b].members[&HOST].session_engine(),
            Some(&primary),
            "{:?}",
            r.chats()[&b]
        );
        for id in [a, b] {
            send(&mut r, id, "secret_input");
            assert_eq!(
                answers(&r.chats()[&id]),
                ["ready", "resumed"],
                "{:?}",
                r.chats()[&id]
            );
        }
    }
}

#[test]
fn a_fixed_program_or_cancelled_probe_never_starts_an_alternative() {
    let (tmp, mut r) = setup();
    let adapter = Engine {
        kind: Kind::CodexAcp,
        path: script_path(tmp.path(), "adapter"),
    };
    let marker = tmp.path().join("started");
    fs::write(
        &adapter.path,
        format!("#!/usr/bin/env python3\nopen({marker:?}, 'w').close()\nraise SystemExit(1)\n"),
    )
    .unwrap();
    make_executable(&adapter.path);
    let invalid = Engine {
        kind: Kind::Codex,
        path: fixture("fail.py"),
    };
    let choices = [invalid.clone(), adapter];
    let mut a = r.profile().agents[0].clone();
    a.engine = invalid;
    a.connection = Connection::Fixed;
    a.effort.clear();
    r.save_agent(a).unwrap();
    r.update_engines(&choices);
    let id = send(&mut r, 0, "do not switch");
    assert!(!r.chats()[&id].members[&HOST].error.is_empty());
    assert!(!marker.exists());
    let mut unrelated = choices.clone();
    unrelated[1].kind = Kind::ClaudeAcp;
    assert!(engine::connect(&unrelated, Default::default()).is_err());
    assert!(!marker.exists());
    let cancel = engine::Cancel::default();
    cancel.cancel();
    assert!(engine::connect(&choices, cancel).is_err());
    assert!(!marker.exists());
}

#[test]
fn automatic_selection_does_not_retry_a_failed_turn_after_sending_input() {
    let (tmp, mut r) = setup();
    let native = Engine {
        kind: Kind::Codex,
        path: script_path(tmp.path(), "native"),
    };
    let adapter = Engine {
        kind: Kind::CodexAcp,
        path: script_path(tmp.path(), "acp"),
    };
    let log = tmp.path().join("attempts");
    fs::write(
        &native.path,
        format!(
            r#"#!/usr/bin/env python3
import sys,json
for line in sys.stdin:
    q=json.loads(line)
    if "id" not in q: continue
    if q["method"] == "thread/start": value={{"thread":{{"id":"original"}}}}
    elif q["method"]=="turn/start":
        with open({log:?},"a") as f: print("sent",file=f)
        sys.exit(1)
    else: value={{}}
    print(json.dumps(dict(id=q["id"],result=value)),flush=True)
"#
        ),
    )
    .unwrap();
    fs::write(
        &adapter.path,
        format!("#!/usr/bin/env python3\nwith open({log:?}, 'a') as f: print('retry', file=f)\n"),
    )
    .unwrap();
    for e in [&adapter, &native] {
        make_executable(&e.path);
    }
    auto(&mut r, native.clone());
    r.update_engines(&[adapter, native.clone()]);
    let id = send(&mut r, 0, "execute once");
    assert_eq!(
        fs::read_to_string(log).unwrap().lines().collect::<Vec<_>>(),
        ["sent"]
    );
    let m = &r.chats()[&id].members[&HOST];
    assert!(m.session_engine() == Some(&native) && !m.error.is_empty());
    assert!(answers(&r.chats()[&id]).is_empty());
}

#[test]
#[ignore = "requires codex and codex-acp, uses isolated loopback models"]
fn real_dual_codex_local_provider() {
    let (tmp, mut r) = setup();
    let native = Engine {
        kind: Kind::Codex,
        path: fixture("local_codex.py"),
    };
    let adapter = Engine {
        kind: Kind::CodexAcp,
        path: script_path(tmp.path(), "codex-acp"),
    };
    copy_local_cli(&native.path, &adapter.path);
    auto(&mut r, native.clone());
    r.update_engines(&[adapter.clone(), native.clone()]);
    let first = send(&mut r, 0, "查询伙伴");
    let host = &r.chats()[&first].members[&HOST];
    assert_eq!(host.session_engine(), Some(&native), "{host:?}");
    assert_eq!(answers(&r.chats()[&first]), ["已发现"]);
    let mut a = r.profile().agents[0].clone();
    let path = a.cwd.join("acp.jsonl");
    a.connection = Connection::Fixed;
    a.engine = adapter.clone();
    r.save_agent(a).unwrap();
    engine::probe(&adapter, Default::default()).unwrap();
    let second = r.send(0, "查询伙伴".into()).unwrap();
    wait(&mut r, |r| {
        r.approval(second).is_some() || r.chats()[&second].active() == 0
    });
    if let Some(req) = r.approval(second) {
        assert!(req.detail.contains("together_discover"));
        r.decide(second, req.id, true).unwrap();
    }
    wait(&mut r, |r| r.chats()[&second].active() == 0);
    let t = &r.chats()[&second];
    let log = fs::read_to_string(&path).unwrap_or_default();
    let responses = answers(t);
    // Some versions warn about missing metadata for the local test model before the reply.
    assert!(
        responses.len() == 1 && responses[0].ends_with("已发现"),
        "{t:?} {}",
        log.chars().take(300).collect::<String>()
    );
    assert!(
        log.contains("同伴"),
        "{t:?} {}",
        log.chars().take(800).collect::<String>()
    );
    assert_eq!(t.members[&HOST].session_engine(), Some(&adapter));
    let session = t.members[&HOST].session.clone().unwrap();
    send(&mut r, first, "继续");
    assert_eq!(answers(&r.chats()[&first]), ["已发现", "已继续"]);
    auto(&mut r, native);
    send(&mut r, second, "继续");
    let resumed = &r.chats()[&second];
    assert!(
        answers(resumed).len() == 2 && answers(resumed)[1].ends_with("已继续"),
        "{resumed:?}"
    );
    assert_eq!(resumed.members[&HOST].session.as_ref(), Some(&session));
    assert!(
        fs::read_to_string(path)
            .unwrap()
            .lines()
            .last()
            .unwrap()
            .contains("查询伙伴")
    );
}
