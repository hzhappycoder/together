use super::*;

#[test]
fn settings_apply_immediately_and_restore_the_saved_layout() {
    use i_slint_core::items::AccessibleRole::{Button, RadioButton, Switch};
    use std::cell::RefCell;
    use together::domain::Kind;
    platform::set_platform(Box::new(Headless)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    chats::chat_profile(&tmp);
    {
        let ui = App::new().unwrap();
        let scanner = scans([vec![fixture(Kind::Codex), fixture(Kind::Gemini)], vec![]]);
        let state = Rc::new(RefCell::new(
            controller::Controller::with_scanner(&ui, tmp.path(), scanner).unwrap(),
        ));
        let _timer = controller::bind(&ui, state.clone());
        let d = ui.global::<Desk>();
        ui.show().unwrap();
        until(|| !d.get_scanning());
        d.invoke_action("page".into(), 2);
        assert_eq!(d.get_detected_count(), 2);
        frame(&ui, "settings-system-zh", 1440, 900);
        let select = |role, label: &str| {
            let controls = control_bounds(&ui, role, label);
            assert_eq!(controls.len(), 1, "Expected a single {label} control");
            let point = controls[0].center();
            click(&ui, point.x, point.y);
        };
        select(RadioButton, together::tr!("Light"));
        assert_eq!(d.get_theme(), 1);
        select(Switch, together::tr!("Reduce motion"));
        assert!(d.get_reduced());
        frame(&ui, "settings-light-zh", 1440, 900);
        d.set_left(300.);
        d.set_right(500.);
        select(Button, together::tr!("Reset column widths"));
        assert_eq!((d.get_left(), d.get_right()), (244., 412.));
        select(Button, together::tr!("Rescan"));
        until(|| !d.get_scanning());
        assert_eq!(d.get_detected_count(), 0);
        select(RadioButton, together::tr!("System default"));
        assert_eq!(d.get_theme(), 0);
        select(RadioButton, together::tr!("Dark"));
        assert_eq!(d.get_theme(), 2);
        d.invoke_action("language".into(), 2);
        frame(&ui, "settings-dark-en", 1440, 900);
        d.set_left(320.);
        d.set_data_dir(format!("/home/{}Together", "long-folder-name/".repeat(12)).into());
        frame(&ui, "settings-narrow-en", 760, 560);
        ui.window()
            .dispatch_event(platform::WindowEvent::PointerScrolled {
                position: slint::LogicalPosition::new(550., 400.),
                delta_x: 0.,
                delta_y: -1400.,
            });
        frame(&ui, "settings-path-en", 760, 560);
        state.borrow_mut().close(&d).unwrap();
        ui.hide().unwrap();
    }
    let ui = App::new().unwrap();
    let mut ctrl = controller::Controller::with_scanner(&ui, tmp.path(), Vec::new).unwrap();
    let d = ui.global::<Desk>();
    assert_eq!(d.get_language(), 2);
    assert_eq!(d.get_theme(), 2);
    assert!(d.get_reduced());
    assert_eq!((d.get_left(), d.get_right()), (320., 412.));
    ctrl.close(&d).unwrap();
}

#[test]
fn data_folder_switch_keeps_the_draft_and_applies_before_quit() {
    use std::cell::RefCell;
    use together::{i18n::Language, store::Store};

    platform::set_platform(Box::new(Headless)).unwrap();
    let home = tempfile::tempdir().unwrap();
    let parent = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    chats::chat_profile(&home);
    let last;
    {
        let ui = App::new().unwrap();
        let state = Rc::new(RefCell::new(
            controller::Controller::with_scanner(&ui, home.path(), Vec::new).unwrap(),
        ));
        let _timer = controller::bind(&ui, state.clone());
        let d = ui.global::<Desk>();
        ui.show().unwrap();
        until(|| !d.get_scanning());
        d.set_draft("保留 draft".into());
        d.invoke_action("page".into(), 2);
        d.set_theme(1);
        let target = state
            .borrow()
            .runtime
            .migration_target(parent.path())
            .unwrap();
        {
            let mut ctrl = state.borrow_mut();
            ctrl.begin_migration(&d, target.clone()).unwrap();
            assert!(d.get_moving_data());
            ctrl.action(&ui, "page", 0).unwrap();
            ctrl.action(&ui, "language", 2).unwrap();
            assert_eq!(d.get_page(), 2);
            assert_eq!(d.get_language(), 1);
            frame(&ui, "settings-migration-zh", 1024, 840);
        }
        until(|| !d.get_moving_data());
        assert!(d.get_error().is_empty(), "{}", d.get_error());
        assert_eq!(d.get_data_dir(), target.to_str().unwrap());
        assert!(d.get_data_updated());
        frame(&ui, "settings-migrated-zh", 1024, 840);
        assert_eq!(state.borrow().runtime.root(), target);
        assert_eq!(d.get_page(), 2);
        d.invoke_action("language".into(), 2);
        d.invoke_action("page".into(), 0);
        assert_eq!(d.get_draft(), "保留 draft");
        let original = Store::open(home.path()).unwrap().load().unwrap().0;
        assert_eq!(original.language, Language::Zh);
        assert_eq!(original.layout.theme, 1);
        assert_eq!(
            saved_profile(&state.borrow().runtime).language,
            Language::En
        );

        // Closing the window before the next timer tick still commits the verified copy.
        d.invoke_action("page".into(), 2);
        d.set_theme(2);
        let mut ctrl = state.borrow_mut();
        last = ctrl.runtime.migration_target(second.path()).unwrap();
        ctrl.begin_migration(&d, last.clone()).unwrap();
        frame(&ui, "settings-migration-en", 760, 560);
        ctrl.close(&d).unwrap();
        assert!(!d.get_moving_data());
        ui.hide().unwrap();
    }
    let ui = App::new().unwrap();
    let mut ctrl = controller::Controller::with_scanner(&ui, home.path(), Vec::new).unwrap();
    let d = ui.global::<Desk>();
    assert_eq!(d.get_data_dir(), last.to_str().unwrap());
    assert_eq!(d.get_language(), 2);
    assert_eq!(d.get_theme(), 2);
    ctrl.close(&d).unwrap();
}

#[test]
fn localized_effort_preserves_protocol_values_on_refresh_edit_and_save() {
    use slint::Model;
    use std::cell::RefCell;
    use together::{
        domain::{Agent, Engine, Kind},
        i18n::{Language, effort_label},
        store::{Profile, Store},
    };
    platform::set_platform(Box::new(Headless)).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let engine = Engine {
        kind: Kind::Codex,
        path: test_engine(),
    };
    let mut profile = Profile {
        language: Language::Zh,
        ..Profile::default()
    };
    let legacy = "vendor-v2";
    Store::open(temp.path())
        .unwrap()
        .save_agent(
            &mut profile,
            Agent {
                name: "Reviewer".into(),
                engine,
                model: "fake".into(),
                effort: legacy.into(),
                ..Agent::default()
            },
        )
        .unwrap();
    let saved = || {
        let bytes = std::fs::read(temp.path().join("profile.json")).unwrap();
        serde_json::from_slice::<Profile>(&bytes).unwrap().agents[0]
            .effort
            .clone()
    };
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, temp.path(), || vec![fixture(Kind::Codex)])
            .unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    ui.show().unwrap();
    let d = ui.global::<Desk>();
    let selected = || d.get_levels().row_data(d.get_level() as usize).unwrap();
    until(|| !d.get_scanning());
    d.invoke_action("page".into(), 1);
    d.invoke_action("edit".into(), 1);
    // The model list omits the saved value. It should survive a refresh.
    assert_eq!(selected(), legacy);
    until(|| !d.get_loading());
    assert_eq!(d.get_levels().row_count(), 3);
    assert_eq!(selected(), legacy);
    d.invoke_action("save".into(), 0);
    assert_eq!(saved(), legacy);

    d.invoke_action("edit".into(), 1);
    until(|| !d.get_loading());
    d.set_level(1);
    d.invoke_change("effort".into());
    let zh = selected();
    assert_eq!(zh, effort_label("low"));
    assert_ne!(zh, "low");
    d.invoke_action("save".into(), 0);
    assert_eq!(saved(), "low");

    d.invoke_action("page".into(), 2);
    d.invoke_action("language".into(), 2);
    d.invoke_action("page".into(), 1);
    d.invoke_action("edit".into(), 1);
    until(|| !d.get_loading());
    assert_eq!(selected(), effort_label("low"));
    assert_ne!(selected(), zh);
    d.invoke_action("save".into(), 0);
    assert_eq!(saved(), "low");
    d.invoke_action("edit".into(), 1);
    until(|| !d.get_loading());
    d.set_level(0);
    d.invoke_change("effort".into());
    d.invoke_action("save".into(), 0);
    assert_eq!(saved(), "");
    state.borrow_mut().close(&d).unwrap();
}

#[test]
fn failed_probe_retries_then_permission_waits_for_the_current_task() {
    use slint::Model;
    use std::cell::RefCell;
    use together::{
        domain::*,
        store::{Profile, Store},
    };
    platform::set_platform(Box::new(Headless)).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let broken = |kind| Engine {
        kind,
        path: failed_engine(),
    };
    let scanner = scans([
        vec![
            broken(Kind::Codex),
            broken(Kind::CodexAcp),
            broken(Kind::Gemini),
        ],
        vec![fixture(Kind::Codex), broken(Kind::Gemini)],
    ]);
    Store::open(temp.path())
        .unwrap()
        .profile(&Profile {
            language: together::i18n::Language::Zh,
            ..Default::default()
        })
        .unwrap();
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, temp.path(), scanner).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    ui.show().unwrap();
    let d = ui.global::<Desk>();
    until(|| !d.get_scanning());
    assert_eq!(d.get_engine_index(), -1);
    d.set_engine_index(0);
    d.invoke_action("start".into(), 0);
    until(|| !d.get_starting());
    assert!(d.get_setup() && !d.get_issue().is_empty());
    assert_eq!(d.get_engine_index(), 0);
    assert!(state.borrow().runtime.profile().agents.is_empty());
    frame(&ui, "probe-failed", 760, 560);
    assert!(d.get_issue().contains("无法连接到 Codex"));
    assert!(!d.get_issue().contains("ACP"));
    d.invoke_action("language".into(), 2);
    d.invoke_action("start".into(), 0);
    until(|| !d.get_starting());
    assert!(d.get_issue().contains("Couldn’t connect to Codex"));
    frame(&ui, "probe-failed-en", 760, 560);
    d.invoke_action("language".into(), 1);
    d.invoke_action("scan".into(), 0);
    until(|| !d.get_scanning());
    assert_eq!(d.get_engine_index(), 0);
    d.invoke_action("start".into(), 0);
    d.invoke_action("start".into(), 0);
    until(|| !d.get_setup());
    assert_eq!(state.borrow().runtime.profile().agents.len(), 1);
    d.set_draft("permission".into());
    d.invoke_action("send".into(), 0);
    until(|| d.get_approval() > 0);
    assert_eq!(d.get_review(), 0);
    d.invoke_action("new".into(), 0);
    assert_eq!(d.get_approval(), 0);
    assert!(d.get_history().row_data(0).unwrap().pending_approval);
    d.invoke_action("select".into(), 1);
    frame(&ui, "permission-pinned", 760, 560);
    click(&ui, 355., 383.);
    assert!(d.get_review() > 0 && d.get_approval_detail().contains("git status"));
    frame(&ui, "permission", 760, 560);
    d.invoke_action("later".into(), 0);
    assert!(d.get_review() == 0 && d.get_busy());
    d.invoke_action("status".into(), 0);
    let _ = ui.window().take_snapshot().unwrap();
    click(&ui, 634., 487.);
    until(|| !d.get_busy());
    assert_eq!(d.get_messages().row_data(1).unwrap().text, "accept");
    assert!(d.get_review() == 0 && d.get_approval() == 0);
    d.invoke_action("page".into(), 1);
    d.invoke_action("edit".into(), 1);
    d.set_engine_index(1);
    d.invoke_change("engine".into());
    until(|| !d.get_loading());
    assert!(d.get_model_hint().contains("默认值"));
    frame(&ui, "editor-model-failed", 960, 700);
    assert!(d.get_models().row_count() == 0 && d.get_levels().row_count() == 1);
    d.set_engine_index(0);
    d.invoke_change("engine".into());
    until(|| !d.get_loading());
    assert_eq!(d.get_models().row_count(), 1);
    d.invoke_action("cancel".into(), 0);
}

#[test]
fn language_onboarding_switch_and_restart() {
    use slint::Model;
    use std::cell::RefCell;
    use together::{
        domain::*,
        i18n::{self, Language},
        store::{Profile, Store},
    };
    platform::set_platform(Box::new(Headless)).unwrap();
    let temp = tempfile::tempdir().unwrap();
    // Simulate a version of profile.json from before the language selector.
    let mut profile = serde_json::to_value(Profile {
        custom: vec![Engine {
            kind: Kind::CustomAcp,
            path: test_engine(),
        }],
        ..Default::default()
    })
    .unwrap();
    profile.as_object_mut().unwrap().remove("language");
    let path = temp.path().join("profile.json");
    std::fs::write(&path, serde_json::to_vec(&profile).unwrap()).unwrap();
    let saved = || serde_json::from_slice::<Profile>(&std::fs::read(&path).unwrap()).unwrap();
    let system = i18n::code();
    {
        let ui = App::new().unwrap();
        let state = Rc::new(RefCell::new(
            controller::Controller::with_scanner(&ui, temp.path(), || vec![fixture(Kind::Codex)])
                .unwrap(),
        ));
        let _timer = controller::bind(&ui, state.clone());
        let d = ui.global::<Desk>();
        assert!(d.get_setup());
        assert_eq!(d.get_language(), 0);
        assert_eq!(
            d.get_language_label(),
            if system == "zh" { "语言" } else { "Language" }
        );
        ui.show().unwrap();
        until(|| !d.get_scanning());
        assert_eq!(d.get_engine_index(), 0);
        frame(&ui, "system-start", 760, 560);
        click(&ui, 688., 30.);
        frame(&ui, "languages", 760, 560);
        click(&ui, 628., 74.);
        assert_eq!(d.get_language_label(), "语言");
        assert_eq!(saved().language, Language::Zh);
        let scan_clock = d.get_scan_clock();
        let scan_elapsed = d.get_scan_elapsed();
        assert_eq!(
            d.get_scan_time(),
            format!("{scan_clock} · {scan_elapsed} 毫秒").as_str()
        );
        until(|| !d.get_loading());
        assert_eq!(d.get_default_model(), "fake");
        assert_eq!(d.get_levels().row_data(0).unwrap(), "默认（低）");
        frame(&ui, "zh-start", 760, 560);
        click(&ui, 295., 391.);
        frame(&ui, "onboarding-picker", 760, 560);
        click(&ui, 300., 236.);
        assert_eq!(d.get_model(), "fake");
        click(&ui, 535., 392.);
        frame(&ui, "onboarding-effort", 760, 560);
        click(&ui, 535., 420.);
        assert_eq!(d.get_level(), 1);
        assert_eq!(d.get_levels().row_data(1).unwrap(), "低");
        click(&ui, 688., 30.);
        frame(&ui, "zh-languages", 760, 560);
        click(&ui, 700., 114.);
        assert_eq!(d.get_language_label(), "Language");
        assert_eq!(d.get_language(), 2);
        assert_eq!(saved().language, Language::En);
        assert_eq!(
            d.get_scan_time(),
            format!("{scan_clock} · {scan_elapsed} ms").as_str()
        );
        assert_eq!(d.get_engine_index(), 0);
        assert_eq!(d.get_level(), 1);
        assert_eq!(d.get_levels().row_data(1).unwrap(), "Low");
        assert_eq!(d.get_model(), "fake");
        frame(&ui, "en-start-small", 760, 560);
        frame(&ui, "en-start", 1440, 900);
        d.invoke_action("start".into(), 0);
        until(|| !d.get_setup());
        assert_eq!(saved().agents[0].model, "fake");
        assert_eq!(saved().agents[0].effort, "low");
        assert_eq!(d.get_topic(), "New chat");
        assert_eq!(d.get_people().row_data(0).unwrap().name, "Assistant");
        assert_eq!(d.get_people().row_data(0).unwrap().state, "Idle");
        frame(&ui, "en-greeting", 760, 560);
        d.set_draft("Keep my 草稿".into());
        d.invoke_action("page".into(), 1);
        frame(&ui, "en-agents", 760, 560);
        d.invoke_action("edit".into(), 1);
        until(|| !d.get_loading());
        assert_eq!(d.get_form_title(), "Edit agent");
        assert_eq!(d.get_levels().row_data(0).unwrap(), "Default");
        frame(&ui, "en-editor", 980, 900);
        assert!(d.get_model_hint().is_empty());
        click(&ui, 864., 370.);
        assert!(d.get_loading());
        assert_eq!(d.get_model(), "fake");
        until(|| !d.get_loading());
        assert!(d.get_model_hint().is_empty());
        frame(&ui, "en-editor-narrow", 760, 560);
        d.set_intro("I cross-check results.".into());
        d.invoke_change("config".into());
        d.invoke_action("save".into(), 0);
        assert_eq!(saved().agents[0].intro, "I cross-check results.");
        d.invoke_action("page".into(), 2);
        d.set_theme(1);
        assert_eq!(d.get_detected_count(), 1);
        frame(&ui, "en-settings", 760, 560);
        // Each title must fit on its own row, to the left of its control.
        use i_slint_core::items::AccessibleRole::{Button, Combobox, Switch};
        let language = control_bounds(&ui, Combobox, "Language")[0];
        for (label, control) in [
            ("Language", language),
            (
                "Reduce motion",
                control_bounds(&ui, Switch, "Reduce motion")[0],
            ),
            (
                "Chat layout",
                control_bounds(&ui, Button, "Reset column widths")[0],
            ),
        ] {
            let title = text_bounds(&ui, label)[0];
            let size = text_size(&ui, label);
            assert!(
                size.width > 0. && title.width() >= size.width,
                "{label}: {title:?}"
            );
            assert!(title.min_x() > d.get_left() && title.max_x() <= control.min_x());
            assert!(title.min_y() >= 0. && title.max_y() <= 560.);
            assert!((title.center().y - control.center().y).abs() <= 1.);
        }
        click(&ui, language.center().x, language.center().y);
        frame(&ui, "settings-languages-en", 760, 560);
        click(&ui, 617., 382.);
        assert_eq!(d.get_language_label(), "语言");
        assert_eq!(d.get_topic(), "新建对话");
        assert_eq!(d.get_people().row_data(0).unwrap().state, "空闲");
        assert_eq!(d.get_people().row_data(0).unwrap().name, "Assistant");
        assert_eq!(saved().language, Language::Zh);
        assert_eq!(saved().agents[0].intro, "I cross-check results.");
        frame(&ui, "zh-settings", 1024, 840);
        assert_eq!(d.get_theme(), 1);
        click(&ui, 930., 390.);
        frame(&ui, "settings-languages-zh", 1024, 840);
        click(&ui, 930., 472.);
        assert_eq!(d.get_language_label(), "Language");
        d.invoke_action("page".into(), 0);
        d.invoke_action("page".into(), 2);
        d.set_data_dir("/Users/Example/Library/Application Support/Together-Rust".into());
        frame(&ui, "en-settings-full", 1024, 840);
        assert_eq!(d.get_theme(), 1);
        d.invoke_action("page".into(), 0);
        assert_eq!(d.get_draft(), "Keep my 草稿");
        d.set_draft("permission".into());
        d.invoke_action("send".into(), 0);
        until(|| d.get_approval() > 0);
        d.invoke_action("status".into(), 0);
        assert_eq!(d.get_approval_title(), "Assistant · Codex · Run command");
        assert!(d.get_approval_detail().contains("Workspace"));
        assert!(d.get_approval_detail().contains("检查项目状态"));
        frame(&ui, "en-permission", 760, 560);
        d.invoke_action("decline".into(), d.get_review());
        until(|| !d.get_busy());
        d.invoke_action("member".into(), 1);
        frame(&ui, "en-log", 1024, 700);
        let instruction = d
            .get_events()
            .iter()
            .find(|e| e.label == "Work instructions")
            .unwrap();
        assert!(instruction.has_detail && instruction.blocks.row_count() == 0);
        d.invoke_action("expand".into(), instruction.id);
        let opened = d
            .get_events()
            .iter()
            .find(|e| e.id == instruction.id)
            .unwrap();
        let text = opened.blocks.row_data(0).unwrap().text;
        assert!(text.contains("inconclusive"));
        assert!(!text.starts_with("Work instructions\n"));
        frame(&ui, "instruction-detail-en", 1024, 700);
        state.borrow_mut().close(&d).unwrap();
        ui.hide().unwrap();
    }
    {
        Language::Zh.activate();
        let ui = App::new().unwrap();
        let mut ctrl =
            controller::Controller::with_scanner(&ui, temp.path(), || vec![fixture(Kind::Codex)])
                .unwrap();
        let d = ui.global::<Desk>();
        assert_eq!(d.get_language_label(), "Language");
        assert_eq!(d.get_language(), 2);
        assert_eq!(ctrl.runtime.profile().agents[0].model, "fake");
        assert_eq!(ctrl.runtime.profile().agents[0].effort, "low");
        assert_eq!(d.get_messages().row_data(0).unwrap().text, "permission");
        let history = serde_json::to_value(ctrl.runtime.chats()).unwrap();
        ctrl.action(&ui, "language", 0).unwrap();
        assert_eq!(i18n::code(), system);
        assert_eq!(saved().language, Language::System);
        assert_eq!(saved().custom, [fixture(Kind::CustomAcp)]);
        assert_eq!(serde_json::to_value(ctrl.runtime.chats()).unwrap(), history);
        ctrl.close(&d).unwrap();
    }
    assert!(Store::open(temp.path()).is_ok());
}

#[test]
fn long_list_keeps_the_selected_product_on_rescan() {
    use slint::Model;
    use std::cell::RefCell;
    use together::domain::Kind;
    platform::set_platform(Box::new(Headless)).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, temp.path(), || {
            Kind::ALL.iter().take(13).copied().map(fixture).collect()
        })
        .unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    ui.show().unwrap();
    let d = ui.global::<Desk>();
    d.invoke_action("language".into(), 1);
    until(|| !d.get_scanning());
    assert!(d.get_scan_time().ends_with(" 毫秒"));
    assert_eq!(d.get_engines().row_count(), 12);
    assert_eq!(d.get_engine_brands().row_data(3).unwrap().key, "claude");
    assert_eq!(d.get_engine_index(), -1);
    d.set_engine_index(10);
    d.invoke_action("scan".into(), 0);
    until(|| !d.get_scanning());
    assert_eq!(d.get_engine_index(), 10);
    frame(&ui, "many-engines", 1440, 900);
    frame(&ui, "many-engines-small", 760, 560);
    state.borrow_mut().close(&d).unwrap();
}

#[test]
fn empty_rescan_selects_one_product_and_tracks_it_across_changes() {
    use slint::Model;
    use std::cell::RefCell;
    use together::domain::Kind::*;
    platform::set_platform(Box::new(Headless)).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let ui = App::new().unwrap();
    let scanner = scans([
        vec![],
        vec![fixture(Claude), fixture(ClaudeAcp)],
        vec![fixture(Codex), fixture(ClaudeAcp)],
        vec![fixture(Codex), fixture(Gemini)],
        vec![fixture(OpenCode)],
        vec![],
    ]);
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, temp.path(), scanner).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    ui.show().unwrap();
    let d = ui.global::<Desk>();
    until(|| !d.get_scanning());
    assert_eq!(d.get_engine_index(), -1);
    assert_eq!(d.get_engines().row_count(), 0);
    d.invoke_action("language".into(), 1);
    frame(&ui, "empty-zh", 760, 560);
    d.invoke_action("language".into(), 2);
    frame(&ui, "empty-en", 760, 560);
    click(&ui, 380., 339.);
    assert!(d.get_scan_programs().contains("codex"));
    frame(&ui, "review-help-en", 760, 560);
    d.invoke_action("language".into(), 1);
    frame(&ui, "review-help-zh", 760, 560);
    click(&ui, 380., 236.);
    d.invoke_action("language".into(), 2);
    frame(&ui, "review-help-closed", 760, 560);
    // Mouse events advance timers, so a fast scan may finish before click returns.
    click(&ui, 380., 402.);
    until(|| !d.get_scanning());
    assert_eq!(d.get_engine_index(), 0);
    assert_eq!(d.get_engines().row_count(), 1);
    assert_eq!(d.get_engines().row_data(0).unwrap(), "Claude Code");
    frame(&ui, "single-en", 760, 560);
    d.invoke_action("language".into(), 1);
    frame(&ui, "single-zh", 760, 560);
    click(&ui, 575., 256.);
    until(|| !d.get_scanning());
    assert_eq!(d.get_engine_index(), 1);
    assert_eq!(d.get_engines().row_data(1).unwrap(), "Claude Code");
    d.invoke_action("scan".into(), 0);
    assert!(d.get_scanning());
    d.invoke_action("scan".into(), 0);
    until(|| !d.get_scanning());
    assert_eq!(d.get_engine_index(), -1);
    assert_eq!(d.get_engines().row_count(), 2);
    frame(&ui, "multiple-zh", 760, 560);
    click(&ui, 380., 382.);
    assert!(!d.get_starting() && d.get_issue().is_empty());
    d.set_engine_index(1);
    d.invoke_action("scan".into(), 0);
    until(|| !d.get_scanning());
    assert_eq!(d.get_engine_index(), 0);
    assert_eq!(d.get_engines().row_data(0).unwrap(), "OpenCode");
    d.invoke_action("scan".into(), 0);
    until(|| !d.get_scanning());
    assert_eq!(d.get_engine_index(), -1);
    assert_eq!(d.get_engines().row_count(), 0);
    assert!(state.borrow().runtime.profile().agents.is_empty());
    state.borrow_mut().close(&d).unwrap();
}

#[test]
fn welcome_tracks_models_and_effort_across_products_rescans_and_failures() {
    use slint::Model;
    use std::cell::RefCell;
    use together::domain::{Engine, Kind::*};

    platform::set_platform(Box::new(Headless)).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let ui = App::new().unwrap();
    let broken = Engine {
        kind: OpenCode,
        path: failed_engine(),
    };
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, temp.path(), move || {
            vec![fixture(Codex), fixture(Gemini), broken.clone()]
        })
        .unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    ui.show().unwrap();
    let d = ui.global::<Desk>();
    until(|| !d.get_scanning());
    assert_eq!(d.get_engine_index(), -1);
    assert!(!d.get_loading());
    let choose = |index| {
        d.set_engine_index(index);
        d.invoke_change("engine".into());
    };
    choose(0);
    choose(1);
    until(|| !d.get_loading());
    assert_eq!(d.get_default_model(), "acp-test");
    assert_eq!(d.get_levels().row_count(), 1);
    d.set_model("acp-reasoning".into());
    d.invoke_change("model".into());
    until(|| !d.get_loading());
    assert_eq!(d.get_levels().row_count(), 3);
    d.set_level(2);
    d.invoke_change("effort".into());
    d.set_model("acp-test".into());
    d.invoke_change("model".into());
    until(|| !d.get_loading());
    assert_eq!(d.get_levels().row_count(), 1);
    assert_eq!(d.get_level(), 0);
    choose(2);
    until(|| !d.get_loading());
    assert!(d.get_models_unavailable());
    assert!(d.get_default_model().is_empty());
    assert_eq!(d.get_models().row_count(), 0);
    frame(&ui, "welcome-models-unavailable", 760, 560);

    choose(0);
    until(|| !d.get_loading());
    assert!(!d.get_models_unavailable());
    assert_eq!(d.get_default_model(), "fake");
    assert_eq!(d.get_levels().row_count(), 2);
    d.set_level(1);
    d.invoke_change("effort".into());
    d.set_model("custom".into());
    d.invoke_change("model".into());
    assert_eq!(d.get_level(), 0);
    assert_eq!(d.get_levels().row_count(), 1);
    d.set_model("fake".into());
    d.invoke_change("model".into());
    d.set_level(1);
    d.invoke_change("effort".into());
    d.invoke_action("scan".into(), 0);
    until(|| !d.get_scanning() && !d.get_loading());
    assert_eq!(d.get_model(), "fake");
    assert_eq!(d.get_level(), 1);

    choose(1);
    assert_eq!(d.get_level(), 0);
    assert_eq!(d.get_model(), "");
    choose(0);
    until(|| !d.get_loading());
    d.set_level(1);
    d.invoke_change("effort".into());
    d.invoke_action("start".into(), 0);
    until(|| !d.get_setup());
    let agent = state.borrow().runtime.profile().agents[0].clone();
    assert_eq!(agent.model, "fake");
    assert_eq!(agent.effort, "low");
    assert_eq!(agent.engine, fixture(Codex));
    state.borrow_mut().close(&d).unwrap();
}

#[test]
#[ignore = "Reads the installed Codex CLI model catalog and configuration without a prompt"]
fn welcome_installed_codex_models() {
    use slint::Model;
    use std::cell::RefCell;
    use together::domain::Kind;
    platform::set_platform(Box::new(Headless)).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, temp.path(), || {
            together::engine::scan()
                .into_iter()
                .filter(|e| e.kind == Kind::Codex)
                .take(1)
                .collect()
        })
        .unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    ui.show().unwrap();
    let d = ui.global::<Desk>();
    until(|| !d.get_scanning() && !d.get_loading());
    assert!(d.get_models().row_count() > 0);
    d.invoke_action("language".into(), 1);
    frame(&ui, "welcome-codex-zh", 1100, 850);
    d.invoke_action("language".into(), 2);
    frame(&ui, "welcome-codex-en", 760, 560);
    assert!(state.borrow().runtime.profile().agents.is_empty());
    state.borrow_mut().close(&d).unwrap();
}
