use std::{
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};
use together::store::data_dir;

#[test]
fn mcp_stdio_uses_the_requested_language_without_opening_the_desktop_profile() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("未打开的目录");
    for (language, expected) in [("zh", "未知方法"), ("en", "Unknown method")] {
        let mut helper = Command::new(std::path::absolute(env!("CARGO_BIN_EXE_together")).unwrap())
            .args(["--mcp", "unused", language])
            .env("TOGETHER_HOME", &profile)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(
            helper.stdin.take().unwrap(),
            "{}",
            serde_json::json!({
                "jsonrpc":"2.0", "method":"unknown", "id":"语言"
            })
        )
        .unwrap();
        let result = helper.wait_with_output().unwrap();
        assert!(result.status.success());
        let reply: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(reply["id"], "语言");
        assert_eq!(reply["error"]["message"], expected);
        assert!(!profile.exists());
    }
}

#[test]
fn data_root_follows_platform_defaults_and_explicit_override() {
    // Run each case in a fresh process so parallel tests keep their environment.
    if let Some(expected) = std::env::var_os("TOGETHER_TEST_EXPECTED_ROOT") {
        assert_eq!(data_dir().unwrap(), PathBuf::from(expected));
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("测试 Home");
    let local = home.join("Local");
    let xdg = home.join("XDG");
    let custom = home.join("Custom");
    let check = |expected: &std::path::Path, override_root: bool| {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args([
            "--exact",
            "platform::data_root_follows_platform_defaults_and_explicit_override",
        ])
        .env("TOGETHER_TEST_EXPECTED_ROOT", expected)
        .env("HOME", &home)
        .env("LOCALAPPDATA", &local)
        .env("XDG_DATA_HOME", &xdg)
        .env_remove("TOGETHER_HOME");
        if override_root {
            cmd.env("TOGETHER_HOME", &custom);
        }
        let result = cmd.output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stdout)
        );
        assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
    };
    #[cfg(windows)]
    check(&local.join("Together-Rust"), false);
    #[cfg(target_os = "macos")]
    check(
        &home.join("Library/Application Support/Together-Rust"),
        false,
    );
    #[cfg(target_os = "linux")]
    {
        check(&xdg.join("together-rust"), false);
        let legacy = home.join(".local/share/together-rust");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("profile.json"), "{}").unwrap();
        check(&legacy, false);
    }
    check(&custom, true);
}

#[cfg(windows)]
#[test]
fn batch_launchers_in_unicode_directories_receive_probe_arguments() {
    use together::{
        domain::{Engine, Kind},
        engine,
    };

    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("命令 行");
    std::fs::create_dir(&dir).unwrap();
    for extension in ["cmd", "bat"] {
        let path = dir.join(format!("aider.{extension}"));
        std::fs::write(
            &path,
            concat!(
                "@echo off\r\n",
                "if not \"%~1\"==\"--version\" exit /b 2\r\n",
                "if not \"%PYTHONUTF8%\"==\"1\" exit /b 3\r\n",
                "if not \"%PYTHONIOENCODING%\"==\"utf-8\" exit /b 4\r\n",
                "echo aider 1.2.3\r\n",
            ),
        )
        .unwrap();
        engine::probe(
            &Engine {
                kind: Kind::Aider,
                path,
            },
            Default::default(),
        )
        .unwrap();
    }
}
