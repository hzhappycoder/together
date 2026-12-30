#[cfg(target_os = "linux")]
pub(super) fn copy(text: &str) -> Result<(), slint::PlatformError> {
    // On X11 and Wayland the owner must keep serving paste requests after the click.
    i_slint_backend_selector::with_global_context(|context| {
        context
            .platform()
            .set_clipboard_text(text, slint::platform::Clipboard::DefaultClipboard)
    })
}

#[cfg(not(target_os = "linux"))]
pub(super) fn copy(text: &str) -> Result<(), arboard::Error> {
    arboard::Clipboard::new()?.set_text(text)
}
