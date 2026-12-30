use super::*;
use together::engine;

fn route(kind: Kind) -> Engine {
    Engine {
        kind,
        path: std::env::current_exe().unwrap(),
    }
}

#[test]
fn products_are_independent_of_discovery_order_and_preserve_custom_launchers() {
    let all: Vec<_> = Kind::ALL
        .iter()
        .copied()
        .filter(|k| !k.manual_only())
        .rev()
        .map(route)
        .collect();
    let products = engine::products(&all);
    assert_eq!(products.len() + 4, all.len());
    assert_eq!(
        products.iter().map(|p| p.routes().len()).sum::<usize>(),
        all.len()
    );
    for (native, adapter) in [
        (Kind::Codex, Kind::CodexAcp),
        (Kind::Claude, Kind::ClaudeAcp),
        (Kind::Pi, Kind::PiAcp),
        (Kind::Amp, Kind::AmpAcp),
    ] {
        let p = products
            .iter()
            .find(|p| p.matches(&route(adapter)))
            .unwrap();
        assert_eq!(p.routes(), [route(native), route(adapter)]);
        assert_eq!(route(adapter).title(), native.title());
        assert_eq!(adapter.product().badge(), native.badge());
        assert_eq!(
            engine::products(&[route(adapter)])[0].preferred().kind,
            adapter
        );
    }
    let mut b = route(Kind::CustomAcp);
    b.path = "/bin/bash".into();
    let singles = [
        route(Kind::CustomAcp),
        b,
        route(Kind::CustomFlag),
        route(Kind::OpenClaude),
        route(Kind::Claude),
        route(Kind::Qoder),
        route(Kind::QoderCn),
    ];
    assert_eq!(engine::products(&singles).len(), singles.len());
    let mut a = Agent {
        engine: route(Kind::ClaudeAcp),
        ..Agent::default()
    };
    assert_eq!(engine::candidates(&a, &products), [a.engine.clone()]);
    a.connection = Connection::Automatic;
    assert_eq!(
        engine::candidates(&a, &products),
        [route(Kind::Claude), route(Kind::ClaudeAcp)]
    );
    a.model = "sdk-id".into();
    assert_eq!(engine::candidates(&a, &products), [a.engine.clone()]);
    a.model.clear();
    a.effort = "high".into();
    assert_eq!(engine::candidates(&a, &products), [a.engine]);
}

#[test]
fn legacy_session_keeps_program_model_and_effort_after_default_changes_and_restart() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).unwrap();
    let mut profile = Profile::default();
    let a = Agent {
        name: "管家".into(),
        engine: route(Kind::CodexAcp),
        model: "acp-only".into(),
        effort: "high".into(),
        ..Agent::default()
    };
    store.save_agent(&mut profile, a).unwrap();
    let mut t = Task::new(1, "原话");
    t.send_user("原话".into()).unwrap();
    let first = t.schedule(&profile.agents).remove(0);
    t.members.get_mut(&HOST).unwrap().session = Some("legacy-acp".into());
    t.finish(&profile.agents, first.ticket, Ok("已收到".into()));
    let mut data = serde_json::to_value(t).unwrap();
    data["members"]["1"]
        .as_object_mut()
        .unwrap()
        .remove("route");
    let mut config = serde_json::to_value(&profile).unwrap();
    config["agents"][0]
        .as_object_mut()
        .unwrap()
        .remove("connection");
    std::fs::write(root.path().join("tasks/1.json"), data.to_string()).unwrap();
    std::fs::write(root.path().join("profile.json"), config.to_string()).unwrap();
    let (mut profile, tasks) = store.load().unwrap();
    assert_eq!(profile.agents[0].connection, Connection::Fixed);
    assert_eq!(
        tasks[&1].members[&HOST].session_engine(),
        Some(&route(Kind::CodexAcp))
    );

    let mut edit = profile.agents[0].clone();
    edit.connection = Connection::Automatic;
    edit.engine = route(Kind::Codex);
    edit.model.clear();
    edit.effort.clear();
    store.save_agent(&mut profile, edit).unwrap();
    drop(store);
    let store = Store::open(root.path()).unwrap();
    let (profile, mut tasks) = store.load().unwrap();
    let old = tasks.get_mut(&1).unwrap();
    old.send_user("继续".into()).unwrap();
    let resumed = old.schedule(&profile.agents).remove(0);
    assert_eq!(resumed.session.as_deref(), Some("legacy-acp"));
    assert_eq!(resumed.agent.engine.kind, Kind::CodexAcp);
    assert_eq!(resumed.agent.model, "acp-only");
    assert_eq!(resumed.agent.effort, "high");
    assert!(!resumed.input.contains("原话"));
    let mut new = Task::new(2, "新对话");
    new.send_user("另一个问题".into()).unwrap();
    let new = new.schedule(&profile.agents).remove(0);
    assert_eq!(new.agent.engine.kind, Kind::Codex);
    assert!(new.agent.model.is_empty() && new.agent.effort.is_empty() && new.session.is_none());
}

#[test]
fn teammate_discovery_observes_the_actual_session_capabilities() {
    let mut agents = team();
    agents[1].engine = route(Kind::PiAcp);
    let mut task = Task::new(1, "能力");
    task.send_user("询问".into()).unwrap();
    let host = task.schedule(&agents)[0].ticket;
    task.handle(
        &agents,
        host,
        Request::Direct {
            to: 2,
            text: "测试".into(),
            quote: None,
        },
    )
    .unwrap();
    let initial = task.schedule(&agents).remove(0);
    task.members.get_mut(&2).unwrap().session = Some("acp-only".into());
    agents[1].engine = route(Kind::Pi);
    task.finish(&agents, initial.ticket, Ok(String::new()));
    let partners = task.handle(&agents, host, Request::Discover).unwrap();
    assert!(partners[0]["contact"].is_string(), "{partners}");
    assert!(agents[1].public()["contact"].is_null());
    call(
        &mut task,
        host,
        json!({"action":"create","title":"Review","members":[2,3]}),
    );
    call(
        &mut task,
        host,
        json!({"action":"post","room":2,"text":"Check"}),
    );
    let jobs = task.schedule(&agents);
    let inbox: Value = serde_json::from_str(&jobs[1].input).unwrap();
    assert_eq!(inbox["participants"][1], partners[0]);
}

#[test]
fn documented_commands_match_discoverable_products() {
    let document = include_str!("../../ENGINES.md");
    let rows: Vec<_> = document
        .lines()
        .filter(|line| line.starts_with("| ") && line.contains('`'))
        .collect();
    let discoverable = Kind::ALL.iter().filter(|k| !k.manual_only());
    assert_eq!(rows.len(), discoverable.clone().count());
    for &kind in discoverable {
        let commands = kind
            .programs()
            .iter()
            .map(|&bin| {
                let args = kind.launch_args(std::path::Path::new(bin));
                let command = std::iter::once(bin)
                    .chain(args.iter().copied())
                    .collect::<Vec<_>>()
                    .join(" ");
                format!("`{command}`")
            })
            .collect::<Vec<_>>()
            .join(", ");
        let expected = format!(
            "| {} | {} | {commands} |",
            kind.title(),
            kind.protocol_name()
        );
        assert!(
            rows.contains(&expected.as_str()),
            "Expected in ENGINES.md: {expected}"
        );
    }
}

#[test]
fn documented_capabilities_match_discoverable_connections() {
    let matrix = include_str!("../../ENGINES.md")
        .split_once("## Capability matrix")
        .unwrap()
        .1
        .split("\n## ")
        .next()
        .unwrap();
    let rows: Vec<_> = matrix
        .lines()
        .filter(|line| line.starts_with("| "))
        .skip(2)
        .collect();
    let discoverable = Kind::ALL.iter().copied().filter(|k| !k.manual_only());
    assert_eq!(rows.len(), discoverable.clone().count());
    for kind in discoverable {
        let team = match kind {
            k if k.chat_only() => "—",
            Kind::Codex => "Native",
            Kind::Pi => "Extension",
            _ => "MCP",
        };
        let resume = if kind.single_turn_chat() || kind == Kind::Oz {
            "—"
        } else if kind.protocol() == Protocol::Acp {
            "ACP"
        } else {
            "✓"
        };
        // Keep the documented model, effort and approval paths explicit for each protocol.
        let (models, effort, approval) = match kind.protocol() {
            Protocol::AppServer | Protocol::Claude | Protocol::Pi => ("✓", "✓", "Action"),
            Protocol::Acp if kind == Kind::DeepAgents => ("ACP", "—", "ACP"),
            Protocol::Acp => ("ACP", "ACP", "ACP"),
            Protocol::Rovo => ("✓", "—", "—"),
            Protocol::Oz => ("ID", "—", "Task"),
            Protocol::Amp | Protocol::Ask | Protocol::CodeArts | Protocol::Zulu => ("ID", "—", "—"),
        };
        let expected = format!(
            "| {} | {team} | {resume} | {models} | {effort} | {approval} |",
            kind.title()
        );
        assert!(
            rows.contains(&expected.as_str()),
            "Expected in ENGINES.md: {expected}"
        );
    }
}
