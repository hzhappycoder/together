use crate::{
    domain::{Engine, Kind},
    platform::{executable, programs},
};
use std::{
    env,
    path::{Path, PathBuf},
};

pub fn paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut add = |path: PathBuf| {
        if path.is_absolute() && !paths.contains(&path) {
            paths.push(path);
        }
    };
    for p in env::split_paths(&env::var_os("PATH").unwrap_or_default()) {
        add(p);
    }
    if let Some(home) = env::home_dir() {
        for suffix in [
            ".local/bin",
            ".npm-global/bin",
            ".opencode/bin",
            ".bun/bin",
            ".volta/bin",
            ".cargo/bin",
            #[cfg(target_os = "macos")]
            "Library/pnpm",
            #[cfg(windows)]
            "scoop/shims",
            ".local/share/pnpm",
            ".asdf/shims",
            ".local/share/mise/shims",
        ] {
            add(home.join(suffix));
        }
    }
    for var in ["PNPM_HOME", "NVM_BIN"] {
        if let Some(p) = env::var_os(var) {
            add(p.into());
        }
    }
    #[cfg(windows)]
    for (key, suffix) in [
        ("APPDATA", "npm"),
        ("LOCALAPPDATA", "pnpm"),
        ("LOCALAPPDATA", "Volta/bin"),
        ("ProgramFiles", "nodejs"),
    ] {
        if let Some(base) = env::var_os(key) {
            add(PathBuf::from(base).join(suffix));
        }
    }
    #[cfg(unix)]
    for p in [
        #[cfg(target_os = "macos")]
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/usr/bin",
        "/bin",
    ] {
        add(p.into());
    }
    paths
}

pub fn scan_programs() -> Vec<&'static str> {
    Kind::ALL
        .iter()
        .flat_map(|kind| kind.programs().iter().copied())
        .filter(|s| matches_host(s))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub fn scan() -> Vec<Engine> {
    let mut dirs = paths();
    // Use vendor directories for discovery only. Keep them out of other engines' PATH.
    let mut add = |dir: PathBuf| {
        if dir.is_absolute() && dir.is_dir() && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    };
    if let Some(home) = env::home_dir() {
        for suffix in [
            ".ante/bin",
            ".claude/local",
            ".cursor/bin",
            ".kiro/bin",
            ".qoder/entry",
            ".qoder-cn/entry",
            ".hermes/venv/bin",
            #[cfg(windows)]
            ".hermes/venv/Scripts",
            ".factory/bin",
            ".kilo/bin",
            ".codebuddy/bin",
            ".codeartsdoer/installers/bin",
            ".local/share/uv/tools/bin",
        ] {
            add(home.join(suffix));
        }
    }
    for key in ["POOL_INSTALL_DIR", "XDG_BIN_HOME"] {
        if let Some(dir) = env::var_os(key) {
            add(dir.into());
        }
    }
    #[cfg(windows)]
    if let Some(local) = env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        add(local.join("Programs/Duo"));
        add(local.join("Programs/pool/bin"));
    }
    find_in(&dirs)
}

// The standalone Duo and Poolside downloads include the target in the file
// name. A shared tools directory can contain more than one operating system.
fn matches_host(name: &str) -> bool {
    let Some(variant) = name
        .strip_prefix("duo-")
        .or_else(|| name.strip_prefix("pool-"))
    else {
        return true;
    };
    let Some((os, arch)) = variant.split_once('-') else {
        return false;
    };
    let system = match env::consts::OS {
        "macos" => "darwin",
        other => other,
    };
    os == system
        && match arch {
            "arm64" => cfg!(target_arch = "aarch64"),
            "amd64" | "x64" | "x64-baseline" => cfg!(target_arch = "x86_64"),
            #[cfg(target_arch = "x86_64")]
            "x64-modern" => std::is_x86_feature_detected!("avx2"),
            _ => false,
        }
}

// Generic aliases can name unrelated commands. Verify their origin before accepting them.
fn matches_program(path: &Path, name: &str) -> bool {
    if !executable(path) {
        return false;
    }
    // The Python package for Minion Code installs both minion-code and mcode.
    // When the dedicated command is present, avoid listing the same package again as MiniMax
    // Code.
    let marker = match name {
        "mcode"
            if path
                .parent()
                .is_some_and(|dir| programs(dir, "minion-code").any(|p| executable(&p))) =>
        {
            "minimax"
        }
        "agent" => "cursor-agent",
        "cmd" => "command-code",
        "cbc" => "codebuddy",
        _ => return true,
    };
    // npm installs symlinks on Unix and small batch files on Windows.
    #[cfg(windows)]
    let entry = crate::platform::npm_entry(path);
    #[cfg(windows)]
    let path = entry.as_deref().unwrap_or(path);
    path.canonicalize()
        .is_ok_and(|p| p.to_string_lossy().to_ascii_lowercase().contains(marker))
}

fn find_in(dirs: &[PathBuf]) -> Vec<Engine> {
    let mut found = Vec::new();
    for &kind in Kind::ALL {
        if let Some(path) = kind
            .programs()
            .iter()
            .filter(|name| matches_host(name))
            .find_map(|name| {
                dirs.iter()
                    .flat_map(|p| programs(p, name))
                    .find(|p| matches_program(p, name))
            })
        {
            // The CodeArts launcher overrides network settings. Prefer the bundled native binary
            // for standard installations.
            let path = if kind == Kind::CodeArts {
                crate::platform::canonicalize(&path)
                    .ok()
                    .filter(|p| {
                        p.ends_with(".codeartsdoer/installers/codearts")
                            || cfg!(windows)
                                && p.with_extension("")
                                    .ends_with(".codeartsdoer/installers/codearts")
                    })
                    .and_then(|p| {
                        programs(&p.with_file_name("bin"), "codearts").find(|p| executable(p))
                    })
                    .unwrap_or(path)
            } else {
                path
            };
            found.push(Engine { kind, path });
        }
    }
    found
}

#[test]
fn standalone_downloads_match_the_host_in_a_shared_tools_folder() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = [dir.path().to_owned()];
    for kind in [Kind::GitLab, Kind::Poolside] {
        for name in kind.programs().iter().skip(1) {
            let path = programs(dir.path(), name).next().unwrap();
            std::fs::write(&path, "").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
            }
        }
    }
    let found = find_in(&dirs);
    let system = if cfg!(target_os = "macos") {
        "darwin"
    } else {
        env::consts::OS
    };
    let (duo, pool) = match env::consts::ARCH {
        "aarch64" => ("arm64", "arm64"),
        "x86_64" if cfg!(target_os = "linux") => ("x64", "amd64"),
        "x86_64" => ("x64-baseline", "amd64"),
        _ => {
            assert!(found.is_empty());
            return;
        }
    };
    assert_eq!(found.len(), 2);
    for (kind, arch) in [(Kind::GitLab, duo), (Kind::Poolside, pool)] {
        let name = format!("{}-{system}-{arch}", kind.program());
        let path = programs(dir.path(), &name).next().unwrap();
        assert!(found.contains(&Engine { kind, path }), "{found:?}");
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{
        collections::HashSet,
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };

    #[test]
    fn every_preset_is_discoverable_without_launching_anything() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = [dir.path().to_owned()];
        let mut titles = HashSet::new();
        let mut programs = HashSet::new();
        let mut expected = Vec::new();
        for &kind in Kind::ALL {
            assert!(titles.insert(kind.title()));
            let serialized = serde_json::to_string(&kind).unwrap();
            assert_eq!(serde_json::from_str::<Kind>(&serialized).unwrap(), kind);
            for &program in kind.programs() {
                assert!(programs.insert(program), "{program}");
                let target = if program == "mcode" {
                    let source = dir.path().join("minimax-code");
                    fs::write(&source, "").unwrap();
                    fs::set_permissions(&source, fs::Permissions::from_mode(0o700)).unwrap();
                    source
                } else {
                    PathBuf::from("/usr/bin/false")
                };
                symlink(target, dir.path().join(program)).unwrap();
            }
            if !kind.manual_only() {
                expected.push(Engine {
                    kind,
                    path: dir.path().join(kind.program()),
                });
            }
        }
        assert_eq!(find_in(&dirs), expected);
        for e in expected {
            fs::remove_file(e.path).unwrap();
        }
        // Generic aliases must not identify unrelated software as Cursor or Command Code.
        assert!(!find_in(&dirs).iter().any(|e| e.kind == Kind::Cursor));
    }

    #[test]
    fn generic_aliases_require_a_matching_installation() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = [dir.path().to_owned()];
        for (kind, name, marker) in [
            (Kind::Cursor, "agent", "cursor-agent"),
            (Kind::CodeBuddy, "cbc", "CodeBuddy"),
            (Kind::CommandCode, "cmd", "command-code"),
        ] {
            let alias = dir.path().join(name);
            symlink("/usr/bin/false", &alias).unwrap();
            assert!(find_in(&dirs).is_empty());
            fs::remove_file(&alias).unwrap();
            let vendor = dir.path().join(marker);
            fs::create_dir(&vendor).unwrap();
            let entry = vendor.join("cli");
            fs::write(&entry, "").unwrap();
            fs::set_permissions(&entry, fs::Permissions::from_mode(0o700)).unwrap();
            symlink(entry, &alias).unwrap();
            assert_eq!(
                find_in(&dirs),
                [Engine {
                    kind,
                    path: alias.clone()
                }]
            );
            fs::remove_file(alias).unwrap();
        }
    }

    #[test]
    fn codearts_prefers_the_native_program_only_for_the_vendor_wrapper() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = [dir.path().to_owned()];
        let install = dir.path().join(".codeartsdoer/installers");
        fs::create_dir_all(install.join("bin")).unwrap();
        let wrapper = install.join("codearts");
        fs::write(&wrapper, "").unwrap();
        fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
        let cli = dir.path().join("codearts");
        symlink(&wrapper, &cli).unwrap();
        assert_eq!(find_in(&dirs)[0].path, cli);
        let native = install.join("bin/codearts");
        symlink("/usr/bin/false", &native).unwrap();
        assert_eq!(
            find_in(&dirs)[0].path,
            install.canonicalize().unwrap().join("bin/codearts")
        );
    }

    #[test]
    fn minion_short_command_is_not_a_second_minimax_installation() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = [dir.path().to_owned()];
        for program in ["mcode", "minion-code"] {
            symlink("/usr/bin/false", dir.path().join(program)).unwrap();
        }
        let found = find_in(&dirs);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, Kind::Minion);
    }

    #[test]
    fn rescan_only_lists_recognized_executables() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = [dir.path().to_owned()];
        let cli = dir.path().join("qodercn");
        fs::write(&cli, "not executable").unwrap();
        symlink("/usr/bin/false", dir.path().join("custom-launcher")).unwrap();
        assert!(find_in(&dirs).is_empty());
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(
            find_in(&dirs),
            [Engine {
                kind: Kind::QoderCn,
                path: cli.clone()
            }]
        );
        fs::remove_file(cli).unwrap();
        assert!(find_in(&dirs).is_empty());
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;
    use std::fs;

    #[test]
    fn every_preset_can_be_found_as_a_windows_launcher() {
        for ext in ["exe", "cmd", "bat"] {
            let temp = tempfile::tempdir().unwrap();
            let dirs = [temp.path().to_owned(), temp.path().join("minimax")];
            fs::create_dir(&dirs[1]).unwrap();
            let mut expected = Vec::new();
            for &kind in Kind::ALL.iter().filter(|k| !k.manual_only()) {
                // Keep MiniMax's mcode separate from the Minion package's alias.
                let dir = if kind == Kind::MiniMax {
                    &dirs[1]
                } else {
                    &dirs[0]
                };
                let path = dir.join(format!("{}.{ext}", kind.program()));
                fs::write(&path, "").unwrap();
                expected.push(Engine { kind, path });
            }
            assert_eq!(find_in(&dirs), expected);
        }
    }

    #[test]
    fn generic_npm_aliases_require_a_matching_package() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let dirs = [dir.to_owned()];
        let shim = dir.join("cmd.cmd");
        fs::write(dir.join("cmd.exe"), "").unwrap();
        for package in ["unrelated", "command-code"] {
            let script = format!(r"node_modules\{package}\cli.js");
            let entry = dir.join(&script);
            fs::create_dir_all(entry.parent().unwrap()).unwrap();
            fs::write(entry, "").unwrap();
            fs::write(&shim, format!(r#""%dp0%\node.exe" "%dp0%\{script}" %*"#)).unwrap();
            if package == "unrelated" {
                assert!(find_in(&dirs).is_empty());
            } else {
                assert_eq!(
                    find_in(&dirs),
                    [Engine {
                        kind: Kind::CommandCode,
                        path: shim.clone(),
                    }]
                );
            }
        }
    }

    #[test]
    fn scans_native_and_npm_commands_without_launching_system_aliases() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("测试 CLI");
        fs::create_dir(&dir).unwrap();
        for name in [
            "codex.exe",
            "codex.cmd",
            "claude.cmd",
            "gemini.bat",
            "cmd.exe",
            "agent.exe",
            "opencode.ps1",
            "pi",
            "minion-code.exe",
            "mcode.cmd",
        ] {
            fs::write(dir.join(name), "").unwrap();
        }
        let found = find_in(std::slice::from_ref(&dir));
        assert_eq!(found.len(), 4, "{found:?}");
        for (kind, program) in [
            (Kind::Codex, "codex.exe"),
            (Kind::Claude, "claude.cmd"),
            (Kind::Gemini, "gemini.bat"),
            (Kind::Minion, "minion-code.exe"),
        ] {
            assert!(found.contains(&Engine {
                kind,
                path: dir.join(program)
            }));
        }
        assert_eq!(Kind::Ante.launch_args(&dir.join("ante.CMD")), &["acp"]);
        assert!(Kind::Ante.launch_args(&dir.join("ante-acp.exe")).is_empty());
    }
}
