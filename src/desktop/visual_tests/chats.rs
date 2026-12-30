use super::*;
use slint::{
    Model,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::cell::RefCell;
use together::{
    domain::{Agent, Kind, Task},
    i18n::Language,
    store::{Profile, Store},
};

fn shortcut(ui: &App, key: &str) {
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Control.into(),
    });
    press(ui, key);
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Control.into(),
    });
}

#[test]
fn composer_distinguishes_ime_preedit_from_manual_selection() {
    use i_slint_core::{
        input::{InternalKeyEvent, KeyEventType},
        items::TextInput,
        window::WindowInner,
    };

    platform::set_platform(Box::new(Headless)).unwrap();
    let ui = App::new().unwrap();
    let d = ui.global::<Desk>();
    d.set_setup(false);
    d.set_no_right(true);
    ui.show().unwrap();
    ui.window().set_size(PhysicalSize::new(1044, 640));
    ui.window().take_snapshot().unwrap();
    d.set_focus_editor(1);
    platform::update_timers_and_animations();
    let window = WindowInner::from_pub(ui.window());
    let focus = window.focus_item.borrow().upgrade().unwrap();
    let input = focus.downcast::<TextInput>().unwrap();
    let field = input.as_pin_ref();
    let preedit = |text: &str| {
        let end = text.len() as i32;
        window.process_key_input(InternalKeyEvent {
            event_type: KeyEventType::UpdateComposition,
            preedit_text: text.into(),
            preedit_selection: Some(end..end),
            ..Default::default()
        });
    };
    for (lang, theme, prefix) in [("zh", 1, "请进行今日的系统巡检"), ("en", 2, "")] {
        slint::select_bundled_translation(lang).unwrap();
        d.set_theme(theme);
        platform::update_timers_and_animations();
        let normal = field.selection_background_color();
        if !prefix.is_empty() {
            press(&ui, prefix);
        }
        preedit("m");
        frame(&ui, &format!("preedit-{lang}"), 1044, 640);
        assert_eq!(d.get_draft(), prefix);
        assert_eq!(field.selection_background_color().alpha(), 0);
        assert_eq!(field.selection_foreground_color().alpha(), 255);
        preedit("");
        assert_eq!(field.selection_background_color(), normal);
        preedit("ma");
        let mut commit = InternalKeyEvent {
            event_type: KeyEventType::CommitComposition,
            ..Default::default()
        };
        commit.key_event.text = "吗".into();
        window.process_key_input(commit);
        assert_eq!(d.get_draft(), format!("{prefix}吗"));
        shortcut(&ui, "a");
        assert!(!field.visual_representation(None).selection_range.is_empty());
        assert_eq!(field.selection_background_color(), normal);
        assert!(normal.alpha() > 0);
        press(&ui, Key::Backspace);
    }
}

fn clipboard_probe() -> Rc<RefCell<String>> {
    struct ClipboardProbe(Rc<RefCell<String>>);
    impl Platform for ClipboardProbe {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
            Headless.create_window_adapter()
        }

        fn clipboard_text(&self, _: platform::Clipboard) -> Option<String> {
            Some(self.0.borrow().clone())
        }

        fn set_clipboard_text(&self, text: &str, clipboard: platform::Clipboard) {
            if clipboard == platform::Clipboard::DefaultClipboard {
                *self.0.borrow_mut() = text.to_owned();
            }
        }
    }

    let copied = Rc::new(RefCell::new(String::new()));
    platform::set_platform(Box::new(ClipboardProbe(copied.clone()))).unwrap();
    copied
}

fn copy_selected(ui: &App, copied: &RefCell<String>) -> String {
    copied.borrow_mut().clear();
    shortcut(ui, "c");
    copied.borrow().clone()
}

fn drag_text(ui: &App, x: f32, y: f32, end_x: f32, end_y: f32) {
    let button = PointerEventButton::Left;
    hover(ui, x, y);
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: slint::LogicalPosition::new(x, y),
        button,
    });
    // Move past the destination first, then shrink the selection.
    hover(ui, end_x, end_y + 48.);
    hover(ui, end_x, end_y);
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: slint::LogicalPosition::new(end_x, end_y),
        button,
    });
}

fn reader_window() -> (App, Rc<RefCell<String>>) {
    let copied = clipboard_probe();
    let ui = App::new().unwrap();
    let d = ui.global::<Desk>();
    selection::bind(&ui);
    let clipboard = copied.clone();
    d.on_copy(move |text| *clipboard.borrow_mut() = text.to_string());
    d.set_setup(false);
    d.set_task(1);
    d.set_no_left(true);
    d.set_right(440.);
    d.set_view(TeamView::Chat);
    ui.show().unwrap();
    ui.window().set_size(PhysicalSize::new(1280, 760));
    (ui, copied)
}

#[test]
fn drag_and_copy_read_only_text_in_both_readers() {
    let (ui, copied) = reader_window();
    let d = ui.global::<Desk>();
    d.set_draft("Unsaved draft".into());
    let message = |kind: &str, text: &str| Record {
        kind: kind.into(),
        blocks: model(vec![Block {
            text: text.into(),
            ..Default::default()
        }]),
        ..Default::default()
    };
    d.set_messages(model(vec![message("assistant", "Main answer\n巡检报告")]));
    d.set_events(model(vec![message("chat", "Group reply\n核对清单")]));
    let drag = |x, y, end_x, end_y| {
        drag_text(&ui, x, y, end_x, end_y);
        copy_selected(&ui, &copied)
    };
    for (lang, theme) in [("zh", 2), ("en", 1)] {
        slint::select_bundled_translation(lang).unwrap();
        d.set_theme(theme);
        // With navigation hidden, the two readers start at x=0 and x=840.
        let _ = ui.window().take_snapshot().unwrap();
        let selected = drag(63., 101., 101., 101.);
        assert!(
            !selected.is_empty()
                && "Main answer".starts_with(&selected)
                && selected != "Main answer",
            "{selected:?}"
        );
        assert_eq!(drag(1110., 204., 902., 185.), "Group reply\n核对清单");
        frame(&ui, &format!("selection-{lang}"), 1280, 760);
        press(&ui, "x");
        press(&ui, Key::Backspace);
        shortcut(&ui, "v");
        click_button(&ui, 920., 185., PointerEventButton::Middle);
        shortcut(&ui, "a");
        assert_eq!(copy_selected(&ui, &copied), "Group reply\n核对清单");
        assert_eq!(d.get_draft(), "Unsaved draft");
    }

    // Repeated lines reuse the same item and text when a long result scrolls.
    d.on_activity_lines(view::activity_lines);
    d.set_side_follow(false);
    d.set_view(TeamView::Member);
    d.set_events(model(vec![Record {
        expanded: true,
        long_detail: true,
        ..message("work", &"Repeated line\n".repeat(200))
    }]));
    frame(&ui, "selection-work", 1280, 760);
    assert_eq!(drag(902., 184., 1100., 184.), "Repeated line");
    ui.window().dispatch_event(WindowEvent::PointerScrolled {
        position: slint::LogicalPosition::new(930., 184.),
        delta_x: 0.,
        delta_y: -250.,
    });
    frame(&ui, "selection-scrolled", 1280, 760);
    assert!(d.get_side_pos() < -100.);
    assert!(copy_selected(&ui, &copied).is_empty());
}

#[test]
fn long_readers_scroll_independently_and_keep_the_full_selection() {
    let (ui, copied) = reader_window();
    let d = ui.global::<Desk>();
    let paragraph = "测试内容 with wrapped lines. ".repeat(5);
    let body = format!("{}\n\n", paragraph.trim_end()).repeat(30);
    let text = format!("Start 开始\n\n{body}End 结束");
    let blocks = view::markdown::render(&text);
    let row = |kind: &str| Record {
        kind: kind.into(),
        blocks: blocks.clone(),
        ..Default::default()
    };
    d.set_messages(model(vec![row("assistant")]));
    d.set_events(model(vec![row("chat")]));
    let draw = || {
        platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap();
    };
    let scroll = |x, delta_y| {
        ui.window().dispatch_event(WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(x, 310.),
            delta_x: 0.,
            delta_y,
        });
        draw();
    };
    for (lang, theme) in [("zh", 2), ("en", 1)] {
        slint::select_bundled_translation(lang).unwrap();
        d.set_theme(theme);
        draw();
        draw();
        let bottom = (d.get_main_pos(), d.get_side_pos());
        assert!(bottom.0 < -500. && bottom.1 < -500.);
        scroll(400., 320.);
        assert!(d.get_main_pos() > bottom.0 && !d.get_main_follow());
        assert_eq!(d.get_side_pos(), bottom.1);
        assert!(d.get_side_follow());
        let main = d.get_main_pos();
        scroll(1050., 400.);
        assert!(d.get_side_pos() > bottom.1 && !d.get_side_follow());
        assert_eq!(d.get_main_pos(), main);
        for (x, y) in [(110., 102.), (945., 185.)] {
            scroll(x, 100_000.);
            click(&ui, x, y);
            shortcut(&ui, "a");
            assert_eq!(copy_selected(&ui, &copied), text.replace("\n\n", "\n"));
            scroll(x, -100_000.);
        }
        assert!(d.get_main_follow() && d.get_side_follow());
        assert_eq!((d.get_main_pos(), d.get_side_pos()), bottom);
    }
}

#[test]
fn dragging_rewraps_visible_paragraphs_and_keeps_both_reading_positions() {
    use i_slint_core::{items::TextInput, window::WindowInner};
    use std::ops::ControlFlow;

    let (ui, _) = reader_window();
    let d = ui.global::<Desk>();
    d.set_main_follow(false);
    d.set_side_follow(false);
    let history = |kind: &str| {
        model(
            (0..3)
                .map(|id| Record {
                    id,
                    kind: kind.into(),
                    blocks: model(
                        (0..16)
                            .map(|i| {
                                view::markdown::block(
                                    "text",
                                    &format!("{kind}-{id}-{i} {}", "中文 reader test ".repeat(10)),
                                )
                            })
                            .collect(),
                    ),
                    ..Default::default()
                })
                .collect(),
        )
    };
    d.set_messages(history("assistant"));
    d.set_events(history("chat"));
    let draw = || {
        platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap();
    };
    let rect = |prefix: &str| {
        let root = WindowInner::from_pub(ui.window()).window_item_rc().unwrap();
        let mut result = None;
        root.visit_descendants::<()>(|item| {
            if let Some(input) = item.downcast::<TextInput>()
                && input.as_pin_ref().text().starts_with(prefix)
            {
                let mut bounds = item.geometry();
                bounds.origin = item.map_to_window(bounds.origin);
                result = Some(bounds);
                return ControlFlow::Break(());
            }
            ControlFlow::Continue(())
        });
        result.unwrap()
    };
    draw();
    draw();
    // The main viewport starts in the gap before a paragraph. The side
    // viewport starts partway through the corresponding paragraph.
    d.set_main_pos(74. - rect("assistant-1-5 ").min_y());
    d.set_side_pos(65. - rect("chat-1-5 ").min_y());
    draw();
    let main = rect("assistant-1-5 ");
    let side = rect("chat-1-5 ");
    let earlier = rect("assistant-1-1 ");
    let later = rect("chat-2-14 ");
    assert!(later.min_y() > 900.);
    let button = PointerEventButton::Left;
    hover(&ui, 840., 320.);
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: slint::LogicalPosition::new(840., 320.),
        button,
    });
    for x in [780., 650., 550.] {
        hover(&ui, x, 320.);
        draw();
        let left = rect("assistant-1-5 ");
        let right = rect("chat-1-5 ");
        assert!(left.width() < main.width() && right.width() > side.width());
        assert_eq!((left.min_y(), right.min_y()), (main.min_y(), side.min_y()));
        assert_eq!(rect("assistant-1-1 ").width(), earlier.width());
        assert_eq!(rect("chat-2-14 ").width(), later.width());
    }
    let left = rect("assistant-1-5 ");
    let right = rect("chat-1-5 ");
    assert!(left.height() > main.height() && right.height() < side.height());
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: slint::LogicalPosition::new(550., 320.),
        button,
    });
    draw();
    assert_eq!(rect("assistant-1-5 "), left);
    assert_eq!(rect("chat-1-5 "), right);
    assert_eq!(rect("assistant-1-1 ").width(), left.width());
    assert_eq!(rect("chat-2-14 ").width(), right.width());
    assert!(!d.get_main_follow() && !d.get_side_follow());
}

#[test]
fn resizing_at_the_bottom_defers_wrapping_offscreen_activity_records() {
    let (ui, _) = reader_window();
    let d = ui.global::<Desk>();
    let measured = Rc::new(RefCell::new(Vec::new()));
    let calls = measured.clone();
    d.on_activity_lines(move |parts, columns| {
        calls
            .borrow_mut()
            .push(parts.row_data(0).unwrap().text.to_string());
        view::activity_lines(parts, columns)
    });
    d.set_events(model(
        (0..8)
            .map(|id| Record {
                id,
                kind: "work".into(),
                long_detail: true,
                expanded: true,
                blocks: model(vec![
                    view::markdown::block("text", &id.to_string()),
                    view::markdown::block("text", &"result ".repeat(600)),
                ]),
                ..Default::default()
            })
            .collect(),
    ));
    let draw = || {
        platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap();
    };
    draw();
    draw();
    let bottom = d.get_side_pos();
    assert!(bottom < -5000.);
    let button = PointerEventButton::Left;
    hover(&ui, 840., 320.);
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: slint::LogicalPosition::new(840., 320.),
        button,
    });
    measured.borrow_mut().clear();
    hover(&ui, 630., 320.);
    draw();
    assert_eq!(measured.borrow().as_slice(), ["7"]);
    assert!(d.get_side_pos() > bottom && d.get_side_follow());
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: slint::LogicalPosition::new(630., 320.),
        button,
    });
    draw();
    assert!(d.get_side_follow());
    for id in 0..8 {
        assert!(measured.borrow().contains(&id.to_string()));
    }
}

#[test]
fn blank_clicks_clear_single_and_multi_paragraph_selections_in_both_columns() {
    let (ui, copied) = reader_window();
    let d = ui.global::<Desk>();
    let record = |kind: &str| Record {
        kind: kind.into(),
        blocks: view::markdown::render("- First item\n- 第二项内容"),
        ..Default::default()
    };
    d.set_messages(model(vec![record("assistant")]));
    d.set_events(model(vec![record("chat")]));
    d.set_draft("Unsent".into());

    for (lang, theme) in [("zh", 2), ("en", 1)] {
        slint::select_bundled_translation(lang).unwrap();
        d.set_theme(theme);
        frame(&ui, &format!("blank-click-{lang}"), 1280, 760);
        let unselected = ui.window().take_snapshot().unwrap();
        // Reader margins, space below the messages, list gutters and paragraph gaps.
        for (x, y, blank_x, blank_y) in [
            (83., 102., 25., 112.),
            (83., 102., 400., 425.),
            (83., 102., 73., 102.),
            (83., 102., 120., 117.),
            (922., 185., 855., 175.),
            (922., 185., 1050., 600.),
            (922., 185., 913., 185.),
            (922., 185., 970., 200.),
        ] {
            drag_text(&ui, x, y, x + 150., y + 33.);
            assert_eq!(copy_selected(&ui, &copied), "First item\n第二项内容");
            click(&ui, blank_x, blank_y);
            // The unfocused paragraphs must lose their highlight too.
            let after = ui.window().take_snapshot().unwrap();
            let rows = 91 * 1280..236 * 1280;
            assert!(after.as_slice()[rows.clone()] == unselected.as_slice()[rows]);
            assert!(
                copy_selected(&ui, &copied).is_empty(),
                "still selected at ({blank_x}, {blank_y})"
            );
        }
        drag_text(&ui, 83., 102., 240., 102.);
        assert_eq!(copy_selected(&ui, &copied), "First item");
        click(&ui, 399., 320.);
        assert!(copy_selected(&ui, &copied).is_empty());
        assert_eq!(d.get_draft(), "Unsent");
    }

    // A reader background click should leave the editable draft alone.
    click(&ui, 102., 635.);
    shortcut(&ui, "a");
    click(&ui, 390., 320.);
    assert_eq!(copy_selected(&ui, &copied), "Unsent");
}

#[test]
fn only_generated_markdown_markers_are_outside_the_text() {
    let blocks = view::markdown::render("3. one\n   - nested\n4. two\n\n• literal");
    let rows = blocks
        .iter()
        .map(|b| (b.depth, b.marker.to_string(), b.text.to_string()))
        .collect::<Vec<_>>();
    assert_eq!(
        rows,
        [
            (1, "3.".into(), "one".into()),
            (2, "•".into(), "nested".into()),
            (1, "4.".into(), "two".into()),
            (0, "".into(), "• literal".into()),
        ]
    );
}

#[test]
fn markdown_selection_spans_list_items_headings_and_table_cells() {
    let (ui, copied) = reader_window();
    let d = ui.global::<Desk>();
    let drag = |x, y, end_x, end_y| {
        drag_text(&ui, x, y, end_x, end_y);
        copy_selected(&ui, &copied)
    };
    let list = |kind: &str| Record {
        kind: kind.into(),
        blocks: view::markdown::render("- First item\n- 第二项内容\n- Third item\n\n## End"),
        ..Default::default()
    };
    d.set_messages(model(vec![list("assistant")]));
    d.set_events(model(vec![list("chat")]));
    for (lang, theme) in [("zh", 2), ("en", 1)] {
        slint::select_bundled_translation(lang).unwrap();
        d.set_theme(theme);
        frame(&ui, &format!("list-{lang}"), 1280, 760);
        let main = drag(83., 102., 290., 136.);
        frame(&ui, &format!("list-main-{lang}"), 1280, 760);
        assert_eq!(main, "First item\n第二项内容");
        let side = drag(1120., 244., 922., 185.);
        frame(&ui, &format!("list-side-{lang}"), 1280, 760);
        assert_eq!(side, "First item\n第二项内容\nThird item");
        shortcut(&ui, "a");
        assert_eq!(
            copy_selected(&ui, &copied),
            "First item\n第二项内容\nThird item\nEnd"
        );
    }

    // Only the suffix and prefix under the pointer belong to the selection.
    let partial = drag(104., 101., 109., 165.);
    let (first, third) = partial.split_once("\n第二项内容\n").unwrap();
    assert!(!first.is_empty() && first != "First item" && "First item".ends_with(first));
    assert!(!third.is_empty() && third != "Third item" && "Third item".starts_with(third));
    assert_eq!(drag(109., 165., 104., 101.), partial);

    d.set_messages(model(vec![Record {
        kind: "assistant".into(),
        blocks: view::markdown::render("| A | B |\n|--|--|\n| 中 | 文 |\n\n```\n• literal\n```"),
        ..Default::default()
    }]));
    frame(&ui, "selection-table", 1280, 760);
    assert_eq!(drag(77., 119., 587., 164.), "A\tB\n中\t文");
    shortcut(&ui, "a");
    assert_eq!(copy_selected(&ui, &copied), "A\tB\n中\t文\n• literal");
    click(&ui, 68., 120.);
    assert!(copy_selected(&ui, &copied).is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn copying_a_message_uses_the_window_clipboard_and_preserves_the_text() {
    let copied = clipboard_probe();
    let tmp = tempfile::tempdir().unwrap();
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, tmp.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    for text in ["第一条消息\n  保留缩进", "Second message · 中文"] {
        ui.global::<Desk>().invoke_copy(text.into());
        assert_eq!(copied.borrow().as_str(), text);
    }
}

#[test]
fn chat_menu_tracks_the_click_and_flips_at_the_window_bottom() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let ui = App::new().unwrap();
    let d = ui.global::<Desk>();
    d.set_setup(false);
    d.set_no_right(true);
    d.set_left(200.);
    d.set_theme(1);
    slint::select_bundled_translation("zh").unwrap();
    d.set_history(model(
        [
            "梳理上传规则",
            "整理周会纪要",
            "给导出功能补测试",
            "准备单片机课件",
            "汇总本周进度",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, title)| HistoryItem {
            id: i as i32 + 1,
            title: title.into(),
            ..Default::default()
        })
        .collect(),
    ));
    let actions = Rc::new(RefCell::new(Vec::new()));
    let calls = actions.clone();
    d.on_action(move |key, id| calls.borrow_mut().push((key.to_string(), id)));
    ui.show().unwrap();
    frame(&ui, "chats-narrow", 760, 560);
    // Two points on the same row should move both edges of the menu with the pointer.
    for (x, y) in [(42_usize, 252_usize), (160, 276)] {
        click_button(&ui, x as f32, y as f32, PointerEventButton::Right);
        let img = ui.window().take_snapshot().unwrap();
        let pixel = |x: usize, y: usize| img.as_slice()[y * 760 + x].r;
        let surface = pixel(400, 450);
        assert_eq!(pixel(x + 14, y + 2), surface);
        assert_ne!(pixel(x + 14, y - 2), surface);
        assert_eq!(pixel(x + 2, y + 14), surface);
        assert_ne!(pixel(x - 2, y + 14), surface);
        press(&ui, Key::Escape);
    }
    // Sample the padding behind the popup and the target row, clear of the labels.
    let colors = || {
        let img = ui.window().take_snapshot().unwrap();
        [333, 436].map(|y| img.as_slice()[y * 760 + 184].r)
    };
    let idle = colors();
    let open = || click_button(&ui, 175., 436., PointerEventButton::Right);
    open();
    hover(&ui, 250., 367.);
    frame(&ui, "chats-menu-above", 760, 560);
    let active = colors();
    assert_ne!(active[0], idle[0], "menu should open above the row");
    assert_ne!(active[1], idle[1], "target should stay highlighted");
    press(&ui, Key::Escape);
    hover(&ui, 400., 450.);
    assert_eq!(colors(), idle);
    open();
    click(&ui, 400., 450.);
    assert_eq!(colors(), idle);
    assert!(actions.borrow().is_empty());
    open();
    click(&ui, 250., 367.);
    assert_eq!(*actions.borrow(), [("rename-chat".into(), 5)]);
}

pub(super) fn chat_profile(tmp: &tempfile::TempDir) -> Profile {
    let mut profile = Profile {
        language: Language::Zh,
        ..Default::default()
    };
    profile.layout.hide_right = true;
    Store::open(tmp.path())
        .unwrap()
        .save_agent(
            &mut profile,
            Agent {
                name: "管家".into(),
                engine: fixture(Kind::Codex),
                ..Default::default()
            },
        )
        .unwrap();
    profile
}

#[test]
fn dismissing_search_does_not_leave_the_sidebar_button_active() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    chat_profile(&tmp);
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, tmp.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    let d = ui.global::<Desk>();
    ui.show().unwrap();
    until(|| !d.get_scanning());
    d.set_theme(1);
    frame(&ui, "nav-zh", 1044, 640);
    let outlined = || {
        let img = ui.window().take_snapshot().unwrap();
        // Compare the straight left edge of Search with the sidebar beside it.
        let row = &img.as_slice()[130 * 1044..];
        row[12] != row[8]
    };
    click(&ui, 80., 130.);
    assert!(d.get_searching());
    click(&ui, 400., 90.);
    assert!(!d.get_searching());
    assert!(!outlined());
    press(&ui, "a");
    assert_eq!(d.get_draft(), "a");

    click(&ui, 80., 130.);
    press(&ui, Key::Escape);
    assert!(!d.get_searching());
    assert!(!outlined());
    click(&ui, 80., 606.);
    hover(&ui, 400., 90.);
    assert_eq!(d.get_page(), 2);
    frame(&ui, "nav-settings-zh", 1044, 640);
    assert!(!outlined());
    d.invoke_action("language".into(), 2);
    d.set_theme(2);
    click(&ui, 80., 130.);
    assert!(d.get_searching());
    click(&ui, 800., 245.);
    assert!(!d.get_searching());
    frame(&ui, "nav-settings-en", 1044, 640);
    assert!(!outlined());
    press(&ui, Key::Return);
    assert!(!d.get_searching());
    assert_eq!(d.get_page(), 2);
    assert_eq!(d.get_draft(), "a");

    // The shortcut stays available, but only tabbing to Search restores its ring.
    shortcut(&ui, "k");
    assert!(d.get_searching());
    press(&ui, Key::Escape);
    assert!(!outlined());
    for _ in 0..3 {
        press(&ui, Key::Tab);
    }
    assert!(outlined());
    press(&ui, Key::Return);
    assert!(d.get_searching());
    press(&ui, Key::Escape);
    assert!(outlined());
    click(&ui, 80., 130.);
    press(&ui, Key::Escape);
    assert!(!outlined());
    for _ in 0..3 {
        press(&ui, Key::Tab);
    }
    assert!(outlined());
    click(&ui, 80., 174.);
    assert_eq!(d.get_page(), 1);
    assert!(!outlined());
}

#[test]
fn chat_context_menu_keeps_its_target_and_preserves_the_current_draft() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let profile = chat_profile(&tmp);
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, tmp.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    let d = ui.global::<Desk>();
    ui.show().unwrap();
    until(|| !d.get_scanning());
    let capture = |name| frame(&ui, name, 1044, 640);
    capture("chats-empty-zh");
    click(&ui, 80., 130.);
    capture("chats-search-empty-zh");
    click(&ui, 80., 90.);
    assert!(!d.get_searching());
    let mut initial = Vec::new();
    for (id, title) in [
        (1, "准备单片机课件"),
        (2, "给导出功能补测试"),
        (3, "整理周会纪要"),
        (4, "梳理上传规则"),
    ] {
        let mut t = Task::new(id, title);
        t.send_user(title.into()).unwrap();
        let turn = t.schedule(&profile.agents).remove(0);
        t.finish(&profile.agents, turn.ticket, Ok("收到".into()));
        for entry in &mut t.entries {
            entry.time = id as i64;
        }
        t.unread = id == 3;
        initial.push(t);
    }
    replace_snapshots(&mut state.borrow_mut().runtime, &initial);
    view::history(&state.borrow().runtime, &d);
    let ids = || d.get_history().iter().map(|row| row.id).collect::<Vec<_>>();
    assert_eq!(ids(), [4, 3, 2, 1]);
    d.set_draft("暂时不发送".into());
    let menu = |y| click_button(&ui, 166., y, PointerEventButton::Right);
    menu(307.);
    hover(&ui, 245., 331.);
    capture("chats-menu-zh");
    assert_eq!(d.get_task(), 0);
    // A reply arrives while the menu is open. The second row is no longer chat 3.
    {
        let mut ctrl = state.borrow_mut();
        let runtime = &mut ctrl.runtime;
        let mut t = runtime.chat(1).unwrap().clone();
        t.send_user("接着做".into()).unwrap();
        let turn = t.schedule(&profile.agents).remove(0);
        t.finish(&profile.agents, turn.ticket, Ok("完成".into()));
        replace_snapshots(runtime, &[t]);
    }
    view::history(&state.borrow().runtime, &d);
    assert_eq!(ids(), [1, 4, 3, 2]);
    click(&ui, 245., 331.);
    assert_eq!(ids(), [3, 1, 4, 2]);
    assert!(d.get_history().row_data(0).unwrap().unread);
    assert_eq!(d.get_draft(), "暂时不发送");
    capture("chats-pinned-zh");
    menu(264.);
    capture("chats-unpin-zh");
    click(&ui, 245., 324.);
    assert_eq!(d.get_chat_edit_id(), 3);
    assert_eq!(d.get_chat_title(), "整理周会纪要");
    capture("chats-rename-zh");
    d.set_chat_title("  ".into());
    press(&ui, Key::Return);
    assert!(!d.get_chat_error().is_empty());
    d.set_chat_title("  项目周报  ".into());
    press(&ui, Key::Return);
    assert_eq!(d.get_history().row_data(0).unwrap().title, "项目周报");
    assert_eq!(d.get_task(), 0);
    assert_eq!(d.get_draft(), "暂时不发送");
    d.invoke_action("language".into(), 2);
    d.set_theme(2);
    menu(264.);
    hover(&ui, 245., 369.);
    capture("chats-menu-en");
    click(&ui, 245., 369.);
    assert!(d.get_deleting_chat());
    capture("chats-delete-en");
    press(&ui, Key::Escape);
    assert_eq!(d.get_chat_edit_id(), 0);
    assert_eq!(ids(), [3, 1, 4, 2]);
    click(&ui, 80., 130.);
    assert!(d.get_searching());
    d.set_query("没有这段内容".into());
    d.invoke_change("query".into());
    assert_eq!(d.get_search_results().row_count(), 0);
    assert_eq!(ids(), [3, 1, 4, 2]);
    capture("chats-no-results-en");
    d.set_query("周会".into());
    d.invoke_change("query".into());
    // The old title is still part of the original user message.
    let original = d.get_search_results().row_data(0).unwrap();
    assert_eq!(original.title, "项目周报");
    assert_eq!(original.snippet, "整理周会纪要");
    assert_ne!(original.message, 0);
    d.set_query("周报".into());
    d.invoke_change("query".into());
    let renamed = d.get_search_results().row_data(0).unwrap();
    assert_eq!((renamed.chat, renamed.message), (3, 0));
    capture("chats-found-en");
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Shift.into(),
    });
    press(&ui, Key::F10);
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Shift.into(),
    });
    capture("chats-keyboard-en");
    press(&ui, Key::DownArrow);
    press(&ui, Key::Return);
    assert!(!d.get_history().row_data(0).unwrap().pinned);
    assert!(!d.get_search_results().row_data(0).unwrap().pinned);
    press(&ui, Key::Escape);
    assert!(!d.get_searching());
    assert_eq!(ids(), [1, 4, 3, 2]);
    click(&ui, 90., 350.);
    assert_eq!(d.get_task(), 3);
    assert_eq!(d.get_topic(), "项目周报");
    d.set_draft("本周进度".into());
    d.invoke_action("rename-chat".into(), 3);
    d.set_chat_title("每周进度".into());
    d.invoke_action("confirm-chat-change".into(), 3);
    assert_eq!(d.get_topic(), "每周进度");
    d.invoke_action("delete-chat".into(), 2);
    d.invoke_action("confirm-chat-change".into(), 2);
    assert_eq!(d.get_task(), 3);
    assert_eq!(d.get_draft(), "本周进度");
    d.invoke_action("delete-chat".into(), 3);
    d.invoke_action("confirm-chat-change".into(), 4);
    assert_eq!(d.get_chat_edit_id(), 3);
    capture("chats-confirm-en");
    press(&ui, Key::Tab);
    press(&ui, Key::Return);
    assert_eq!(ids(), [1, 4]);
    assert_eq!(d.get_task(), 0);
    assert_eq!(d.get_draft(), "暂时不发送");
    let saved = saved_profile(&state.borrow().runtime);
    assert_eq!(saved.current, 0);
    assert_eq!(saved.language, Language::En);
    assert!(!tmp.path().join("tasks/3.json").exists());
}

#[test]
fn search_modal_navigates_main_messages_without_filtering_the_sidebar() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let profile = chat_profile(&tmp);
    let store = Store::open(tmp.path()).unwrap();
    for (i, (topic, reply)) in [
        ("整理周会纪要", "本周完成了两个版本的测试。"),
        ("单片机课程安排", "下周的课会讲到矩阵键盘。"),
        ("准备演示材料", "演示稿已整理好，可以先看第二页。"),
        ("客户端界面设计", "侧栏保留常用入口，详细信息放在右侧。"),
        ("工作台布局", "左右两栏的宽度可以单独调整。"),
        ("讨论上传流程", "先确认照片的原始文件格式。"),
        ("历史对话的管理", "你可以置顶常用的对话。"),
        ("对话搜索方案", "可以从标题和消息内容中查找之前的讨论。"),
    ]
    .iter()
    .enumerate()
    {
        let mut t = Task::new(i + 1, topic);
        for n in 0..=if i == 0 { 8 } else { 0 } {
            t.send_user(format!("请帮我核对第 {} 项", n + 1)).unwrap();
            let turn = t.schedule(&profile.agents).remove(0);
            let text = if i == 0 && n == 0 {
                format!(
                    "{}\n先确认 Agent 的权限范围。",
                    "需要保留的讨论内容。".repeat(12)
                )
            } else if i == 0 && n == 3 {
                "这部分由另一个 Agent 完成。".into()
            } else {
                reply.to_string()
            };
            t.finish(&profile.agents, turn.ticket, Ok(text));
        }
        for e in &mut t.entries {
            e.time =
                chrono::Local::now().timestamp_millis() - (8 - i as i64) * 600_000 + e.id as i64;
        }
        t.unread = i == 0;
        store.task(&t).unwrap();
    }
    drop(store);
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, tmp.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    let d = ui.global::<Desk>();
    ui.show().unwrap();
    until(|| !d.get_scanning());
    d.set_draft("保留我的草稿".into());
    d.set_theme(1);
    d.set_no_right(false);
    frame(&ui, "search-before", 1440, 900);
    click(&ui, 90., 130.);
    frame(&ui, "search-recent-zh", 1440, 900);
    assert_eq!(d.get_search_results().row_count(), 8);
    for _ in 0..7 {
        press(&ui, Key::DownArrow);
    }
    frame(&ui, "search-scroll-zh", 1440, 900);
    press(&ui, "agent");
    assert_eq!(d.get_query(), "agent");
    until(|| !d.get_search_pending());
    assert_eq!(d.get_search_results().row_count(), 2);
    assert_eq!(d.get_history().row_count(), 8);
    let hit = d.get_search_results().row_data(1).unwrap();
    assert!(hit.snippet.starts_with('…'));
    assert!(hit.snippet.contains("Agent 的权限范围"));
    press(&ui, Key::DownArrow);
    frame(&ui, "search-matches-zh", 1440, 900);
    assert!(state.borrow().runtime.chats()[&1].unread);
    press(&ui, Key::Return);
    assert!(!d.get_searching());
    assert_eq!(d.get_task(), 1);
    assert!(!state.borrow().runtime.chats()[&1].unread);
    frame(&ui, "search-jump-zh", 1440, 900);
    until(|| d.get_highlighted() == hit.message);
    assert!(!d.get_main_follow());
    assert_eq!(d.get_query(), "");
    assert_eq!(d.get_search_results().row_count(), 0);
    d.invoke_action("new".into(), 0);
    assert_eq!(d.get_draft(), "保留我的草稿");
    d.invoke_action("language".into(), 2);
    d.set_theme(2);
    d.set_no_right(true);
    frame(&ui, "search-narrow", 760, 560);
    shortcut(&ui, "k");
    assert!(d.get_searching());
    frame(&ui, "search-recent-en", 760, 560);
    press(&ui, "zzz");
    press(&ui, Key::Return);
    assert!(d.get_searching());
    frame(&ui, "search-none-en", 760, 560);
    click(&ui, 609., 73.);
    assert_eq!(d.get_query(), "");
    assert_eq!(d.get_search_results().row_count(), 8);
    click_button(&ui, 661., 455., PointerEventButton::Right);
    frame(&ui, "search-menu-en", 760, 560);
    press(&ui, Key::Escape);
    assert!(d.get_searching());
    click(&ui, 220., 164.);
    assert_eq!(d.get_task(), 8);
    assert!(!d.get_searching());
    assert_eq!(d.get_main_jump(), 0);
    let saved = saved_profile(&state.borrow().runtime);
    assert_eq!(saved.language, Language::En);
    assert_eq!(saved.current, 8);
}

#[test]
fn unsaved_chat_survives_failed_close_and_retry_in_both_languages() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let profile = chat_profile(&tmp);
    let mut t = Task::new(1, "Project 项目");
    t.send_user("hello".into()).unwrap();
    let ticket = t.schedule(&profile.agents)[0].ticket;
    t.finish(&profile.agents, ticket, Ok("reply".into()));
    t.unread = true;
    Store::open(tmp.path()).unwrap().task(&t).unwrap();
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, tmp.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    let d = ui.global::<Desk>();
    ui.show().unwrap();
    until(|| !d.get_scanning());
    let tasks = tmp.path().join("tasks");
    let hidden = tmp.path().join("hidden");
    std::fs::rename(&tasks, &hidden).unwrap();
    d.invoke_action("select".into(), 1);
    until(|| d.get_unsaved().contains("尚未保存"));
    assert!(!state.borrow_mut().request_close(&d, |message| {
        assert!(message.contains("尚未保存") && message.contains("取消"));
        rfd::MessageDialogResult::Cancel
    }));
    d.set_error(Default::default());
    frame(&ui, "unsaved-chat-zh", 760, 560);
    d.invoke_action("language".into(), 2);
    until(|| d.get_unsaved().contains("Not saved"));
    assert!(d.get_unsaved().contains("Project 项目"));
    frame(&ui, "unsaved-chat-en", 760, 560);
    assert!(!state.borrow_mut().request_close(&d, |message| {
        assert!(message.contains("Not saved") && message.contains("Cancel"));
        rfd::MessageDialogResult::Yes
    }));
    assert!(!d.get_error().is_empty());
    d.set_error("unrelated warning".into());
    std::fs::rename(&hidden, &tasks).unwrap();
    d.invoke_action("retry-saving".into(), 0);
    assert!(d.get_unsaved().is_empty());
    assert_eq!(d.get_error(), "unrelated warning");
    state.borrow_mut().close(&d).unwrap();
    drop(state);
    let (p, tasks) = Store::open(tmp.path()).unwrap().load().unwrap();
    assert_eq!(p.language, Language::En);
    assert!(!tasks[&1].unread);
}

#[test]
fn large_search_pages_with_keys_and_scrolling_without_losing_selection() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let profile = chat_profile(&tmp);
    let mut t = Task::new(1, "Large");
    for i in 0..1250 {
        t.send_user(format!("user {i}")).unwrap();
        let ticket = t.schedule(&profile.agents)[0].ticket;
        t.finish(&profile.agents, ticket, Ok(format!("**结果** {i}")));
    }
    Store::open(tmp.path()).unwrap().task(&t).unwrap();
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, tmp.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    let d = ui.global::<Desk>();
    ui.show().unwrap();
    until(|| !d.get_scanning());
    d.invoke_action("search".into(), 0);
    d.set_query("old".into());
    d.invoke_change("query".into());
    d.set_query("结果".into());
    d.invoke_change("query".into());
    if d.get_search_pending() {
        assert_eq!(d.get_search_results().row_count(), 0);
    }
    until(|| !d.get_search_pending());
    assert_eq!(d.get_search_results().row_count(), 64);
    assert!(
        d.get_search_results()
            .row_data(0)
            .unwrap()
            .snippet
            .contains("1249")
    );
    frame(&ui, "large-search", 760, 560);
    for _ in 0..65 {
        press(&ui, Key::DownArrow);
    }
    assert!(d.get_search_results().row_count() >= 128);
    d.invoke_action("pin-chat".into(), 1);
    assert!(d.get_search_results().row_data(65).unwrap().pinned);
    let loaded = d.get_search_results().row_count();
    for _ in 0..12 {
        ui.window().dispatch_event(WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(250., 275.),
            delta_x: 0.,
            delta_y: -560.,
        });
        platform::update_timers_and_animations();
        if d.get_search_results().row_count() > loaded {
            break;
        }
    }
    assert!(d.get_search_results().row_count() > loaded);
    assert!(d.get_search_results().row_data(loaded).unwrap().pinned);
    d.set_query("user 777".into());
    d.invoke_change("query".into());
    d.invoke_change("search-now".into());
    assert_eq!(d.get_search_results().row_count(), 1);
    d.invoke_action("dismiss-search".into(), 0);
    assert!(!d.get_search_pending());
}

#[test]
fn hidden_observation_catches_up_and_reuses_message_blocks_until_language_changes() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    chat_profile(&tmp);
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, tmp.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    let d = ui.global::<Desk>();
    ui.show().unwrap();
    until(|| !d.get_scanning());
    let send = |text: &str| {
        d.set_draft(text.into());
        d.invoke_action("send".into(), 0);
        until(|| !d.get_busy());
    };
    send("**first**");
    let main = d.get_messages();
    let first = main.row_data(1).unwrap();
    assert!(first.blocks.row_count() > 0 && d.get_no_right());
    assert_eq!(d.get_events().row_count(), 0);
    d.invoke_action("member".into(), 1);
    let events = d.get_events();
    let old_count = events.row_count();
    let answer = || d.get_events().iter().find(|e| e.id == first.id).unwrap();
    assert_eq!(answer().blocks, first.blocks);

    d.invoke_action("right".into(), 0);
    send("**second**");
    assert_eq!(d.get_events().row_count(), old_count);
    assert_eq!(d.get_messages(), main);
    assert_eq!(main.row_count(), 4);
    assert_eq!(main.row_data(1).unwrap().blocks, first.blocks);
    d.invoke_action("status".into(), 0);
    assert_eq!(d.get_events(), events);
    assert!(events.row_count() > old_count);
    let second = main.row_data(3).unwrap();
    assert_eq!(
        events.iter().find(|e| e.id == second.id).unwrap().blocks,
        second.blocks
    );
    assert_eq!(answer().blocks, first.blocks);
    assert!(answer().label.contains("主对话"));

    d.invoke_action("language".into(), 2);
    assert_ne!(d.get_messages(), main);
    assert_ne!(answer().blocks, first.blocks);
    assert_eq!(
        answer().blocks,
        d.get_messages().row_data(1).unwrap().blocks
    );
    assert!(answer().label.contains("Main chat"));
    d.invoke_action("new".into(), 0);
    assert_eq!(d.get_messages().row_count(), 0);
    send("new chat");
    assert_eq!(d.get_messages().row_data(1).unwrap().text, "new chat");
    assert!(d.get_messages().iter().all(|e| !e.text.contains("first")));
}

#[test]
fn failed_send_keeps_the_draft_and_only_explicit_discard_allows_a_dirty_close() {
    let tmp = tempfile::tempdir().unwrap();
    let profile = chat_profile(&tmp);
    let mut task = Task::new(1, "unchanged");
    task.send_user("saved".into()).unwrap();
    let ticket = task.schedule(&profile.agents)[0].ticket;
    task.finish(&profile.agents, ticket, Ok("answer".into()));
    task.unread = true;
    Store::open(tmp.path()).unwrap().task(&task).unwrap();

    platform::set_platform(Box::new(Headless)).unwrap();
    let ui = App::new().unwrap();
    let mut ctrl = controller::Controller::with_scanner(&ui, tmp.path(), Vec::new).unwrap();
    let d = ui.global::<Desk>();
    let tasks = tmp.path().join("tasks");
    let hidden = tmp.path().join("offline");
    std::fs::rename(&tasks, &hidden).unwrap();
    assert!(ctrl.action(&ui, "select", 1).is_err());
    d.set_draft("unsent".into());
    let long = "verify this line\n".repeat(1000);
    d.set_attachments(model(vec![TextFile::new("review.md", &long)]));
    assert!(ctrl.action(&ui, "send", 0).is_err());
    assert_eq!(d.get_draft(), "unsent");
    assert_eq!(
        d.get_attachments().row_data(0).unwrap().content,
        long.as_str()
    );
    assert_eq!(ctrl.runtime.chat(1).unwrap().active(), 0);
    assert!(!ctrl.request_close(&d, |_| rfd::MessageDialogResult::Cancel));
    assert_eq!(d.get_draft(), "unsent");
    assert!(ctrl.request_close(&d, |_| rfd::MessageDialogResult::No));
    ctrl.close(&d).unwrap();
    drop(ctrl);

    std::fs::rename(hidden, tasks).unwrap();
    let (_, chats) = Store::open(tmp.path()).unwrap().load().unwrap();
    assert!(chats[&1].unread);
    assert_eq!(chats[&1].last_main_message().unwrap().1.text, "answer");
}

#[test]
fn skipped_supplements_merge_into_saved_drafts_without_resending() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    chat_profile(&tmp);
    {
        let ui = App::new().unwrap();
        let state = Rc::new(RefCell::new(
            controller::Controller::with_scanner(&ui, tmp.path(), Vec::new).unwrap(),
        ));
        let _timer = controller::bind(&ui, state.clone());
        let d = ui.global::<Desk>();
        ui.show().unwrap();
        until(|| !d.get_scanning());
        d.set_draft("permission".into());
        d.invoke_action("send".into(), 0);
        until(|| d.get_approval() > 0);
        let content = "只核对测试，不要修改项目文件。\n".repeat(640);
        d.set_attachments(model(vec![TextFile::new("范围.txt", &content)]));
        for text in ["先不要改文件", "只读"] {
            d.set_draft(text.into());
            d.invoke_action("send".into(), 0);
        }
        assert_eq!(
            d.get_messages()
                .iter()
                .filter(|m| m.status == "等待管家处理")
                .count(),
            2
        );
        assert!(!d.get_silent());
        d.invoke_action("stop".into(), 0);
        until(|| !d.get_busy());
        let first = d.get_messages().row_data(0).unwrap();
        assert_eq!(first.status, "处理中断");
        let second = d.get_messages().row_data(1).unwrap();
        assert!(second.skipped && second.status == "未处理");
        assert_eq!(second.files.row_data(0).unwrap().content, content.as_str());
        d.set_draft("保留草稿".into());
        d.invoke_action("recover".into(), second.id);
        assert_eq!(d.get_draft(), "保留草稿\n\n先不要改文件");
        assert_eq!(d.get_attachments().row_count(), 1);
        frame(&ui, "review-skipped-zh", 960, 740);
        d.invoke_action("language".into(), 2);
        assert_eq!(
            d.get_messages().row_data(1).unwrap().status,
            "Not processed"
        );
        frame(&ui, "review-skipped", 960, 740);
        click(&ui, 350., 560.);
        assert!(d.get_file_open());
        assert_eq!(d.get_file_preview().content, content.as_str());
        frame(&ui, "review-file-preview", 960, 740);
        click(&ui, 851., 220.);
        assert!(d.get_file_open());
        click(&ui, 854., 70.);
        assert!(!d.get_file_open());
        click(&ui, 350., 245.);
        assert!(d.get_file_open());
        assert_eq!(d.get_file_preview().content, content.as_str());
        press(&ui, Key::Escape);
        assert!(!d.get_file_open());
        assert!(d.get_file_preview().content.is_empty());
        assert_eq!(d.get_draft(), "保留草稿\n\n先不要改文件");
        d.invoke_action("new".into(), 0);
        d.set_draft("another draft".into());
        d.invoke_change("draft".into());
        until(|| state.borrow().runtime.profile().drafts.contains_key(&0));
        assert!(state.borrow_mut().request_close(&d, |_| panic!()));
    }
    let ui = App::new().unwrap();
    let mut ctrl = controller::Controller::with_scanner(&ui, tmp.path(), Vec::new).unwrap();
    let d = ui.global::<Desk>();
    assert_eq!(d.get_draft(), "another draft");
    ctrl.action(&ui, "select", 1).unwrap();
    assert!(!d.get_busy() && d.get_approval() == 0);
    assert_eq!(d.get_draft(), "保留草稿\n\n先不要改文件");
    assert_eq!(d.get_attachments().row_data(0).unwrap().name, "范围.txt");
    assert_eq!(
        d.get_messages().row_data(0).unwrap().status,
        "Processing interrupted"
    );
    assert!(d.get_messages().row_data(1).unwrap().skipped);
    ctrl.action(&ui, "remove-file", 0).unwrap();
    assert_eq!(d.get_draft(), "保留草稿\n\n先不要改文件");
    assert_eq!(d.get_attachments().row_count(), 0);
    ctrl.action(&ui, "delete-chat", 1).unwrap();
    ctrl.action(&ui, "confirm-chat-change", 1).unwrap();
    assert!(!saved_profile(&ctrl.runtime).drafts.contains_key(&1));
    assert_eq!(d.get_draft(), "another draft");
}

#[test]
fn background_approval_and_quit_guard_are_scoped_and_reversible() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    chat_profile(&tmp);
    {
        let ui = App::new().unwrap();
        let state = Rc::new(RefCell::new(
            controller::Controller::with_scanner(&ui, tmp.path(), Vec::new).unwrap(),
        ));
        let _timer = controller::bind(&ui, state.clone());
        let d = ui.global::<Desk>();
        ui.show().unwrap();
        until(|| !d.get_scanning());
        for text in ["codex-ack", "permission"] {
            d.invoke_action("new".into(), 0);
            d.set_draft(text.into());
            d.invoke_action("send".into(), 0);
        }
        until(|| d.get_approval() != 0);
        let req = d.get_approval();
        d.invoke_action("new".into(), 0);
        d.set_draft("保留".into());
        d.invoke_action("right".into(), 0);
        assert_eq!(d.get_pending_count(), 1);
        assert_eq!(d.get_review(), 0);
        for w in [760, 959, 960] {
            frame(&ui, &format!("review-pending-{w}"), w, 560);
        }
        d.set_no_left(true);
        frame(&ui, "review-pending-hidden", 960, 560);
        click(&ui, 67., 33.);
        assert_eq!((d.get_task(), d.get_review()), (2, req));
        d.invoke_action("later".into(), 0);
        d.invoke_action("new".into(), 0);
        assert!(!state.borrow_mut().request_close(&d, |_| panic!()));
        assert!(
            d.get_quitting()
                && d.get_quit_description().contains("2 个任务")
                && d.get_quit_description().contains("1 个")
        );
        frame(&ui, "review-quit-zh", 760, 560);
        press(&ui, Key::Return);
        assert!(!d.get_quitting());
        assert!(
            state
                .borrow()
                .runtime
                .chats()
                .values()
                .all(|t| t.active() == 1)
        );
        assert_eq!(d.get_pending_count(), 1);
        d.invoke_action("language".into(), 2);
        assert!(!state.borrow_mut().request_close(&d, |_| panic!()));
        frame(&ui, "review-quit-en", 760, 560);
        assert!(d.get_quit_description().contains("2 task"));
        d.invoke_action("quit".into(), 0);
        assert!(
            state
                .borrow()
                .runtime
                .chats()
                .values()
                .all(|t| t.active() == 0)
        );
    }
    let r = together::runtime::Runtime::open(tmp.path()).unwrap();
    assert_eq!(r.profile().drafts[&0].text, "保留");
    assert_eq!(r.approvals().len(), 0);
    assert!(
        r.chats()
            .values()
            .all(|t| t.active() == 0 && t.members[&1].pending.is_empty())
    );
}

#[test]
fn active_peer_and_silent_finish_use_the_real_actor_and_never_send_a_follow_up() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let mut p = chat_profile(&tmp);
    Store::open(tmp.path())
        .unwrap()
        .save_agent(
            &mut p,
            Agent {
                name: "同伴".into(),
                engine: fixture(Kind::Codex),
                ..Default::default()
            },
        )
        .unwrap();
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, tmp.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    let d = ui.global::<Desk>();
    ui.show().unwrap();
    until(|| !d.get_scanning());
    d.set_draft("delegate-wait".into());
    d.invoke_action("send".into(), 0);
    until(|| d.get_active().row_count() == 1 && d.get_active().row_data(0).unwrap().id == 2);
    assert!(d.get_status().contains("同伴") && !d.get_silent());
    assert!(
        state
            .borrow_mut()
            .runtime
            .set_agent_disabled(2, true)
            .is_err()
    );
    d.invoke_action("status".into(), 0);
    assert_eq!(d.get_watching().id, 2);
    assert!(!d.get_no_right());
    d.invoke_action("back".into(), 0);
    frame(&ui, "review-running", 960, 640);
    d.set_draft("codex-ack".into());
    d.invoke_action("send".into(), 0);
    until(|| d.get_active().row_count() == 2);
    d.invoke_action("right".into(), 0);
    assert!(d.get_no_right());
    d.invoke_action("status".into(), 0);
    assert!(!d.get_no_right());
    assert_eq!(d.get_view(), TeamView::Members);
    assert_eq!(d.get_logs().iter().filter(|item| item.running).count(), 2);
    d.invoke_action("stop".into(), 0);
    until(|| !d.get_busy());
    d.invoke_action("new".into(), 0);
    d.set_draft("start".into());
    d.invoke_action("send".into(), 0);
    until(|| !d.get_busy());
    assert!(d.get_silent(), "{}", d.get_status());
    d.set_draft("draft".into());
    d.invoke_action("status".into(), 0);
    assert!(d.get_draft().starts_with("draft\n\n"));
    assert_eq!(d.get_messages().row_count(), 1);
    frame(&ui, "review-silent", 760, 560);
    d.invoke_action("team-search".into(), 0);
    d.set_query("帮忙检查".into());
    d.invoke_change("query".into());
    until(|| !d.get_search_pending());
    assert!(
        d.get_search_results()
            .row_data(0)
            .unwrap()
            .title
            .contains("同伴")
    );
    assert!(
        d.get_search_results()
            .row_data(0)
            .unwrap()
            .title
            .contains("私聊")
    );
    assert!(
        d.get_search_results()
            .row_data(1)
            .unwrap()
            .title
            .contains("工作记录")
    );
    frame(&ui, "review-team-search", 760, 560);
    d.invoke_action("open-result".into(), 0);
    assert_eq!(d.get_view(), TeamView::Chat);
    assert!(d.get_jump() > 0);
    d.invoke_action("back".into(), 0);
    assert_eq!(d.get_view(), TeamView::Progress);
    assert!(d.get_searching() && d.get_team_search());
    assert_eq!(d.get_query(), "帮忙检查");
    d.invoke_action("dismiss-search".into(), 0);
    d.set_draft("~~直接发布到生产环境~~ 仅在测试环境验证\n\n- ~~覆盖原件~~ 保留副本\n\n|发布范围|\n|---|\n|~~全量~~ 内测|".into());
    let text = d.get_draft();
    d.invoke_action("send".into(), 0);
    until(|| !d.get_busy());
    assert!(!d.get_silent());
    let answer = d.get_messages().row_data(2).unwrap();
    assert_eq!(answer.text, text);
    assert_eq!(
        answer.blocks.row_data(0).unwrap().text,
        "【已划去 · 直接发布到生产环境】 仅在测试环境验证"
    );
    assert!(
        answer
            .blocks
            .row_data(1)
            .unwrap()
            .text
            .contains("【已划去 · 覆盖原件】 保留副本")
    );
    assert_eq!(
        answer
            .blocks
            .row_data(2)
            .unwrap()
            .rows
            .row_data(1)
            .unwrap()
            .row_data(0)
            .unwrap(),
        "【已划去 · 全量】 内测"
    );
    frame(&ui, "review-markdown", 1100, 780);
    d.invoke_action("language".into(), 2);
    let translated = d.get_messages().row_data(2).unwrap();
    assert_eq!(translated.text, text);
    assert_eq!(
        translated.blocks.row_data(0).unwrap().text,
        "[Crossed out · 直接发布到生产环境] 仅在测试环境验证"
    );
    frame(&ui, "review-markdown-en", 960, 700);

    d.invoke_action("new".into(), 0);
    d.set_draft("delegate-fail".into());
    d.invoke_action("send".into(), 0);
    until(|| !d.get_busy());
    assert_eq!(d.get_failure(), 2);
    assert!(!d.get_silent());
    frame(&ui, "failure-pinned", 760, 560);
    click(&ui, 355., 383.);
    assert_eq!(d.get_watching().id, 2);
    assert!(d.get_watching().bad);
}

#[test]
fn welcome_returns_to_the_draft_and_edits_warn_only_on_session_changes() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    chat_profile(&tmp);
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, tmp.path(), || vec![fixture(Kind::Codex)])
            .unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    let d = ui.global::<Desk>();
    ui.show().unwrap();
    until(|| !d.get_scanning());
    d.set_greeting(true);
    d.set_no_right(false);
    d.set_draft("保留正文".into());
    frame(&ui, "review-solo", 760, 560);
    click(&ui, 112., 272.);
    assert!(d.get_form() && !d.get_editing());
    d.set_agent_name("复核".into());
    d.invoke_change("name".into());
    until(|| !d.get_loading());
    d.invoke_action("save".into(), 0);
    assert!(!d.get_form() && !d.get_solo() && d.get_page() == 0);
    assert_eq!(d.get_draft(), "保留正文");
    d.invoke_action("page".into(), 1);
    d.invoke_action("edit".into(), 2);
    until(|| !d.get_loading());
    d.set_intro("new intro".into());
    d.invoke_change("config".into());
    assert!(!d.get_new_session());
    d.set_agent_name(" 复核 ".into());
    d.invoke_change("name".into());
    assert!(!d.get_new_session());
    d.set_instruction("new instruction".into());
    d.invoke_change("config".into());
    assert!(d.get_new_session());
    frame(&ui, "review-session-zh", 760, 560);
    d.invoke_action("cancel".into(), 0);
    d.invoke_action("language".into(), 2);
    d.invoke_action("edit".into(), 2);
    d.set_agent_name("Reviewer".into());
    d.invoke_change("name".into());
    assert!(d.get_new_session());
    frame(&ui, "review-session-en", 1024, 640);
    d.invoke_action("save".into(), 0);
    assert_eq!(state.borrow().runtime.profile().agents[1].revision, 2);
    d.invoke_action("disable".into(), 2);
    assert!(d.get_cards().row_data(1).unwrap().disabled);
    let saved = saved_profile(&state.borrow().runtime);
    assert!(saved.agents[1].disabled && saved.agents[1].cwd.is_dir());
    assert!(
        state
            .borrow_mut()
            .runtime
            .set_agent_disabled(1, true)
            .is_err()
    );
    d.invoke_action("enable".into(), 2);
    assert!(!saved_profile(&state.borrow().runtime).agents[1].disabled);
}
