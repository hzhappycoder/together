use super::*;
use slint::Model;
use std::cell::RefCell;
use together::{
    domain::{Connection, Engine, Kind},
    i18n::Language,
    store::{Profile, Store},
};

#[test]
fn welcome_matches_local_inventory_without_launching_agents() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    Store::open(tmp.path())
        .unwrap()
        .profile(&Profile {
            language: Language::Zh,
            ..Profile::default()
        })
        .unwrap();
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, tmp.path(), || {
            // A sole product is preselected and may request its models immediately.
            together::engine::scan()
                .into_iter()
                .map(|mut e| {
                    e.path = test_engine();
                    e
                })
                .collect()
        })
        .unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    ui.show().unwrap();
    let d = ui.global::<Desk>();
    until(|| !d.get_scanning());
    let products = together::engine::products(&together::engine::scan());
    assert_eq!(d.get_engines().row_count(), products.len());
    for (i, p) in products.iter().enumerate() {
        assert_eq!(
            d.get_engines().row_data(i).unwrap(),
            p.preferred().display().as_str()
        );
    }
    frame(&ui, "local-products", 1100, 850);
    d.set_theme(2);
    if !products.is_empty() {
        d.set_engine_index(0);
        d.invoke_change("engine".into());
        until(|| !d.get_loading());
    }
    frame(&ui, "local-products-dark", 1100, 850);
    d.invoke_action("language".into(), 2);
    frame(&ui, "local-products-en", 1100, 850);
    assert!(state.borrow().runtime.profile().agents.is_empty());
    state.borrow_mut().close(&d).unwrap();
}

#[test]
fn welcome_ignores_legacy_launchers_and_automatically_tries_the_next_connection() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let legacy = vec![fixture(Kind::CustomAcp), fixture(Kind::Codex)];
    Store::open(tmp.path())
        .unwrap()
        .profile(&Profile {
            language: Language::Zh,
            custom: legacy.clone(),
            ..Profile::default()
        })
        .unwrap();
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, tmp.path(), || {
            vec![
                Engine {
                    kind: Kind::Codex,
                    path: failed_engine(),
                },
                fixture(Kind::CodexAcp),
            ]
        })
        .unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    ui.show().unwrap();
    let d = ui.global::<Desk>();
    until(|| !d.get_scanning());
    assert_eq!(d.get_engine_index(), 0);
    assert_eq!(d.get_engines().row_count(), 1);
    d.invoke_action("start".into(), 0);
    until(|| !d.get_starting());
    assert!(!d.get_setup(), "{}", d.get_issue());
    let saved = state.borrow().runtime.profile().clone();
    assert_eq!(saved.custom, legacy);
    assert_eq!(saved.agents.len(), 1);
    assert_eq!(saved.agents[0].engine, fixture(Kind::CodexAcp));
    assert_eq!(saved.agents[0].connection, Connection::Automatic);
    state.borrow_mut().close(&d).unwrap();
}

#[test]
fn unavailable_saved_program_can_be_replaced_from_scan_results() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("codex-acp.py");
    std::fs::copy(test_engine(), &path).unwrap();
    let mut profile = Profile {
        language: Language::Zh,
        ..Default::default()
    };
    Store::open(tmp.path())
        .unwrap()
        .save_agent(
            &mut profile,
            together::domain::Agent {
                name: "管家".into(),
                engine: Engine {
                    kind: Kind::CodexAcp,
                    path: path.clone(),
                },
                connection: Connection::Fixed,
                ..Default::default()
            },
        )
        .unwrap();
    std::fs::remove_file(path).unwrap();
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, tmp.path(), || vec![fixture(Kind::Codex)])
            .unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    ui.show().unwrap();
    let d = ui.global::<Desk>();
    until(|| !d.get_scanning());
    assert!(!d.get_setup());
    d.invoke_action("page".into(), 1);
    d.invoke_action("edit".into(), 1);
    until(|| !d.get_loading());
    assert!(d.get_engines().row_data(0).unwrap().contains("不可用"));
    d.invoke_action("routes".into(), 0);
    assert_eq!(d.get_route_choice(), 2);
    assert!(!d.get_route_options().row_data(2).unwrap().found);
    assert_eq!(
        d.get_route_options().row_data(1).unwrap().title,
        "原生接口 · 应用服务（App Server）"
    );
    d.invoke_action("apply-route".into(), 0);
    until(|| !d.get_loading());
    assert_eq!(d.get_methods().row_data(0).unwrap(), "自动选择");
    d.invoke_action("save".into(), 0);
    assert_eq!(
        state.borrow().runtime.profile().agents[0].engine,
        fixture(Kind::Codex)
    );
    state.borrow_mut().close(&d).unwrap();
}

#[test]
fn connection_picker_unifies_products_and_keeps_each_agents_choice() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let inventory = [
        Kind::Codex,
        Kind::CodexAcp,
        Kind::Claude,
        Kind::ClaudeAcp,
        Kind::Pi,
        Kind::PiAcp,
        Kind::Amp,
        Kind::AmpAcp,
    ]
    .map(fixture)
    .to_vec();
    Store::open(tmp.path())
        .unwrap()
        .profile(&Profile {
            language: Language::Zh,
            ..Profile::default()
        })
        .unwrap();
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, tmp.path(), move || inventory.clone()).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    ui.show().unwrap();
    let d = ui.global::<Desk>();
    until(|| !d.get_scanning());
    let names = d.get_engines();
    for title in ["Codex", "Claude Code", "Pi", "Amp"] {
        assert_eq!(names.iter().filter(|s| s.as_str() == title).count(), 1);
    }
    assert!(!names.iter().any(|s| s.contains("(ACP)")));
    assert_eq!(d.get_methods().row_data(0).unwrap(), "自动选择");
    frame(&ui, "products", 760, 560);
    click(&ui, 487., 233.);
    assert_eq!(d.get_engine_index(), 0);
    until(|| !d.get_loading());
    frame(&ui, "selected-product", 760, 560);
    click(&ui, 556., 233.);
    d.invoke_action("routes".into(), 0);
    assert!(!d.get_route_open());
    ui.window()
        .dispatch_event(platform::WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(487., 279.),
        });
    let rows = ui.window().take_snapshot().unwrap();
    let background = |y: usize| rows.as_bytes()[(760 * y + 420) * 4..][..3].to_vec();
    assert_ne!(background(233), background(279), "selection matches hover");
    assert_ne!(background(233), background(325), "selection lost on leave");
    d.invoke_action("language".into(), 2);
    frame(&ui, "selected-product-en", 760, 560);
    d.invoke_action("language".into(), 1);
    assert_eq!(d.get_engine_index(), 0);
    d.invoke_action("start".into(), 0);
    until(|| !d.get_starting());
    assert!(!d.get_setup(), "{}", d.get_issue());
    let saved = || state.borrow().runtime.profile().agents[0].clone();
    assert_eq!(saved().engine.kind, Kind::Codex);
    assert_eq!(saved().connection, Connection::Automatic);
    d.invoke_action("page".into(), 1);
    d.invoke_action("edit".into(), 1);
    until(|| !d.get_loading());
    assert_eq!(d.get_models().row_data(0).unwrap(), "fake");
    d.set_model("fake".into());
    frame(&ui, "connection-editor", 980, 900);
    click(&ui, 820., 274.);
    assert!(d.get_route_open());
    assert_eq!(d.get_route_choice(), 0);
    assert_eq!(d.get_route_options().row_count(), 3);
    frame(&ui, "editor-connections-zh", 980, 900);
    d.invoke_action("apply-route".into(), 2);
    until(|| !d.get_loading());
    assert_eq!(d.get_models().row_data(0).unwrap(), "acp-test");
    assert!(d.get_model().is_empty() && d.get_level() == 0);
    assert_eq!(saved().engine.kind, Kind::Codex);
    d.invoke_action("cancel".into(), 0);
    d.invoke_action("edit".into(), 1);
    until(|| !d.get_loading());
    assert_eq!(d.get_methods().row_data(0).unwrap(), "自动选择");
    d.invoke_action("cancel".into(), 0);
    d.invoke_action("duplicate".into(), 1);
    d.invoke_action("routes".into(), 0);
    d.invoke_action("apply-route".into(), 2);
    until(|| !d.get_loading());
    d.invoke_action("save".into(), 0);
    assert_eq!(
        state.borrow().runtime.profile().agents[1].engine.kind,
        Kind::CodexAcp
    );
    assert_eq!(saved().engine.kind, Kind::Codex);

    // An explicit model is tied to its original connection even if a higher priority route appears.
    {
        let mut controller = state.borrow_mut();
        let mut a = controller.runtime.profile().agents[1].clone();
        a.connection = Connection::Automatic;
        a.model = "acp-test".into();
        controller.runtime.save_agent(a).unwrap();
        controller
            .runtime
            .update_engines(&[fixture(Kind::Codex), fixture(Kind::CodexAcp)]);
    }
    d.invoke_action("edit".into(), 2);
    until(|| !d.get_loading());
    d.invoke_action("routes".into(), 0);
    let selected = d.get_route_options().row_data(0).unwrap();
    assert!(selected.detail.contains("ACP") && !selected.changes_program);
    assert!(d.get_route_options().row_data(1).unwrap().changes_program);
    d.invoke_action("apply-route".into(), 0);
    assert_eq!(d.get_model(), "acp-test");
    d.invoke_action("save".into(), 0);
    assert_eq!(
        state.borrow().runtime.profile().agents[1].engine.kind,
        Kind::CodexAcp
    );

    // Only the adapter is present. No missing programs are advertised.
    state
        .borrow_mut()
        .runtime
        .update_engines(&[fixture(Kind::ClaudeAcp)]);
    d.invoke_action("language".into(), 2);
    d.invoke_action("edit".into(), 0);
    until(|| !d.get_loading());
    assert_eq!(d.get_engines().row_data(0).unwrap(), "Claude Code");
    assert_eq!(d.get_engine_brands().row_data(0).unwrap().key, "claude");
    d.invoke_action("routes".into(), 0);
    assert_eq!(d.get_route_options().row_count(), 2);
    assert_eq!(
        d.get_route_options().row_data(1).unwrap().title,
        "ACP adapter"
    );
    assert!(d.get_route_options().row_data(1).unwrap().found);
    d.set_theme(2);
    frame(&ui, "connection-adapter-en", 760, 560);
    assert_eq!(d.get_route_choice(), 0);
    d.set_route_open(false);
    d.invoke_action("cancel".into(), 0);

    // A single-protocol engine still exposes the replacement path in the editor.
    {
        let mut controller = state.borrow_mut();
        let mut a = controller.runtime.profile().agents[1].clone();
        a.connection = Connection::Fixed;
        a.engine = Engine {
            kind: Kind::Gemini,
            path: tmp.path().join(if cfg!(windows) {
                "old-gemini.py"
            } else {
                "old-gemini"
            }),
        };
        std::fs::copy(test_engine(), &a.engine.path).unwrap();
        controller.runtime.save_agent(a.clone()).unwrap();
        std::fs::remove_file(&a.engine.path).unwrap();
        controller.runtime.update_engines(&[fixture(Kind::Gemini)]);
    }
    d.invoke_action("edit".into(), 2);
    until(|| !d.get_loading());
    assert_eq!(d.get_engine_index(), 1);
    assert!(d.get_engines().row_data(1).unwrap().contains("old-gemini"));
    assert!(d.get_engines().row_data(0).unwrap().contains("engine.py"));
    d.set_engine_index(0);
    d.invoke_change("engine".into());
    until(|| !d.get_loading());
    d.invoke_action("save".into(), 0);
    assert_eq!(
        state.borrow().runtime.profile().agents[1].engine,
        fixture(Kind::Gemini)
    );
    state.borrow_mut().close(&d).unwrap();
}

#[test]
fn new_agent_reuses_only_the_last_created_engine_model_and_effort() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    chats::chat_profile(&tmp);
    for restart in [false, true] {
        let ui = App::new().unwrap();
        let state = Rc::new(RefCell::new(
            controller::Controller::with_scanner(&ui, tmp.path(), move || {
                let mut engines = vec![fixture(Kind::Codex), fixture(Kind::OpenCode)];
                if restart {
                    engines.push(fixture(Kind::Gemini));
                }
                engines
            })
            .unwrap(),
        ));
        let _timer = controller::bind(&ui, state.clone());
        ui.show().unwrap();
        let d = ui.global::<Desk>();
        until(|| !d.get_scanning());
        d.invoke_action("page".into(), 1);
        if !restart {
            d.invoke_action("edit".into(), 0);
            d.set_agent_name("Reviewer".into());
            d.set_instruction("Private instructions".into());
            d.set_intro("Review code".into());
            d.set_engine_index(1);
            d.invoke_change("engine".into());
            until(|| !d.get_loading());
            d.set_model("acp-reasoning".into());
            d.invoke_change("model".into());
            until(|| !d.get_loading());
            d.set_level(2);
            d.invoke_change("effort".into());
            d.invoke_action("save".into(), 0);
            assert!(!d.get_form(), "{}", d.get_form_error());
            assert_eq!(
                saved_profile(&state.borrow().runtime).agents[1].effort,
                "high"
            );
        }

        d.invoke_action("edit".into(), 0);
        let check = || {
            assert_eq!(
                d.get_engines()
                    .row_data(d.get_engine_index() as usize)
                    .unwrap(),
                "OpenCode"
            );
            assert_eq!(d.get_model(), "acp-reasoning");
            assert_eq!(
                d.get_levels().row_data(d.get_level() as usize).unwrap(),
                if restart { "High" } else { "高" }
            );
            assert!(d.get_agent_name().is_empty() && d.get_directory().is_empty());
            assert!(d.get_instruction().is_empty() && d.get_intro().is_empty());
        };
        check();
        until(|| !d.get_loading());
        check();
        frame(
            &ui,
            if restart {
                "new-agent-en"
            } else {
                "new-agent-zh"
            },
            1100,
            740,
        );
        d.set_engine_index(0);
        d.invoke_change("engine".into());
        assert!(d.get_model().is_empty() && d.get_level() == 0);
        d.invoke_action("cancel".into(), 0);
        if !restart {
            d.invoke_action("language".into(), 2);
        } else {
            state
                .borrow_mut()
                .runtime
                .update_engines(&[fixture(Kind::Codex)]);
            d.invoke_action("edit".into(), 0);
            assert_eq!(d.get_engine_index(), 0);
            assert!(d.get_model().is_empty() && d.get_level() == 0);
            d.invoke_action("cancel".into(), 0);
        }
        state.borrow_mut().close(&d).unwrap();
        ui.hide().unwrap();
    }
}
