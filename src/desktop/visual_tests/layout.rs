use super::*;

#[test]
fn render() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let ui = App::new().unwrap();
    ui.show().unwrap();
    let d = ui.global::<Desk>();
    use together::domain::Kind;
    d.set_engine_brands(model(vec![
        Kind::Codex.into(),
        Kind::Gemini.into(),
        Kind::OpenCode.into(),
    ]));
    d.set_engines(ModelRc::new(VecModel::from(vec![
        "Codex".into(),
        "Gemini CLI".into(),
        "OpenCode".into(),
    ])));
    d.set_engine_index(0);
    frame(&ui, "start", 1440, 900);
    d.set_engines(Default::default());
    frame(&ui, "empty", 760, 560);

    d.set_setup(false);
    let host = Person {
        id: 1,
        name: "管家".into(),
        glyph: "管".into(),
        ..Default::default()
    };
    d.set_people(ModelRc::new(VecModel::from(vec![host.clone()])));
    frame(&ui, "new", 1440, 900);
    d.set_greeting(true);
    frame(&ui, "hello", 980, 660);
    d.set_task(1);
    d.set_topic("业务分析".into());
    d.set_messages(ModelRc::new(VecModel::from(vec![
        Record {
            kind: "user".into(),
            text: "先只查询撤销规则，不用修改代码。".into(),
            body: "先只查询撤销规则，不用修改代码。".into(),
            ..Default::default()
        },
        Record {
            kind: "assistant".into(),
            blocks: ModelRc::new(VecModel::from(vec![
                Block {
                    kind: "heading".into(),
                    text: "确认入口".into(),
                    ..Default::default()
                },
                Block {
                    text: "请问你希望核对哪个入口？".into(),
                    ..Default::default()
                },
            ])),
            ..Default::default()
        },
    ])));
    frame(&ui, "chat", 1280, 760);
}

#[test]
fn icon_only_actions_center_their_artwork() {
    use platform::WindowEvent;
    platform::set_platform(Box::new(Headless)).unwrap();
    let ui = App::new().unwrap();
    let d = ui.global::<Desk>();
    d.set_setup(false);
    d.set_no_right(true);
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 2.0 });
    // A 244px sidebar and an 800px chat at 2x give integer pixel centers.
    ui.window().set_size(PhysicalSize::new(2088, 1280));
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: slint::LogicalPosition::new(332., 388.),
    });
    for (lang, theme, draft) in [("zh", 2, ""), ("en", 1, "Hello")] {
        slint::select_bundled_translation(lang).unwrap();
        d.set_theme(theme);
        d.set_draft(draft.into());
        frame(&ui, &format!("icons-{lang}"), 2088, 1280);
        let image = ui.window().take_snapshot().unwrap();
        let width = image.width() as usize;
        for (button, x, y) in [
            ("attach", 665, 777),
            ("send", 1897, 777),
            ("sidebar", 424, 68),
            ("teamwork", 2004, 68),
        ] {
            // Scan through the center, including 3px of padding on each side of the 38px icon.
            const SPAN: usize = 38 + 2 * 3;
            for (axis, stride) in [("horizontal", 1), ("vertical", width)] {
                let start = y * width + x - SPAN / 2 * stride;
                let sample = |i: usize| image.as_slice()[start + i * stride].r;
                let background = sample(0);
                let mut ink = (0..SPAN).filter(|&i| sample(i).abs_diff(background) > 20);
                let before = ink.next().expect("missing icon");
                let after = SPAN - 1 - ink.next_back().unwrap_or(before);
                assert!(
                    before.abs_diff(after) <= 1,
                    "{button} ({lang}) {axis} margins: {before} vs {after}"
                );
            }
        }
    }
}

#[test]
fn header_tooltips_cover_the_divider() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let ui = App::new().unwrap();
    let d = ui.global::<Desk>();
    d.set_setup(false);
    d.set_task(1);
    d.set_topic("生产巡检".into());
    let host = Person {
        name: "管家".into(),
        glyph: "管".into(),
        ..Default::default()
    };
    d.set_people(model(vec![host.clone()]));
    d.set_watching(host);
    d.set_right(520.);
    ui.show().unwrap();
    ui.window().set_size(PhysicalSize::new(1440, 600));
    // The tab actions cross the divider. Detail actions open below it, over the reader.
    d.set_back_label("返回会话列表".into());
    for (name, lang, theme, view, x, y, sample) in [
        ("refresh", "zh", 1, TeamView::Progress, 1335., 34., 1349),
        ("toggle", "en", 2, TeamView::Progress, 878., 34., 891),
        ("filter", "zh", 1, TeamView::Progress, 1406., 34., 1420),
        ("search", "en", 2, TeamView::Member, 1406., 34., 1420),
        ("participants", "zh", 1, TeamView::Chat, 1406., 96., 1420),
        ("back", "zh", 1, TeamView::Member, 948., 96., 935),
    ] {
        slint::select_bundled_translation(lang).unwrap();
        d.set_theme(theme);
        d.set_view(view);
        platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap();
        hover(&ui, x, y);
        std::thread::sleep(std::time::Duration::from_millis(600));
        frame(&ui, &format!("tooltip-{name}"), 1440, 600);
        let image = ui.window().take_snapshot().unwrap();
        let red = |y: usize| image.as_slice()[y * 1440 + sample].r;
        let middle = if y < 68. { 65 } else { 128 };
        assert!(
            red(middle).abs_diff(red(middle - 16)) > 100,
            "{name} tooltip missing"
        );
        assert_eq!(red(middle + 2), red(middle), "{name} tooltip obscured");
    }
}

#[test]
fn splitter_geometry_and_narrow_layout() {
    use slint::platform::{PointerEventButton, WindowEvent};
    platform::set_platform(Box::new(Headless)).unwrap();
    let ui = App::new().unwrap();
    let d = ui.global::<Desk>();
    d.set_setup(false);
    d.set_people(model(vec![Person {
        name: "管家".into(),
        id: 1,
        glyph: "管".into(),
        ..Default::default()
    }]));
    ui.show().unwrap();
    ui.window().set_size(PhysicalSize::new(1440, 900));
    let redraw = || {
        platform::update_timers_and_animations();
        let _ = ui.window().take_snapshot().unwrap();
    };
    redraw();
    let button = PointerEventButton::Left;
    let drag = |x1, x2| {
        let widths = (d.get_left(), d.get_right());
        let position = slint::LogicalPosition::new(x1, 460.);
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        ui.window()
            .dispatch_event(WindowEvent::PointerPressed { position, button });
        for x in [(x1 + x2) / 2., x2] {
            hover(&ui, x, 460.);
            assert_eq!((d.get_left(), d.get_right()), widths);
            if x1 == widths.0 {
                assert_eq!(d.get_drag_left(), x.clamp(200., 1000. - widths.1));
            } else {
                assert_eq!(
                    d.get_drag_right(),
                    (1440. - x).clamp(320., 1000. - widths.0)
                );
            }
        }
        let position = slint::LogicalPosition::new(x2, 460.);
        ui.window()
            .dispatch_event(WindowEvent::PointerReleased { position, button });
        assert_eq!((d.get_drag_left(), d.get_drag_right()), (0., 0.));
        redraw()
    };
    drag(244., 340.);
    assert_eq!((d.get_left(), d.get_right()), (340., 412.));
    drag(1028., 845.);
    assert_eq!((d.get_left(), d.get_right()), (340., 595.));
    drag(340., 13.);
    assert_eq!((d.get_left(), d.get_right()), (200., 595.));
    drag(845., 1425.);
    assert_eq!((d.get_left(), d.get_right()), (200., 320.));
    for x in [200., 1120.] {
        click(&ui, x, 460.);
        // Slint still recognizes a double-click with slight pointer drift.
        drag(x, x + 1.);
    }
    assert_eq!((d.get_left(), d.get_right()), (244., 412.));
    ui.window().set_size(PhysicalSize::new(760, 560));
    redraw();
    assert!(!d.get_no_left() && !d.get_no_right());
    ui.window().set_size(PhysicalSize::new(1440, 900));
    redraw();
    click(&ui, 209., 34.);
    assert!(d.get_no_left() && !d.get_no_right());
}

#[test]
fn workspace_scrolls_with_the_caret_and_previews_the_full_path_while_editing() {
    use platform::{Key, PointerEventButton};
    platform::set_platform(Box::new(Headless)).unwrap();
    let ui = App::new().unwrap();
    let d = ui.global::<Desk>();
    d.set_setup(false);
    d.set_form(true);
    d.set_theme(1);
    slint::select_bundled_translation("zh").unwrap();
    ui.show().unwrap();
    ui.window().set_size(PhysicalSize::new(1100, 740));
    click(&ui, 740., 520.);
    hover(&ui, 560., 520.);
    let path = "/Users/test/projects/very-long-workspace/生产环境/diagnostics/service-logs";
    press(&ui, path);
    assert_eq!(d.get_directory(), path);

    // Sample inside the text area, excluding the blinking caret at either edge.
    let text_pixels = || {
        let image = ui.window().take_snapshot().unwrap();
        image
            .as_slice()
            .chunks_exact(1100)
            .skip(505)
            .take(28)
            .flat_map(|row| &row[645..885])
            .map(|p| p.r)
            .collect::<Vec<_>>()
    };
    let tail = text_pixels();
    for _ in path.chars() {
        press(&ui, Key::LeftArrow);
    }
    let head = text_pixels();
    assert!(head != tail, "moving to the start should reveal the prefix");
    slint::select_bundled_translation("en").unwrap();
    for _ in path.chars() {
        press(&ui, Key::RightArrow);
    }
    assert!(text_pixels() == tail, "the suffix should be visible again");
    // The preview displays the full path in a Text element above the editable input.
    let preview_visible = || !text_bounds(&ui, path).is_empty();
    assert!(!preview_visible());
    click_button(&ui, 740., 520., PointerEventButton::Right);
    assert!(preview_visible());
    frame(&ui, "workspace-preview", 1100, 740);
    press(&ui, "-2");
    assert_eq!(d.get_directory(), format!("{path}-2").as_str());
    assert!(!text_bounds(&ui, &format!("{path}-2")).is_empty());
    let clear = button_bounds(&ui, "Clear path")[0].center();
    click(&ui, clear.x, clear.y);
    assert!(d.get_directory().is_empty());
    assert!(text_bounds(&ui, &format!("{path}-2")).is_empty());
}

#[test]
fn editor_keeps_full_workspace_and_model_when_resized() {
    use std::cell::RefCell;
    use together::{
        domain::{Agent, Kind},
        i18n::Language,
        store::{Profile, Store},
    };
    platform::set_platform(Box::new(Headless)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let mut profile = Profile {
        language: Language::Zh,
        ..Profile::default()
    };
    let cwd = tmp.path().join("Together/workspaces/管家");
    std::fs::create_dir_all(&cwd).unwrap();
    let model_id = "opencode-go/deepseek-v4.1-flash";
    Store::open(tmp.path())
        .unwrap()
        .save_agent(
            &mut profile,
            Agent {
                name: "管家".into(),
                engine: fixture(Kind::OpenCode),
                model: model_id.into(),
                effort: "max".into(),
                cwd: cwd.clone(),
                intro: "把你的需求交给我。我会联系合适的伙伴，和你一起把事情做完。".into(),
                ..Agent::default()
            },
        )
        .unwrap();
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, tmp.path(), || {
            vec![fixture(Kind::OpenCode), fixture(Kind::Codex)]
        })
        .unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    ui.show().unwrap();
    let d = ui.global::<Desk>();
    until(|| !d.get_scanning());
    d.set_theme(2);
    d.invoke_action("page".into(), 1);
    d.invoke_action("edit".into(), 1);
    until(|| !d.get_loading());
    let original = d.get_directory();
    assert_eq!(
        std::path::Path::new(original.as_str())
            .canonicalize()
            .unwrap(),
        cwd.canonicalize().unwrap()
    );
    assert!(
        d.invoke_workspace_label(original.clone(), true)
            .ends_with(&["…", "workspaces", "管家"].join(std::path::MAIN_SEPARATOR_STR))
    );
    frame(&ui, "editor-dark", 1100, 740);
    hover(&ui, 740., 520.);
    std::thread::sleep(std::time::Duration::from_millis(480));
    frame(&ui, "editor-path", 1100, 740);
    click(&ui, 740., 520.);
    frame(&ui, "editor-path-edit", 1100, 740);
    frame(&ui, "editor-dark-narrow", 760, 560);
    click(&ui, 600., 498.);
    assert!(!d.get_form(), "{}", d.get_form_error());
    let saved = state.borrow().runtime.profile().agents[0].clone();
    assert_eq!(saved.cwd, profile.agents[0].cwd);
    assert_eq!(saved.model, model_id);
    assert_eq!(saved.effort, "max");
    d.invoke_action("edit".into(), 1);
    until(|| !d.get_loading());
    frame(&ui, "editor-short", 900, 560);
    click(&ui, 666., 183.);
    frame(&ui, "editor-engines", 900, 560);
    click(&ui, 666., 183.);
    assert_eq!(d.get_engine_index(), 0);
    assert!(d.get_model().is_empty());
    d.invoke_action("cancel".into(), 0);
    state.borrow_mut().close(&d).unwrap();
}
