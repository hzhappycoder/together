use super::*;
use slint::{Model, platform::WindowEvent};
use std::cell::RefCell;
use together::{
    domain::{Agent, Kind},
    i18n::Language,
    store::Store,
};

fn draw(ui: &App) {
    platform::update_timers_and_animations();
    ui.window().take_snapshot().unwrap();
}

fn scroll(ui: &App, delta_y: f32) {
    ui.window().dispatch_event(WindowEvent::PointerScrolled {
        position: slint::LogicalPosition::new(450., 245.),
        delta_x: 0.,
        delta_y,
    });
    draw(ui);
}

#[test]
fn working_status_follows_the_message_and_opens_the_log() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let mut profile = chats::chat_profile(&tmp);
    profile.layout.hide_right = false;
    Store::open(tmp.path()).unwrap().profile(&profile).unwrap();
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, tmp.path(), Vec::new).unwrap(),
    ));
    let timer = controller::bind(&ui, state.clone());
    let d = ui.global::<Desk>();
    ui.show().unwrap();
    until(|| !d.get_scanning());
    // Hold the fixture reply until both layouts have rendered the first message.
    timer.stop();
    d.set_theme(1);
    d.set_draft("请进行今日的云相册上传服务巡检".into());
    d.invoke_action("send".into(), 0);
    frame(&ui, "working-zh", 1440, 900);
    assert_eq!(d.get_status(), "管家正在工作");
    assert_eq!(d.get_messages().row_count(), 1);
    click(&ui, 450., 723.);
    assert_eq!(
        d.get_view(),
        TeamView::Progress,
        "no action above the composer"
    );
    click(&ui, 435., 190.);
    assert_eq!(d.get_view(), TeamView::Member);
    assert_eq!(d.get_watching().id, 1);
    d.invoke_action("back".into(), 0);
    d.invoke_action("language".into(), 2);
    d.set_reduced(true);
    d.set_theme(2);
    frame(&ui, "working-en", 760, 560);
    assert_eq!(d.get_status(), "管家 is working");
    click(&ui, 195., 190.);
    assert_eq!(d.get_view(), TeamView::Member);
    assert_eq!(
        saved_profile(&state.borrow().runtime).language,
        Language::En
    );
    d.invoke_action("back".into(), 0);
    timer.restart();
    until(|| !d.get_busy());
    draw(&ui);
    assert!(d.get_status().is_empty());
    assert_eq!(d.get_messages().row_count(), 2);
    click(&ui, 195., 190.);
    assert_eq!(d.get_view(), TeamView::Progress);
}

#[test]
fn main_replies_remain_separate_and_unread_until_reached_in_order() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let mut profile = chats::chat_profile(&tmp);
    Store::open(tmp.path())
        .unwrap()
        .save_agent(
            &mut profile,
            Agent {
                name: "运维专家".into(),
                engine: fixture(Kind::Codex),
                ..Default::default()
            },
        )
        .unwrap();
    let release = |file: &str| std::fs::write(profile.agents[1].cwd.join(file), "").unwrap();
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, tmp.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    let d = ui.global::<Desk>();
    ui.show().unwrap();
    until(|| !d.get_scanning());
    d.set_theme(2);
    d.set_draft("请核对今天的生产巡检结果".into());
    d.invoke_action("send".into(), 0);
    until(|| d.get_messages().row_count() == 2);
    frame(&ui, "wrap-start", 1024, 640);
    let rows = d.get_messages();
    assert!(!rows.row_data(1).unwrap().divider);
    assert!(d.get_main_follow() && d.get_main_pos() < -100.);
    scroll(&ui, 200.);
    assert!(!d.get_main_follow());
    click(&ui, 470., 430.);
    assert_eq!(
        d.get_view(),
        TeamView::Progress,
        "the status scrolled out with the reply"
    );
    let reading = d.get_main_pos();
    release("risk");
    until(|| d.get_main_unread() == 1);
    let first = d.get_first_unread();
    assert_eq!(rows.row_data(2).unwrap().id, first);
    assert!(rows.row_data(2).unwrap().divider);
    release("ready");
    until(|| state.borrow().runtime.chats()[&1].wrapping_up());
    assert!(d.get_status().contains("收尾"), "{}", d.get_status());
    assert_eq!(d.get_main_unread(), 1);
    frame(&ui, "wrap-wait-zh", 1024, 640);
    d.invoke_action("language".into(), 2);
    assert!(d.get_status().contains("wrapping up"), "{}", d.get_status());
    frame(&ui, "wrap-wait-en", 760, 560);
    d.invoke_action("language".into(), 1);
    frame(&ui, "wrap-wait-restored", 1024, 640);
    release("finish");
    until(|| !d.get_busy());
    frame(&ui, "wrap-unread-zh", 1024, 640);
    assert_eq!(d.get_main_unread(), 2, "{}", d.get_status());
    assert_eq!(d.get_first_unread(), first);
    assert!((d.get_main_pos() - reading).abs() < 2.);
    d.invoke_action("new".into(), 0);
    assert_eq!(d.get_main_unread(), 0);
    d.invoke_action("select".into(), 1);
    frame(&ui, "wrap-unread-return", 1024, 640);
    assert_eq!(d.get_main_unread(), 2);
    assert!((d.get_main_pos() - reading).abs() < 2.);
    d.invoke_action("language".into(), 2);
    d.set_theme(1);
    frame(&ui, "wrap-unread-en", 1024, 640);
    let rows = d.get_messages();
    assert_eq!(rows.row_count(), 4);
    assert!(rows.row_data(3).unwrap().divider);
    assert!(
        rows.iter()
            .all(|r| !r.text.contains("[UPDATE]") && !r.text.contains("[WRAP_UP]"))
    );
    let center = (1024. + d.get_left()) / 2.;
    click(&ui, center, 640. - 31. - 120. - 12. - 30.);
    until(|| {
        draw(&ui);
        d.get_highlighted() == first
    });
    assert!(!d.get_main_follow() && d.get_main_pos() < reading);
    until(|| {
        draw(&ui);
        d.get_main_unread() == 1
    });
    assert_eq!(d.get_first_unread(), rows.row_data(3).unwrap().id);
    frame(&ui, "wrap-first-unread-en", 1024, 640);
    scroll(&ui, -100_000.);
    until(|| d.get_main_follow() && d.get_main_unread() == 0);
    d.invoke_action("language".into(), 1);
    d.set_theme(2);
    until(|| d.get_highlighted() == 0);
    frame(&ui, "wrap-divider-zh", 1024, 640);
    scroll(&ui, 150.);
    draw(&ui);
    assert_eq!(d.get_main_unread(), 0);
    assert!(!d.get_main_follow());
    click(&ui, center, 640. - 31. - 120. - 12. - 30.);
    assert!(d.get_main_follow());
    d.set_draft("next question".into());
    d.invoke_action("send".into(), 0);
    until(|| !d.get_busy());
    assert_eq!(d.get_main_unread(), 0);
    assert!(!d.get_messages().row_data(5).unwrap().divider);
    assert_eq!(
        saved_profile(&state.borrow().runtime).language,
        Language::Zh
    );
}

#[test]
fn restarting_a_chat_opens_the_first_unread_reply_and_clears_only_seen_messages() {
    use together::domain::Task;
    platform::set_platform(Box::new(Headless)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let mut profile = chats::chat_profile(&tmp);
    profile.current = 1;
    let mut task = Task::new(1, "Daily inspection");
    task.send_user("Check the daily report.".into()).unwrap();
    let ticket = task.schedule(&profile.agents)[0].ticket;
    task.finish(
        &profile.agents,
        ticket,
        Ok("First unread paragraph.\n\n".repeat(30)),
    );
    let first = task.last_main_message().unwrap().0.id;
    task.unread = true;
    task.first_unread = Some(first);
    task.send_user("Follow up".into()).unwrap();
    let ticket = task.schedule(&profile.agents)[0].ticket;
    task.finish(&profile.agents, ticket, Ok("Next reply".into()));
    let last = task.last_main_message().unwrap().0.id;
    {
        let store = Store::open(tmp.path()).unwrap();
        store.profile(&profile).unwrap();
        store.task(&task).unwrap();
    }
    let ui = App::new().unwrap();
    let state = Rc::new(RefCell::new(
        controller::Controller::with_scanner(&ui, tmp.path(), Vec::new).unwrap(),
    ));
    let _timer = controller::bind(&ui, state.clone());
    let d = ui.global::<Desk>();
    ui.show().unwrap();
    ui.window().set_size(PhysicalSize::new(1024, 640));
    assert_eq!(d.get_main_unread(), 2);
    until(|| {
        draw(&ui);
        d.get_highlighted() == first as i32 && d.get_main_unread() == 1
    });
    assert!(!d.get_main_follow());
    assert_eq!(d.get_first_unread(), last as i32);
    assert_eq!(state.borrow().runtime.chats()[&1].first_unread, Some(last));
    click(
        &ui,
        (1024. + d.get_left()) / 2.,
        640. - 31. - 120. - 12. - 30.,
    );
    until(|| {
        draw(&ui);
        d.get_main_follow() && d.get_main_unread() == 0
    });
    assert!(!state.borrow().runtime.chats()[&1].unread);
    assert!(!d.get_history().row_data(0).unwrap().unread);
}
