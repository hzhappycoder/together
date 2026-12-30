use super::{App, Desk};
use together::i18n::{self, Language};

pub(super) fn create() -> Result<App, slint::PlatformError> {
    // Winit can fail to create a GL surface after Slint has already chosen a renderer.
    // Remote desktops and machines without a working driver must still show the first window.
    if cfg!(any(windows, target_os = "linux"))
        && std::env::var_os("SLINT_BACKEND").is_none_or(|backend| backend.is_empty())
    {
        slint::BackendSelector::new()
            .backend_name("winit-software".into())
            .select()?;
    }
    App::new()
}

pub(super) fn set_fonts(desk: &Desk) {
    if cfg!(target_os = "macos") {
        desk.set_ui_font("PingFang SC".into());
        desk.set_code_font("Menlo".into());
    } else if cfg!(windows) {
        desk.set_ui_font("Segoe UI".into());
        desk.set_code_font("Consolas".into());
    }
}

pub(super) fn select_language(desk: &Desk, language: Language) -> anyhow::Result<()> {
    language.activate();
    slint::select_bundled_translation(i18n::code())?;
    // Native names remain recognizable even if the current UI language is unfamiliar.
    let names = Language::OPTIONS.map(|option| {
        slint::SharedString::from(match option {
            Language::System => together::tr!("System default"),
            Language::Zh => "中文",
            Language::En => "English",
        })
    });
    desk.set_language_options(slint::ModelRc::from(&names[..]));
    desk.set_language(
        Language::OPTIONS
            .iter()
            .position(|&l| l == language)
            .unwrap() as i32,
    );
    Ok(())
}

// Winit only creates the application menu. AppKit's native panel fields use
// Edit menu key equivalents, while Slint handles those keys itself.
#[cfg(target_os = "macos")]
pub(super) fn with_file_dialog_menu<T>(show: impl FnOnce() -> T) -> T {
    use objc2::{MainThreadMarker, sel};
    use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
    use objc2_foundation::NSString;
    use together::tr;

    let Some(mtm) = MainThreadMarker::new() else {
        return show();
    };
    let Some(bar) = NSApplication::sharedApplication(mtm).mainMenu() else {
        return show();
    };
    let edit = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str(tr!("Edit")));
    for (label, action, key) in [
        (tr!("Cut"), sel!(cut:), "x"),
        (tr!("Copy"), sel!(copy:), "c"),
        (tr!("Paste"), sel!(paste:), "v"),
        (tr!("Select All"), sel!(selectAll:), "a"),
    ] {
        // SAFETY: All four selectors are standard one-sender AppKit actions.
        // Leave the target unset so the native first responder receives them.
        unsafe {
            edit.addItemWithTitle_action_keyEquivalent(
                &NSString::from_str(label),
                Some(action),
                &NSString::from_str(key),
            );
        }
    }
    let item = NSMenuItem::new(mtm);
    bar.addItem(&item);
    item.setSubmenu(Some(&edit));
    let result = show();
    bar.removeItem(&item);
    result
}

#[cfg(target_os = "macos")]
pub(super) fn app_menu_item(
    action: objc2::runtime::Sel,
) -> Option<(objc2::rc::Retained<objc2_app_kit::NSMenu>, isize)> {
    let app = objc2_app_kit::NSApplication::sharedApplication(objc2::MainThreadMarker::new()?);
    let menu = app.mainMenu()?.itemAtIndex(0)?.submenu()?;
    let index = (0..menu.numberOfItems())
        .find(|&i| menu.itemAtIndex(i).and_then(|item| item.action()) == Some(action))?;
    Some((menu, index))
}

// AppKit creates the application menu when the event loop starts. A zero-delay
// timer can fire earlier, while the window is being shown for the first time.
#[cfg(target_os = "macos")]
pub(super) fn guard_quit_menu() -> Result<(), slint::EventLoopError> {
    slint::invoke_from_event_loop(|| {
        use objc2::{MainThreadMarker, sel};
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
        let window = app
            .mainWindow()
            .or_else(|| app.windows().iter().find(|w| w.canBecomeMainWindow()));
        if let Some((menu, index)) = app_menu_item(sel!(terminate:))
            && let Some(item) = menu.itemAtIndex(index)
        {
            // SAFETY: performClose: is a standard single-sender NSWindow action.
            // Address our single window directly even when it is not key.
            // AppKit keeps a weak target and falls back to the responder chain.
            unsafe {
                item.setTarget(window.as_deref().map(|w| w.as_ref()));
                item.setAction(Some(sel!(performClose:)));
            }
        }
    })
}
