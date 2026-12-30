use super::*;

#[test]
fn click_through() {
    use slint::Model;
    use std::cell::RefCell;
    use together::{
        domain::Kind,
        store::{Profile, Store},
    };
    platform::set_platform(Box::new(Headless)).unwrap();
    let temp = tempfile::tempdir().unwrap();
    Store::open(temp.path())
        .unwrap()
        .profile(&Profile {
            language: together::i18n::Language::Zh,
            ..Default::default()
        })
        .unwrap();
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, temp.path(), || {
            vec![fixture(Kind::Codex), fixture(Kind::Gemini)]
        })
        .unwrap(),
    ));
    let timer = controller::bind(&ui, state.clone());
    ui.show().unwrap();
    let d = ui.global::<Desk>();
    until(|| !d.get_scanning());
    assert_eq!(d.get_engines().row_data(0).unwrap(), "Codex");
    frame(&ui, "discovery", 1440, 900);
    let list_height = 52. * d.get_engines().row_count().min(5) as f32 + 12.;
    let top = (900. - 258. - list_height - 92. - 73.) / 2.;
    click(&ui, 680., top + 290.);
    assert_eq!(d.get_engine_index(), 0);
    click(&ui, 720., 900. - top - 24.);
    assert!(d.get_starting());
    until(|| !d.get_setup());
    assert!(d.get_greeting());
    assert!(state.borrow().runtime.profile().agents[0].model.is_empty());
    assert!(state.borrow().runtime.profile().agents[0].effort.is_empty());
    assert!(state.borrow().runtime.chats().is_empty());
    frame(&ui, "greeting", 1440, 900);
    d.set_draft("给管家的草稿".into());
    click(&ui, 100., 176.);
    assert_eq!(d.get_page(), 1);
    frame(&ui, "agents", 1440, 900);
    click(&ui, 611., 161.);
    assert_eq!(d.get_menu_id(), 1);
    frame(&ui, "menu", 1440, 900);
    click(&ui, 550., 206.);
    assert!(d.get_form());
    assert_ne!(d.get_original(), "");
    until(|| !d.get_loading());
    frame(&ui, "duplicate", 1440, 900);
    let original_intro = state.borrow().runtime.profile().agents[0].intro.clone();
    assert_eq!(d.get_intro(), original_intro);
    d.set_intro("用户修改".into());
    d.invoke_change("config".into());

    let shared = d.get_original();
    assert_eq!(d.get_directory(), shared);
    frame(&ui, "duplicate-narrow", 760, 560);
    ui.window()
        .dispatch_event(platform::WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(100., 365.),
            delta_x: 0.,
            delta_y: -1000.,
        });
    frame(&ui, "duplicate-narrow-settings", 760, 560);
    click(&ui, 630., 391.);
    assert!(d.get_directory().is_empty());
    assert_eq!(d.get_original(), shared);
    frame(&ui, "duplicate-resized", 1440, 900);
    assert_eq!(d.get_intro(), "用户修改");
    click(&ui, 960., 710.);
    assert!(!d.get_form());
    assert_eq!(d.get_total(), 1);
    assert_eq!(
        state.borrow().runtime.profile().agents[0].intro,
        original_intro
    );
    assert_eq!(
        std::fs::read_dir(temp.path().join("workspaces"))
            .unwrap()
            .count(),
        1
    );
    click(&ui, 1300., 68.);
    assert!(d.get_form());
    until(|| !d.get_loading());
    assert_eq!(d.get_models().row_count(), 1);
    assert!(d.get_intro().is_empty());
    d.set_agent_name("云相册开发".into());
    d.invoke_change("name".into());
    d.set_model("fake".into());
    d.invoke_change("model".into());
    assert_eq!(d.get_levels().row_count(), 2);
    d.set_level(1);
    d.set_intro("从业务文档和项目代码中查找实现依据。".into());
    frame(&ui, "editor", 1440, 900);
    click(&ui, 1060., 710.);
    assert!(!d.get_form(), "{}", d.get_form_error());
    assert_eq!(d.get_total(), 2);
    assert_eq!(
        state.borrow().runtime.profile().agents[1].intro,
        "从业务文档和项目代码中查找实现依据。"
    );
    frame(&ui, "created", 1440, 900);
    click(&ui, 291., 21.);
    assert_eq!(d.get_page(), 0);
    assert_eq!(d.get_draft(), "给管家的草稿");
    d.set_draft("核对入口".into());
    frame(&ui, "draft", 1440, 900);
    click(&ui, 410., 512.);
    let press = |key: slint::platform::Key| {
        ui.window()
            .dispatch_event(platform::WindowEvent::KeyPressed { text: key.into() });
        ui.window()
            .dispatch_event(platform::WindowEvent::KeyReleased { text: key.into() });
    };
    ui.window()
        .dispatch_event(platform::WindowEvent::KeyPressed {
            text: platform::Key::Shift.into(),
        });
    press(platform::Key::Return);
    ui.window()
        .dispatch_event(platform::WindowEvent::KeyReleased {
            text: platform::Key::Shift.into(),
        });
    assert!(d.get_draft().contains('\n'));
    assert_eq!(d.get_task(), 0);
    press(platform::Key::Return);
    assert_eq!(d.get_task(), 1);
    assert!(!d.get_greeting());
    until(|| !d.get_busy());
    assert_eq!(d.get_messages().row_count(), 2, "{}", d.get_status());
    d.set_draft("补充范围".into());
    click(&ui, 93., 85.);
    assert_eq!(d.get_task(), 0);
    assert_eq!(d.get_draft(), "");
    frame(&ui, "second", 1440, 900);
    click(&ui, 72., 259.);
    assert_eq!(d.get_task(), 1);
    assert_eq!(d.get_draft(), "补充范围");
    click(&ui, 1230., 34.);
    assert_eq!(d.get_view(), TeamView::Members);
    frame(&ui, "workflow-members", 1440, 900);
    click(&ui, 1161., 104.);
    assert_eq!(d.get_view(), TeamView::Member);
    frame(&ui, "host", 1440, 900);
    let instruction = d
        .get_events()
        .iter()
        .find(|e| e.label == "工作指令")
        .unwrap();
    assert!(instruction.has_detail && instruction.blocks.row_count() == 0);
    assert!(instruction.folded && instruction.run_info);
    let run = d
        .get_events()
        .iter()
        .find(|r| r.run_info && !r.group_label.is_empty())
        .unwrap();
    d.invoke_action("group".into(), run.id);
    d.invoke_action("expand".into(), instruction.id);
    let opened = d
        .get_events()
        .iter()
        .find(|e| e.id == instruction.id)
        .unwrap();
    assert!(
        opened
            .blocks
            .row_data(0)
            .unwrap()
            .text
            .contains("检测未能确认支持情况")
    );
    frame(&ui, "instruction-detail-zh", 1024, 700);
    d.invoke_action("expand".into(), instruction.id);
    d.set_theme(2);
    frame(&ui, "dark", 860, 630);
    d.set_left(220.);
    d.set_right(510.);
    d.set_no_right(true);
    timer.stop();
    state.borrow_mut().close(&d).unwrap();
    drop(timer);
    drop(state);
    ui.hide().unwrap();
    drop(ui);
    let ui = App::new().unwrap();
    let _state = controller::Controller::with_scanner(&ui, temp.path(), || {
        vec![fixture(Kind::Codex), fixture(Kind::Gemini)]
    })
    .unwrap();
    let d = ui.global::<Desk>();
    assert!(!d.get_setup() && !d.get_greeting());
    assert_eq!(d.get_task(), 1);
    assert_eq!(d.get_right(), 510.);
    assert!(d.get_no_right());
}
