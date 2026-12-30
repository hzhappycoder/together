use super::{App, Controller, Desk, show_error};
use slint::{ComponentHandle, Timer, TimerMode};
use std::{cell::RefCell, rc::Rc, time::Duration};
use together::tr;

pub fn bind(ui: &App, c: Rc<RefCell<Controller>>) -> Timer {
    let (weak, ctx) = (ui.as_weak(), Rc::downgrade(&c));
    ui.window().on_close_requested(move || {
        use slint::CloseRequestResponse::{HideWindow, KeepWindowShown};
        if let (Some(ui), Some(ctx)) = (weak.upgrade(), ctx.upgrade()) {
            let Ok(mut ctrl) = ctx.try_borrow_mut() else {
                return KeepWindowShown;
            };
            let d = ui.global::<Desk>();
            let close = ctrl.request_close(&d, save_prompt);
            if !close {
                return KeepWindowShown;
            }
        }
        HideWindow
    });
    let d = ui.global::<Desk>();
    crate::desktop::selection::bind(ui);
    super::view::preview::bind(ui);
    let (weak, ctx) = (ui.as_weak(), Rc::downgrade(&c));
    d.on_message_size(move |id, long| {
        if let Some(ui) = weak.upgrade()
            && let Some(ctx) = ctx.upgrade()
            && let Ok(mut ctrl) = ctx.try_borrow_mut()
        {
            ctrl.timeline.message_size(&ui.global::<Desk>(), id, long);
        }
    });
    d.on_activity_lines(super::view::activity_lines);
    d.on_workspace_label(|path, parent| super::view::workspace_label(&path, parent).into());
    let (weak, ctx) = (ui.as_weak(), Rc::downgrade(&c));
    d.on_action(move |key, id| {
        if let Some(ui) = weak.upgrade()
            && let Some(ctx) = ctx.upgrade()
            && let Ok(mut ctrl) = ctx.try_borrow_mut()
            && let Err(e) = ctrl.action(&ui, &key, id)
        {
            show_error(&ui.global::<Desk>(), e)
        }
    });
    let (weak, ctx) = (ui.as_weak(), Rc::downgrade(&c));
    d.on_change(move |key| {
        if let Some(ui) = weak.upgrade()
            && let Some(ctx) = ctx.upgrade()
            && let Ok(mut ctrl) = ctx.try_borrow_mut()
        {
            ctrl.change(&ui.global::<Desk>(), &key)
        }
    });
    let (weak, ctx) = (ui.as_weak(), Rc::downgrade(&c));
    d.on_locate(move |id, y| {
        if let Some(ui) = weak.upgrade()
            && let Some(ctx) = ctx.upgrade()
            && let Ok(mut ctrl) = ctx.try_borrow_mut()
        {
            ctrl.locate(&ui.global::<Desk>(), id, y)
        }
    });
    let weak = ui.as_weak();
    d.on_copy(move |s| {
        if let Err(e) = crate::desktop::clipboard::copy(&s)
            && let Some(ui) = weak.upgrade()
        {
            ui.global::<Desk>()
                .set_error(tr!("Could not copy. {}", e).into())
        }
    });
    let weak = ui.as_weak();
    let c = Rc::downgrade(&c);
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, Duration::from_millis(40), move || {
        if let Some(ui) = weak.upgrade()
            && let Some(c) = c.upgrade()
            && let Ok(mut ctrl) = c.try_borrow_mut()
            && let Err(e) = ctrl.tick(&ui.global::<Desk>())
        {
            show_error(&ui.global::<Desk>(), e)
        }
    });
    timer
}

pub(super) fn save_prompt(message: String) -> rfd::MessageDialogResult {
    rfd::MessageDialog::new()
        .set_title(tr!("Could not finish saving Together data"))
        .set_level(rfd::MessageLevel::Warning)
        .set_description(message)
        .set_buttons(rfd::MessageButtons::YesNoCancel)
        .show()
}
