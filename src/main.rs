#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod desktop;

use together::tr;

fn main() -> anyhow::Result<()> {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().as_deref() == Some(std::ffi::OsStr::new("--mcp")) {
        let endpoint = arguments
            .next()
            .ok_or_else(|| anyhow::anyhow!(tr!("Missing collaboration endpoint")))?;
        use together::i18n::Language;
        match arguments.next().as_deref().and_then(|s| s.to_str()) {
            Some("en") => Language::En,
            Some("zh") => Language::Zh,
            _ => Language::System,
        }
        .activate();
        return together::engine::serve_stdio(std::path::Path::new(&endpoint));
    }
    desktop::run()
}
