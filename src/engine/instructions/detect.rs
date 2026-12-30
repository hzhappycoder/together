//! Probe the selected entry point with synthetic inputs only. A command
//! exiting successfully, by itself, never means that an option was applied.
use super::{
    Finding, cache, file_flag, kimi_agent,
    process::{Check, Output, Source},
    rejected_option,
};
use crate::{
    domain::{Engine, Kind},
    engine::Cancel,
};
use anyhow::Result;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
};

pub(super) fn check(engine: &Engine, version: &str, cancel: &Cancel) -> Result<Finding> {
    cache::check(engine, version, cancel, || {
        detect(engine, cancel).unwrap_or(Finding::Unknown)
    })
}

fn detect(engine: &Engine, cancel: &Cancel) -> Option<Finding> {
    let check = Check::new(&engine.path, cancel).ok()?;
    if engine.kind == Kind::Codex {
        return codex(&check);
    }
    let file = check.dir.path().join("check.md");
    let content = if engine.kind == Kind::Kimi {
        kimi_agent(&check.marker)
    } else {
        check.marker.clone()
    };
    fs::write(&file, content).ok()?;
    match engine.kind {
        Kind::OpenCode => opencode(&check, &file),
        Kind::Pi | Kind::Omp => {
            let extension = check.dir.path().join("check.mjs");
            fs::write(&extension, include_str!("check-prompt.mjs")).ok()?;
            let mut cmd = check.command()?;
            cmd.arg(file_flag(engine.kind))
                .arg(&file)
                .arg("--extension")
                .arg(extension);
            let output = if engine.kind == Kind::Pi {
                check.run(cmd.args(["--mode", "rpc", "--no-session", "--no-tools"]))?
            } else {
                check.acp(cmd.arg("acp"), None)?
            };
            if output.success
                && let Some(count) = read_result(&check.dir.path().join("count"), 20)
                    .and_then(|s| s.parse::<usize>().ok())
            {
                return Some(if count == 1 {
                    Finding::Prompt
                } else {
                    Finding::Unsupported
                });
            }
            if rejected(engine.kind, &output) {
                return Some(Finding::Unsupported);
            }
            if engine.kind == Kind::Omp {
                file_option(&check, engine.kind, &file)
            } else {
                None
            }
        }
        Kind::Kimi => {
            // Without a provider Kimi can reject both controls at the login
            // gate before looking at the agent file. Port zero has no server.
            let config = check.dir.path().join("home/.kimi-code");
            fs::create_dir(&config).ok()?;
            fs::write(
                config.join("config.toml"),
                r#"default_model = "test"
[providers.local]
type = "openai"
api_key = "test"
base_url = "http://127.0.0.1:0/v1"
[models.test]
provider = "local"
model = "test"
max_context_size = 128000
max_output_size = 2048
"#,
            )
            .ok()?;
            file_option(&check, engine.kind, &file)
        }
        Kind::Claude | Kind::OpenClaude | Kind::MiniMax => file_option(&check, engine.kind, &file),
        _ => None,
    }
}

// Never block on a pipe or read an unbounded file created by a launcher.
pub(in crate::engine) fn read_result(path: &Path, limit: u64) -> Option<String> {
    let mut options = File::options();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(
        &mut options,
        libc::O_NONBLOCK | libc::O_NOFOLLOW,
    );
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(
        &mut options,
        windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT,
    );
    let file = options.read(true).open(path).ok()?;
    let meta = file.metadata().ok()?;
    #[cfg(windows)]
    if std::os::windows::fs::MetadataExt::file_attributes(&meta)
        & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
        != 0
    {
        return None;
    }
    if !meta.is_file() || meta.len() > limit {
        return None;
    }
    let mut text = String::new();
    let n = file.take(limit + 1).read_to_string(&mut text).ok()?;
    (n as u64 <= limit).then_some(text)
}

fn codex(check: &Check) -> Option<Finding> {
    let dir = check.dir.path().join("schema");
    fs::create_dir(&dir).ok()?;
    let output = check.run(
        check
            .command()?
            .args(["app-server", "generate-json-schema", "--out"])
            .arg(&dir),
    )?;
    if !output.success {
        return None;
    }
    let schema = dir.join("v2/ThreadStartParams.json");
    let value: Value = serde_json::from_str(&read_result(&schema, 2_097_152)?).ok()?;
    let properties = value["properties"].as_object()?;
    match properties.get("developerInstructions") {
        Some(field)
            if field["type"] == "string"
                || field["type"]
                    .as_array()
                    .is_some_and(|types| types.iter().any(|t| t == "string")) =>
        {
            Some(Finding::Schema)
        }
        None if properties.contains_key("cwd") && properties.contains_key("model") => {
            Some(Finding::Unsupported)
        }
        _ => None,
    }
}

fn opencode(check: &Check, file: &Path) -> Option<Finding> {
    // The model field is a control. Do not infer that instructions are
    // unsupported when the diagnostic ignored the entire config or changed format.
    let model = format!("together/{}", check.marker);
    let mut cmd = check.command()?;
    let diagnostic = check
        .run(cmd.args(["debug", "config", "--standalone"]).env(
            "OPENCODE_CONFIG_CONTENT",
            json!({"model":model,"instructions":[file]}).to_string(),
        ))
        .filter(|o| o.success)
        .and_then(|o| serde_json::from_str::<Vec<Value>>(&o.stdout).ok())
        .and_then(|sources| {
            if sources.iter().any(|s| {
                s["info"]["instructions"]
                    .as_array()
                    .is_some_and(|a| a.contains(&json!(file)))
            }) {
                Some(Finding::Config)
            } else if sources.iter().any(|s| s["info"]["model"] == model) {
                Some(Finding::Unsupported)
            } else {
                None
            }
        });

    // A URL fetch cannot overrule a diagnostic that discarded the file path.
    if diagnostic == Some(Finding::Unsupported) {
        return diagnostic;
    }
    // No user configuration or actual prompt is sent to this throwaway session.
    // A missing callback is inconclusive (cache, network policy, or no auth).
    if let Ok(mut source) = Source::bind(&check.marker) {
        let mut cmd = check.command()?;
        cmd.arg("acp").env(
            "OPENCODE_CONFIG_CONTENT",
            json!({"instructions":[source.url]}).to_string(),
        );
        check.acp(&mut cmd, Some(&mut source));
        if source.fetched {
            return Some(Finding::Source);
        }
    }
    diagnostic
}

fn rejected(kind: Kind, output: &Output) -> bool {
    !output.success
        && (rejected_option(kind, &output.stderr) || rejected_option(kind, &output.stdout))
}

fn file_option(check: &Check, kind: Kind, file: &Path) -> Option<Finding> {
    let run = |path: &Path| {
        let mut cmd = check.command()?;
        cmd.arg(file_flag(kind)).arg(path);
        if matches!(kind, Kind::Claude | Kind::OpenClaude) {
            check.run(cmd.args([
                "-p",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--no-session-persistence",
                "--strict-mcp-config",
                "--tools",
                "",
            ]))
        } else if kind == Kind::MiniMax {
            // Both mcode and code-acp process the option before initialize.
            // A real session would unnecessarily create a database and need auth.
            check.initialize(cmd.arg("acp"))
        } else {
            check.acp(cmd.arg("acp"), None)
        }
    };
    // An accepting parser might silently ignore a flag. Require a diagnostic
    // specific to the missing file as well as a successful valid control.
    let missing = check.dir.path().join(format!("{}.md", check.marker));
    let bad = run(&missing)?;
    if rejected(kind, &bad) {
        return Some(Finding::Unsupported);
    }
    if bad.success {
        return None;
    }
    let error = format!("{}\n{}", bad.stderr, bad.stdout).to_ascii_lowercase();
    if !error.lines().any(|line| {
        line.contains(&check.marker)
            && [
                "not found",
                "no such file",
                "does not exist",
                "enoent",
                "cannot read",
                "could not read",
                "failed to read",
            ]
            .iter()
            .any(|s| line.contains(s))
    }) {
        return None;
    }
    run(file)?.success.then_some(Finding::File)
}
