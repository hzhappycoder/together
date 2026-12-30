pub(crate) mod security;
pub(super) use security::restrict;
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

const EXTENSIONS: [&str; 3] = ["exe", "cmd", "bat"];

pub fn executable(path: &Path) -> bool {
    path.is_absolute()
        && path.is_file()
        && path.extension().is_some_and(|ext| {
            EXTENSIONS.iter().any(|x| ext.eq_ignore_ascii_case(x)) || ext.eq_ignore_ascii_case("py")
        })
}

pub(crate) fn programs<'a>(dir: &'a Path, name: &'a str) -> impl Iterator<Item = PathBuf> + 'a {
    EXTENSIONS
        .into_iter()
        .map(move |ext| dir.join(format!("{name}.{ext}")))
}

fn on_path(name: &str) -> Option<PathBuf> {
    crate::engine::paths()
        .into_iter()
        .map(|dir| dir.join(name))
        .find(|file| file.is_file())
}

// npm .cmd shims reparse arguments through cmd.exe, which can corrupt MCP
// JSON. For the standard node launcher use its actual entry point directly.
pub(crate) fn npm_entry(path: &Path) -> Option<PathBuf> {
    if !path.extension()?.eq_ignore_ascii_case("cmd") || path.metadata().ok()?.len() > 16384 {
        return None;
    }
    let shim = fs::read_to_string(path).ok()?;
    if !shim.contains("node.exe") {
        return None;
    }
    let script = shim.lines().find_map(|line| {
        // Leave custom launchers that supply extra flags or change arguments intact.
        let call = line
            .trim_end()
            .strip_suffix("%*")?
            .trim_end()
            .strip_suffix('"')?;
        let (launcher, part) = call.rsplit_once('"')?;
        let launcher = launcher.trim_end().to_ascii_lowercase();
        if !["node.exe\"", "\"%_prog%\"", "node"]
            .iter()
            .any(|node| launcher.ends_with(node))
        {
            return None;
        }
        let relative = part
            .strip_prefix(r"%dp0%\")
            .or_else(|| part.strip_prefix(r"%~dp0"))?;
        let relative = relative.trim_start_matches('\\');
        relative.starts_with(r"node_modules\").then_some(relative)
    })?;
    let entry = path.parent()?.join(script);
    entry.is_file().then_some(entry)
}

pub(crate) fn command(path: &Path) -> io::Result<Command> {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("py"))
    {
        let python = on_path("python.exe")
            .or_else(|| on_path("python3.exe"))
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        let mut command = Command::new(python);
        // Embedded Python can ignore the environment when a ._pth file is present.
        command.args(["-X", "utf8"]).arg(path);
        return Ok(command);
    }
    if let Some(entry) = npm_entry(path)
        && let Some(node) = Some(path.with_file_name("node.exe"))
            .filter(|p| p.is_file())
            .or_else(|| on_path("node.exe"))
    {
        let mut command = Command::new(node);
        command.arg(entry);
        return Ok(command);
    }
    Ok(Command::new(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn npm_shim_passes_json_to_node_without_a_shell() {
        let dir = tempfile::tempdir().unwrap();
        let node = dir.path().join("node.exe");
        let shim = dir.path().join("demo.cmd");
        let entry = dir.path().join(r"node_modules\demo\cli.js");
        fs::create_dir_all(entry.parent().unwrap()).unwrap();
        fs::write(&node, "").unwrap();
        fs::write(&entry, "").unwrap();
        fs::write(
            &shim,
            r#""%dp0%\node.exe" "%dp0%\node_modules\demo\cli.js" %*"#,
        )
        .unwrap();
        let mut cmd = command(&shim).unwrap();
        let config = r#"{"directory":"中文 & spaces"}"#;
        cmd.arg(config);
        assert_eq!(cmd.get_program(), node.as_os_str());
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            [entry.as_os_str(), std::ffi::OsStr::new(config)]
        );
        fs::write(
            &shim,
            "@IF EXIST \"%dp0%\\node.exe\" (\r\nSET \"_prog=%dp0%\\node.exe\"\r\n)\r\n\
             endLocal & \"%_prog%\" \"%dp0%\\node_modules\\demo\\cli.js\" %*\r\n",
        )
        .unwrap();
        assert_eq!(npm_entry(&shim), Some(entry));
        fs::write(
            &shim,
            r#""%dp0%\node.exe" --custom "%dp0%\node_modules\demo\cli.js" %*"#,
        )
        .unwrap();
        assert_eq!(command(&shim).unwrap().get_program(), shim.as_os_str());
    }
}
