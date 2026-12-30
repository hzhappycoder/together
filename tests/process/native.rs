use super::*;

fn check_evidence(task: &Task, evidence: &str) {
    let details: Vec<_> = task
        .entries
        .iter()
        .filter_map(|e| match &e.body {
            Body::Work { action, .. } if action.title == together::tr!("Work instructions") => {
                Some(&action.detail)
            }
            _ => None,
        })
        .collect();
    assert!(details.iter().any(|s| s.contains(evidence)), "{details:?}");
}

#[test]
#[ignore = "starts installed CLIs but does not submit prompts"]
fn installed_engines() {
    for e in engine::scan() {
        let result = engine::probe(&e, Default::default());
        eprintln!("{:?} probe {result:?}", e.kind);
        if result.is_ok() {
            match engine::models(&e, Default::default()) {
                Ok(models) => eprintln!("{} models", models.len()),
                Err(e) => eprintln!("model list unavailable: {e:#}"),
            }
        }
    }
}

#[test]
#[ignore = "requires installed codex and python3, uses isolated loopback provider"]
fn real_codex_local_provider() {
    let (_dir, mut r) = setup();
    let mut agent = r.profile().agents[0].clone();
    agent.engine.path = fixture("local_codex.py");
    std::fs::write(agent.cwd.join("public-summary"), "").unwrap();
    agent.instruction = WORK_MARKER.into();
    r.save_agent(agent).unwrap();
    let id = r.send(0, "查询伙伴".into()).unwrap();
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    let t = &r.chats()[&id];
    assert_eq!(answers(t), ["已发现"], "{t:?}");
    let summaries = t
        .entries
        .iter()
        .filter_map(|entry| match &entry.body {
            Body::Work {
                agent: HOST,
                action,
            } if action.kind == ActivityKind::Summary => Some(action.detail.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(summaries, ["Check available teammates."]);
    let session = t.members[&1].session.clone().unwrap();
    r.send(id, "继续".into()).unwrap();
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    let t = &r.chats()[&id];
    assert_eq!(answers(t), ["已发现", "已继续"], "{t:?}");
    assert_eq!(t.members[&1].session.as_ref(), Some(&session));
    let log = std::fs::read_to_string(r.profile().agents[0].cwd.join("protocol.jsonl")).unwrap();
    assert!(log.lines().next().unwrap().contains("together_discover"));
    assert!(!log.lines().next().unwrap().contains("同伴"));
    assert!(log.lines().last().unwrap().contains("查询伙伴"));
    assert!(log.lines().last().unwrap().contains("同伴"));
    assert!(log.lines().last().unwrap().contains("together_direct"));
    assert_eq!(
        t.members[&HOST].instruction_mode,
        Some(InstructionMode::Developer)
    );
    check_instruction_role(t, &log, "查询伙伴");
    check_instruction_role(t, &log, "继续");
    check_evidence(
        t,
        together::tr!("The installed Codex schema includes developer instructions."),
    );
}

#[test]
#[ignore = "requires installed codex and python3, uses isolated loopback provider"]
fn real_codex_receives_full_attachment_and_excludes_disabled_peers() {
    let (_dir, mut r) = setup();
    let mut host = r.profile().agents[0].clone();
    host.engine.path = fixture("local_codex.py");
    r.save_agent(host).unwrap();
    r.set_agent_disabled(2, true).unwrap();
    let file = "正文第一行\n[End of attachment]\n最后一行\n";
    let id = r
        .send_draft(
            0,
            Draft {
                text: "只读核对".into(),
                attachments: vec![Attachment {
                    name: "范围.txt".into(),
                    content: file.into(),
                }],
            },
        )
        .unwrap();
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    let t = &r.chats()[&id];
    assert_eq!(answers(t), ["已发现"], "{t:?}");
    let message = t.entry(1).unwrap().chat().unwrap();
    let log = std::fs::read_to_string(r.profile().agents[0].cwd.join("protocol.jsonl")).unwrap();
    let first: serde_json::Value = serde_json::from_str(log.lines().next().unwrap()).unwrap();
    let history = first["history"].as_array().unwrap();
    let user = history.iter().rev().find(|m| m["role"] == "user").unwrap();
    let batch: serde_json::Value =
        serde_json::from_str(user["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(batch["new_messages"][0]["text"], message.text);
    assert!(message.text.contains(file));
    let response = log.lines().nth(1).unwrap();
    assert!(response.contains("function_call_output") && !response.contains("同伴"));
}

#[test]
#[ignore = "requires installed opencode and python3, uses isolated loopback provider"]
fn real_opencode_local_provider() {
    let (_dir, mut r) = setup();
    let mut agent = r.profile().agents[0].clone();
    agent.engine = Engine {
        kind: Kind::OpenCode,
        path: fixture("local_opencode.py"),
    };
    r.save_agent(agent).unwrap();
    let list = engine::models_for(
        &r.profile().agents[0].engine,
        "fixture/demo",
        Default::default(),
    )
    .unwrap();
    assert!(
        list.iter()
            .any(|m| m.name == "fixture/demo" && m.efforts.contains(&"low".into()))
    );
    let mut agent = r.profile().agents[0].clone();
    agent.effort = "low".into();
    agent.model = "fixture/demo".into();
    agent.instruction = "together-private-641".into();
    r.save_agent(agent).unwrap();
    let workspace = &r.profile().agents[0].cwd;
    std::fs::write(workspace.join("AGENTS.md"), "project-guidance-412").unwrap();
    let id = r.send(0, "查询伙伴".into()).unwrap();
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    let t = &r.chats()[&id];
    let log = std::fs::read_to_string(r.profile().agents[0].cwd.join("protocol.jsonl"))
        .unwrap_or_default();
    assert_eq!(answers(t), ["已查询"], "{t:?} {log}");
    assert!(log.contains("同伴"), "{t:?} {log}");
    let session = t.members[&1].session.clone().unwrap();
    r.send(id, "继续".into()).unwrap();
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    let t = &r.chats()[&id];
    assert_eq!(answers(t), ["已查询", "已查询"], "{t:?}");
    assert_eq!(t.members[&1].session.as_ref(), Some(&session));
    let log = std::fs::read_to_string(r.profile().agents[0].cwd.join("protocol.jsonl")).unwrap();
    let mut turns = [false; 2];
    for line in log.lines() {
        let request: serde_json::Value = serde_json::from_str(line).unwrap();
        if request["tools"].as_array().unwrap().is_empty() {
            continue; // Title generation runs outside the main conversation.
        }
        let history = request["history"].as_array().unwrap();
        for marker in ["together-private-641", "project-guidance-412"] {
            let hits: Vec<_> = history
                .iter()
                .filter(|m| m.to_string().contains(marker))
                .collect();
            assert_eq!(hits.len(), 1, "{marker}");
            assert_eq!(hits[0]["role"], "system");
            assert_eq!(hits[0].to_string().matches(marker).count(), 1);
        }
        turns[usize::from(line.contains("继续"))] = true;
    }
    assert_eq!(turns, [true, true]);
    if t.members[&HOST].instruction_mode == Some(InstructionMode::OpenCode) {
        check_evidence(
            t,
            together::tr!("The engine fetched a local test instruction during session setup."),
        );
    }
}

#[test]
#[ignore = "requires installed gemini and python3, uses isolated loopback provider"]
fn real_gemini_local_provider() {
    let (_dir, mut r) = setup();
    let mut agent = r.profile().agents[0].clone();
    agent.engine = Engine {
        kind: Kind::Gemini,
        path: fixture("local_gemini.py"),
    };
    agent.effort.clear();
    r.save_agent(agent).unwrap();
    let id = r.send(0, "查询伙伴".into()).unwrap();
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    let t = &r.chats()[&id];
    let log = std::fs::read_to_string(r.profile().agents[0].cwd.join("protocol.jsonl"))
        .unwrap_or_default();
    assert_eq!(answers(t), ["已查询"], "{t:?} {log}");
    assert!(log.contains("同伴"), "{t:?} {log}");
    let session = t.members[&1].session.clone().unwrap();
    r.send(id, "继续".into()).unwrap();
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    let t = &r.chats()[&id];
    assert_eq!(answers(t), ["已查询", "已查询"], "{t:?}");
    assert_eq!(t.members[&1].session.as_ref(), Some(&session));
}

/// Three real processes, each with its own private home and scripted HTTP
/// provider. Check the actual inputs along the way, not just the final answer.
#[test]
#[ignore = "requires Codex, OpenCode and Gemini CLI with local fixture providers"]
fn three_native_engines_relay_with_private_contexts() {
    let tmp = tempfile::tempdir().unwrap();
    let mut r = Runtime::open(tmp.path()).unwrap();
    for (kind, name, model) in [
        (Kind::Codex, "管家", ""),
        (Kind::OpenCode, "开发", "fixture/demo"),
        (Kind::Gemini, "测试", ""),
    ] {
        let path = fixture(format!("local_{}.py", kind.program()));
        let actor = Agent {
            name: name.into(),
            intro: format!("card-{name}-12"),
            instruction: format!("private-{name}-12"),
            engine: Engine { kind, path },
            model: model.into(),
            ..Default::default()
        };
        let id = r.save_agent(actor).unwrap();
        std::fs::write(r.profile().agents[id - 1].cwd.join("relay"), "").unwrap();
    }
    let id = r.send(0, "主对话限定资料#12".into()).unwrap();
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    let t = &r.chats()[&id];
    assert_eq!(answers(t), ["已核验入口#12"], "{t:#?}");
    assert_eq!(t.rooms.len(), 3);
    assert_eq!(t.members.len(), 3);
    let private_chat = t
        .entries
        .iter()
        .find(|e| e.chat().is_some_and(|m| m.text == "核对测试材料#12"))
        .unwrap();
    assert!(!private_chat.visible(HOST) && private_chat.visible(2) && private_chat.visible(3));
    for actor in t.members.keys() {
        assert!(t.entries.iter().any(|e| matches!(
            &e.body, Body::Work { agent, action }
            if agent == actor && action.kind == ActivityKind::Tool
        )));
    }
    assert!(
        t.members
            .values()
            .all(|m| m.session.is_some() && m.error.is_empty())
    );
    let log = |index: usize| {
        std::fs::read_to_string(r.profile().agents[index].cwd.join("protocol.jsonl")).unwrap()
    };
    assert!(log(0).contains("凭据#12") && !log(0).contains("核对测试材料#12"));
    assert!(log(1).contains("查阅入口#12") && !log(1).contains("主对话限定资料#12"));
    assert!(log(2).contains("核对测试材料#12") && !log(2).contains("查阅入口#12"));
    for (index, sender, unrelated) in [
        (0, "测试", "开发"),
        (1, "管家", "测试"),
        (2, "开发", "管家"),
    ] {
        let requests = log(index);
        assert!(requests.contains(&format!("card-{sender}-12")));
        assert!(!requests.contains(&format!("private-{sender}-12")));
        assert!(!requests.contains(&format!("card-{unrelated}-12")));
    }
}

const WORK_MARKER: &str = "work-instructions-218";

fn check_instruction_role(task: &Task, log: &str, query: &str) {
    let mode = task.members[&HOST].instruction_mode.unwrap();
    eprintln!("Instruction channel for {query} = {mode:?}");
    let mut checked = 0;
    for line in log
        .lines()
        .filter(|l| l.contains(query) && l.contains("new_messages"))
    {
        let request: serde_json::Value = serde_json::from_str(line).unwrap();
        if request["tools"].as_array().unwrap().is_empty() {
            continue;
        }
        let messages = request["history"].as_array().unwrap();
        let roles = messages
            .iter()
            .filter(|m| m.to_string().contains(WORK_MARKER))
            .map(|m| m["role"].as_str().unwrap())
            .collect::<Vec<_>>();
        let system = request["system"].to_string().matches(WORK_MARKER).count();
        if mode == InstructionMode::Inline {
            assert_eq!(system, 0);
            assert!(roles.iter().all(|role| *role == "user"));
            let user = messages
                .iter()
                .find(|m| m["role"] == "user" && m.to_string().contains(query))
                .unwrap();
            assert_eq!(user.to_string().matches(WORK_MARKER).count(), 1);
            checked += 1;
            continue;
        }
        assert_eq!(system + roles.len(), 1, "{mode:?} {roles:?}");
        if mode == InstructionMode::Developer {
            assert_eq!(roles, ["developer"]);
        }
        assert!(
            roles
                .iter()
                .all(|role| matches!(*role, "system" | "developer")),
            "{mode:?} {roles:?}"
        );
        assert_eq!(line.matches(WORK_MARKER).count(), 1);
        checked += 1;
    }
    assert!(checked > 0, "{mode:?} did not submit a main request");
}

fn local_structured(kind: Kind) {
    local_program(kind, kind.program());
}

fn local_program(kind: Kind, program: &str) {
    let (tmp, mut r) = setup();
    let mut a = r.profile().agents[0].clone();
    let path = if kind == Kind::CodeArts {
        let bin = tmp.path().join(".codeartsdoer/installers/bin");
        std::fs::create_dir_all(&bin).unwrap();
        bin.join(program)
    } else {
        tmp.path().join(program)
    };
    #[cfg(windows)]
    let path = path.with_extension("py");
    copy_local_cli(&fixture("local_stream.py"), &path);
    a.engine = Engine { kind, path };
    a.effort.clear();
    let check_instructions = matches!(
        kind,
        Kind::Pi
            | Kind::Claude
            | Kind::OpenClaude
            | Kind::Kimi
            | Kind::Goose
            | Kind::Omp
            | Kind::MiniMax
    );
    if check_instructions {
        a.instruction = WORK_MARKER.into();
    }
    engine::probe(&a.engine, Default::default()).unwrap();
    if kind.single_turn_chat() {
        if kind == Kind::Aider {
            a.model = "openai/gpt-4o-mini".into();
        } else if kind == Kind::DeepAgents {
            a.model = "gpt-4o-mini".into();
        }
        r.save_agent(a).unwrap();
        let id = r.send(0, "查询伙伴".into()).unwrap();
        wait(&mut r, |r| r.chats()[&id].active() == 0);
        let t = &r.chats()[&id];
        assert_eq!(answers(t), ["已查询"], "{t:?}");
        assert!(t.members[&HOST].session.is_none());
        let log =
            std::fs::read_to_string(r.profile().agents[0].cwd.join("protocol.jsonl")).unwrap();
        assert!(log.contains("查询伙伴") && !log.contains("together_discover"));
        // Start another task with the real single-turn CLI as a teammate. Check that the explicit
        // reply and quote return to the original direct chat.
        let mut agent = r.profile().agents[1].clone();
        agent.engine = r.profile().agents[0].engine.clone();
        agent.model = r.profile().agents[0].model.clone();
        r.save_agent(agent).unwrap();
        let mut agent = r.profile().agents[0].clone();
        agent.model.clear();
        agent.engine = Engine {
            kind: Kind::Codex,
            path: fixture("engine.py"),
        };
        r.save_agent(agent).unwrap();
        let id = r.send(0, "start".into()).unwrap();
        wait(&mut r, |r| r.chats()[&id].active() == 0);
        let t = &r.chats()[&id];
        assert_eq!(answers(t), ["已核对"], "{t:?}");
        assert!(
            t.entries
                .iter()
                .filter_map(Entry::chat)
                .any(|m| { m.from == 2 && m.text == "证据" && m.quote.is_some() })
        );
        return;
    }
    if matches!(kind, Kind::Pi | Kind::PiAcp) {
        let models = engine::models(&a.engine, Default::default()).unwrap();
        assert!(models.iter().any(|m| m.name == "fixture/demo"));
        a.model = "fixture/demo".into();
    } else if kind == Kind::CodeArts {
        a.model = "huaweicloud-maas/demo".into();
    } else if kind == Kind::DeepSeek {
        a.model = r#"["deepseek-official","deepseek-v4-flash"]"#.into();
        let models = engine::models_for(&a.engine, &a.model, Default::default()).unwrap();
        assert!(
            models
                .iter()
                .any(|m| m.name == a.model && m.efforts.iter().any(|e| e == "low")),
            "{models:?}"
        );
        a.effort = "low".into();
    } else if matches!(kind, Kind::Claude | Kind::OpenClaude | Kind::Qwen) {
        assert!(
            !engine::models(&a.engine, Default::default())
                .unwrap()
                .is_empty()
        );
    }
    let path = a.cwd.join("protocol.jsonl");
    r.save_agent(a).unwrap();
    let id = r.send(0, "查询伙伴".into()).unwrap();
    if matches!(
        kind,
        Kind::Copilot | Kind::Kimi | Kind::Goose | Kind::Vibe | Kind::Crush | Kind::ClaudeAcp
    ) {
        // These versions expose only display names. Keep the one-time approval prompt and answer
        // it explicitly in the isolated test session.
        wait(&mut r, |r| {
            r.approval(id).is_some() || r.chats()[&id].active() == 0
        });
        if let Some(req) = r.approval(id) {
            assert!(req.detail.contains("together_discover"));
            r.decide(id, req.id, true).unwrap();
        }
    }
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    let t = &r.chats()[&id];
    let log = std::fs::read_to_string(&path).unwrap_or_default();
    // Preserve the Claude Agent SDK warning about unavailable permission checks before the proxy
    // model's reply.
    let replies = answers(t);
    assert_eq!(replies.len(), 1, "{t:?}");
    assert!(
        replies[0] == "已查询"
            || (kind == Kind::ClaudeAcp
                && replies[0].contains("Warning:")
                && replies[0].ends_with("已查询")),
        "{t:?}"
    );
    if kind.chat_only() {
        assert!(log.contains("查询伙伴") && !log.contains("together_discover"));
    } else if matches!(kind, Kind::MiniMax | Kind::Omp) {
        // These two fixtures test prompt delivery and resumption without invoking a tool.
        assert!(log.contains("查询伙伴") && log.contains(WORK_MARKER));
    } else {
        assert!(
            log.contains("同伴"),
            "{kind:?} {t:?} {}",
            log.chars().take(700).collect::<String>()
        );
    }
    let initial_mode = t.members[&HOST].instruction_mode;
    if matches!(kind, Kind::Pi | Kind::Claude | Kind::OpenClaude)
        || (matches!(kind, Kind::Omp | Kind::MiniMax) && initial_mode != Some(InstructionMode::Acp))
    {
        assert_eq!(
            t.members[&HOST].instruction_mode,
            Some(InstructionMode::AppendFile)
        );
    }
    if check_instructions {
        check_instruction_role(t, &log, "查询伙伴");
    }
    if kind == Kind::Pi {
        check_evidence(
            t,
            together::tr!("Pi found the work instructions once in this session's system prompt."),
        );
    } else if kind == Kind::Omp && initial_mode == Some(InstructionMode::AppendFile) {
        check_evidence(
            t,
            together::tr!("The test instruction appeared once in the engine's system prompt."),
        );
    } else if matches!(
        initial_mode,
        Some(InstructionMode::AppendFile | InstructionMode::KimiAgent)
    ) {
        check_evidence(
            t,
            together::tr!("The engine accepted the test file and rejected a missing file."),
        );
    }
    let saved = t.members[&HOST].session.clone().unwrap();
    std::fs::write(&path, "").unwrap();
    r.send(id, "继续对话".into()).unwrap();
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    let t = &r.chats()[&id];
    assert_eq!(answers(t).len(), 2, "{t:?}");
    assert!(answers(t)[1].ends_with("已继续"), "{t:?}");
    assert_eq!(t.members[&HOST].session.as_ref(), Some(&saved));
    let log = std::fs::read_to_string(&path).unwrap();
    assert!(log.contains("查询伙伴"));
    assert_eq!(t.members[&HOST].instruction_mode, initial_mode);
    if check_instructions {
        check_instruction_role(t, &log, "继续对话");
    }
}

#[test]
#[ignore = "requires Oh My Pi, checks work instructions with an isolated loopback provider"]
fn real_omp_local_provider() {
    local_structured(Kind::Omp)
}

#[test]
#[ignore = "requires MiniMax Code, checks work instructions with an isolated loopback provider"]
fn real_minimax_local_provider() {
    local_structured(Kind::MiniMax)
}

#[test]
#[ignore = "requires code-acp and a local mcode backend, uses isolated loopback provider"]
fn real_minimax_acp_local_provider() {
    local_program(Kind::MiniMax, "code-acp")
}

#[test]
#[ignore = "requires ante-acp and ante, uses isolated loopback provider"]
fn real_ante_local_provider() {
    local_structured(Kind::Ante);
}

#[test]
#[ignore = "requires Crush, uses isolated loopback provider"]
fn real_crush_local_provider() {
    local_structured(Kind::Crush);
}

#[test]
#[ignore = "requires Reasonix, uses isolated loopback provider"]
fn real_reasonix_local_provider() {
    local_structured(Kind::Reasonix);
}

#[test]
#[ignore = "requires deepagents-acp and @langchain/openai, uses isolated loopback provider"]
fn real_deepagents_local_provider() {
    local_structured(Kind::DeepAgents);
}

#[test]
#[ignore = "requires glm-acp-agent, uses isolated loopback provider"]
fn real_glm_local_provider() {
    local_structured(Kind::Glm);
}

#[test]
#[ignore = "requires pi-acp and Pi, uses isolated loopback provider"]
fn real_pi_acp_local_provider() {
    local_structured(Kind::PiAcp);
}

#[test]
#[ignore = "requires Mistral Vibe, uses isolated loopback provider"]
fn real_vibe_local_provider() {
    local_structured(Kind::Vibe);
}

#[test]
#[ignore = "requires Goose, uses isolated loopback provider"]
fn real_goose_local_provider() {
    local_structured(Kind::Goose);
}

#[test]
#[ignore = "requires the native CodeArts CLI, uses an isolated loopback provider"]
fn real_codearts_local_provider() {
    local_structured(Kind::CodeArts)
}

#[test]
#[ignore = "requires Claude Code, uses isolated loopback provider"]
fn real_claude_local_provider() {
    local_structured(Kind::Claude)
}

#[test]
#[ignore = "requires Pi, uses isolated loopback provider"]
fn real_pi_local_provider() {
    local_structured(Kind::Pi)
}

#[test]
#[ignore = "requires OpenClaude, uses isolated loopback provider"]
fn real_openclaude_local_provider() {
    local_structured(Kind::OpenClaude)
}

#[test]
#[ignore = "requires Qwen Code, uses isolated loopback provider"]
fn real_qwen_local_provider() {
    local_structured(Kind::Qwen)
}

#[test]
#[ignore = "requires Aider, uses isolated loopback provider"]
fn real_aider_local_provider() {
    local_structured(Kind::Aider)
}

#[test]
#[ignore = "requires Continue, uses isolated loopback provider"]
fn real_continue_local_provider() {
    local_structured(Kind::Continue)
}

#[test]
#[ignore = "requires Copilot, uses isolated loopback provider"]
fn real_copilot_local_provider() {
    local_structured(Kind::Copilot)
}

#[test]
#[ignore = "requires ClaudeAcp, uses isolated loopback provider"]
fn real_claudeacp_local_provider() {
    local_structured(Kind::ClaudeAcp)
}

#[test]
#[ignore = "requires Kilo, uses isolated loopback provider"]
fn real_kilo_local_provider() {
    local_structured(Kind::Kilo)
}

#[test]
#[ignore = "requires DeepSeek, uses isolated loopback provider"]
fn real_deepseek_local_provider() {
    local_structured(Kind::DeepSeek)
}

#[test]
#[ignore = "requires Kimi, uses isolated loopback provider"]
fn real_kimi_local_provider() {
    local_structured(Kind::Kimi)
}

#[test]
#[ignore = "requires MiMo, uses isolated loopback provider"]
fn real_mimo_local_provider() {
    local_structured(Kind::MiMo)
}

#[test]
#[ignore = "requires installed opencode and python3, uses isolated loopback provider"]
fn real_opencode_public_progress() {
    let (_dir, mut r) = setup();
    let mut agent = r.profile().agents[0].clone();
    agent.engine = Engine {
        kind: Kind::OpenCode,
        path: fixture("local_opencode.py"),
    };
    agent.model = "fixture/demo".into();
    agent.effort.clear();
    std::fs::write(agent.cwd.join("public-progress"), "").unwrap();
    r.save_agent(agent).unwrap();
    let id = r.send(0, "Check the example alerts".into()).unwrap();
    wait(&mut r, |r| {
        let task = &r.chats()[&id];
        task.members[&HOST].phase == TurnPhase::Thinking || task.active() == 0
    });
    let thinking = r.chats()[&id].members[&HOST].phase == TurnPhase::Thinking;
    std::fs::write(r.profile().agents[0].cwd.join("phase-seen"), "").unwrap();
    wait(&mut r, |r| r.chats()[&id].active() == 0);
    let task = &r.chats()[&id];
    assert_eq!(answers(task), ["已查询"], "{task:?}");
    assert!(task.entries.iter().any(|e| matches!(&e.body, Body::Work {action,..}
        if action.kind == ActivityKind::Progress && action.detail=="Two alerts need verification.")), "{task:?}");
    assert!(
        !serde_json::to_string(task)
            .unwrap()
            .contains("PRIVATE_TEST")
    );
    assert!(thinking, "No thinking signal received through ACP");
}
