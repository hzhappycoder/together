//! Select one instruction channel before submitting a turn. The user message is never
//! mixed into launch configuration or sent while negotiating a session.
mod cache;
mod detect;
mod process;

pub(super) use detect::read_result;

use super::{Cancel, Link, Signal, collaboration::instructions, rpc::Rpc};
use crate::domain::{InstructionMode as Mode, Job, Kind};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{borrow::Cow, env, path::Path, process::Command};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Finding {
    Schema,
    Config,
    Source,
    Prompt,
    CurrentPrompt,
    PromptMismatch,
    File,
    Unsupported,
    Unknown,
    ConfigConflict,
}

impl Finding {
    fn description(self) -> &'static str {
        match self {
            Self::Schema => tr!("The installed Codex schema includes developer instructions."),
            Self::Config => tr!("The engine recognized the test file in its configuration."),
            Self::Source => {
                tr!("The engine fetched a local test instruction during session setup.")
            }
            Self::Prompt => {
                tr!("The test instruction appeared once in the engine's system prompt.")
            }
            Self::CurrentPrompt => {
                tr!("Pi found the work instructions once in this session's system prompt.")
            }
            Self::PromptMismatch => {
                tr!(
                    "Pi found zero or multiple copies of the work instructions in this session's system prompt."
                )
            }
            Self::File => tr!("The engine accepted the test file and rejected a missing file."),
            Self::Unsupported => tr!("The engine did not support this instruction option."),
            Self::Unknown => {
                tr!("The check was inconclusive. Together used its compatibility rules.")
            }
            Self::ConfigConflict => {
                tr!("Together could not safely merge the existing OpenCode configuration.")
            }
        }
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct Choice {
    pub mode: Mode,
    pub finding: Option<Finding>,
}

impl Choice {
    fn direct(mode: Mode) -> Self {
        Self {
            mode,
            finding: None,
        }
    }

    fn checked(
        job: &Job,
        version: &str,
        cancel: &Cancel,
        preferred: Mode,
        fallback: Mode,
    ) -> Result<Self> {
        let finding = detect::check(&job.agent.engine, version, cancel)?;
        let mode = match finding {
            Finding::Unknown => fallback,
            Finding::Unsupported | Finding::ConfigConflict => Mode::Inline,
            _ => preferred,
        };
        Ok(Self {
            mode,
            finding: Some(finding),
        })
    }
}

pub(super) fn native(job: &Job, cancel: &Cancel) -> Result<Choice> {
    match job.agent.engine.kind {
        // Both kinds of thread must keep the channel chosen when created.
        Kind::Codex if job.session.is_some() && job.previous_instructions == Some(Mode::Inline) => {
            Ok(Choice::default())
        }
        Kind::Codex => Ok(Choice::direct(Mode::Developer)),
        Kind::Claude | Kind::OpenClaude
            if job.session.is_some() && job.previous_instructions != Some(Mode::AppendFile) =>
        {
            Ok(Choice::default())
        }
        Kind::Claude | Kind::OpenClaude | Kind::Pi => {
            Choice::checked(job, "", cancel, Mode::AppendFile, Mode::AppendFile)
        }
        _ => Ok(Choice::default()),
    }
}

fn version(info: &Value) -> Option<[u32; 3]> {
    let raw = info["version"].as_str()?;
    let mut parts = raw.strip_prefix('v').unwrap_or(raw).split('.');
    let mut numbers = [0; 3];
    for n in &mut numbers {
        let part = parts.next()?;
        if !part.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        *n = part.parse().ok()?;
    }
    parts.next().is_none().then_some(numbers)
}

// Only reached when standard ACP append is unavailable or explicitly rejected.
// Release ranges are fallback rules for an inconclusive isolated check.
pub(super) fn vendor(job: &Job, info: &Value, cancel: &Cancel) -> Result<Choice> {
    let v = version(info);
    let (preferred, compatible) = match job.agent.engine.kind {
        Kind::OpenCode
            if info["name"]
                .as_str()
                .is_none_or(|name| name.eq_ignore_ascii_case("opencode")) =>
        {
            (
                Mode::OpenCode,
                info["name"].is_string() && v.is_some_and(|v| v[0] == 2 && v >= [2, 3, 2]),
            )
        }
        Kind::MiniMax => (
            Mode::AppendFile,
            v.is_some_and(|v| v[0] == 0 && v >= [0, 6, 3]),
        ),
        Kind::Omp => (
            Mode::AppendFile,
            v.is_some_and(|v| v[0] == 19 && v >= [19, 8, 14]),
        ),
        Kind::Kimi
            if job.session.is_none()
                && !job.agent.instruction.contains("${base_prompt}")
                && !job.agent.name.contains("${base_prompt}") =>
        {
            // 2.11.0 accepts the global option but its ACP server ignores it.
            // Use the file only when this entry point actually checks the path.
            (Mode::KimiAgent, false)
        }
        Kind::Goose => return Ok(Choice::direct(Mode::Goose)),
        _ => return Ok(Choice::default()),
    };
    let fallback = if compatible { preferred } else { Mode::Inline };
    Choice::checked(
        job,
        info["version"].as_str().unwrap_or_default(),
        cancel,
        preferred,
        fallback,
    )
}

// OpenCode tracks file paths in its session. A random new name on each load
// produces a redundant <system-update> in the user history. The store lock and
// scheduler give one worker exclusive ownership of each (task, actor) pair.
pub(super) fn private_dir(mode: Mode, link: Option<&Link>) -> Result<tempfile::TempDir> {
    let Some(link) = link.filter(|_| mode == Mode::OpenCode) else {
        return super::adapters::private_dir();
    };
    let ticket = link.ticket;
    let mut index = 0;
    loop {
        let name = format!(".instructions-{}-{}-{index}", ticket.task.0, ticket.actor.0);
        match crate::platform::private_dir(&link.data_dir, Some(&name)) {
            // Leave any pre-existing path alone, even after an unclean shutdown.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => index += 1,
            result => return Ok(result?),
        }
    }
}

pub(super) fn inline(job: &Job) -> String {
    format!("{}\n\n{}", instructions(job), job.input)
}

fn file_flag(kind: Kind) -> &'static str {
    match kind {
        Kind::Kimi => "--agent-file",
        Kind::Pi | Kind::Omp => "--append-system-prompt",
        _ => "--append-system-prompt-file",
    }
}

pub(super) fn rejected_option(kind: Kind, text: &str) -> bool {
    let message = text.to_ascii_lowercase();
    message.lines().any(|line| {
        [
            "unknown option",
            "unknown argument",
            "unexpected argument",
            "unrecognized option",
            "unrecognized argument",
            "no such option",
        ]
        .iter()
        .any(|reason| {
            line.split_once(reason).is_some_and(|(_, rest)| {
                rest.split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
                    .find(|word| word.starts_with("--"))
                    == Some(file_flag(kind))
            })
        })
    })
}

// An invalid-params error may include the complete request in its data.
// A field appearing there does not establish that the server rejected it.
pub(super) fn rejected_field(error: &Value, names: &[&str]) -> bool {
    if error["code"] != -32602 {
        return false;
    }
    let data = &error["data"];
    let diagnostic = [
        &error["message"],
        data,
        &data["message"],
        &data["reason"],
        &data["field"],
    ]
    .into_iter()
    .filter_map(Value::as_str)
    .collect::<Vec<_>>()
    .join(" ")
    .to_ascii_lowercase();
    names.iter().any(|name| diagnostic.contains(name))
        && [
            "unknown",
            "unsupported",
            "not support",
            "unexpected",
            "unrecognized",
            "not allowed",
            "no such",
            "extra field",
            "additional propert",
        ]
        .iter()
        .any(|s| diagnostic.contains(s))
}

fn kimi_agent(text: &str) -> String {
    let description = json!(tr!("Follow this agent's work instructions in Together."));
    format!("---\nname: together\ndescription: {description}\n---\n\n${{base_prompt}}\n\n{text}")
}

fn opencode_config(existing: Option<&str>, path: &Path) -> Option<String> {
    let mut config = match existing.filter(|s| !s.trim().is_empty()) {
        Some(raw) => serde_json::from_str::<Value>(raw).ok()?,
        None => json!({}),
    };
    let files = config
        .as_object_mut()?
        .entry("instructions")
        .or_insert_with(|| json!([]))
        .as_array_mut()?;
    files.push(Value::String(path.to_str()?.to_owned()));
    Some(config.to_string())
}

pub(super) fn prepare(cmd: &mut Command, job: &Job, mode: Mode, dir: &Path) -> Result<bool> {
    let file = dir.join("together.md");
    let mut text = instructions(job);
    match mode {
        Mode::OpenCode => {
            let existing = match env::var("OPENCODE_CONFIG_CONTENT") {
                Ok(s) => Some(s),
                Err(env::VarError::NotPresent) => None,
                Err(env::VarError::NotUnicode(_)) => return Ok(false),
            };
            let Some(config) = opencode_config(existing.as_deref(), &file) else {
                // Never replace a user configuration we cannot parse (e.g. JSONC).
                return Ok(false);
            };
            cmd.env("OPENCODE_CONFIG_CONTENT", config);
        }
        Mode::AppendFile | Mode::KimiAgent => {
            if mode == Mode::KimiAgent {
                text = kimi_agent(&text);
            }
            cmd.arg(file_flag(job.agent.engine.kind)).arg(&file);
        }
        _ => return Ok(false),
    }
    crate::platform::private_file(&file, text.as_bytes())
        .context(tr!("Could not write the private instructions file."))?;
    Ok(true)
}

impl Rpc {
    pub fn check_codex(&mut self, job: &Job, version: &str) -> Result<()> {
        self.instructions =
            Choice::checked(job, version, &self.cancel, Mode::Developer, Mode::Developer)?;
        Ok(())
    }

    pub fn rejected_instructions(&mut self, job: &Job) {
        if self.instructions.finding.is_some() {
            cache::invalidate(&job.agent.engine);
        }
        self.instructions = Choice {
            mode: Mode::Inline,
            finding: Some(Finding::Unsupported),
        };
    }

    pub fn record_instructions(&self, job: &Job) {
        let mode = self.instructions.mode;
        if let Some(link) = &self.link
            && job.previous_instructions != Some(mode)
        {
            let detail = match mode {
                Mode::Developer => tr!("Sent separately as Codex developer instructions."),
                Mode::Acp => tr!("Appended to the session using ACP systemPrompt."),
                Mode::OpenCode => tr!("Appended through a private OpenCode instructions file."),
                Mode::AppendFile => tr!("Appended through the engine's system prompt file option."),
                Mode::KimiAgent | Mode::UnverifiedKimiAgent => {
                    tr!("Added to the default prompt through a private Kimi agent file.")
                }
                Mode::Goose => tr!("Appended through the Goose session API."),
                Mode::Inline => tr!("Included at the start of the message for compatibility."),
            };
            link.emit(Signal::Instructions(mode));
            let detail = match self.instructions.finding {
                Some(finding) => format!("{detail}\n{}", finding.description()),
                None => detail.into(),
            };
            link.run_info(tr!("Work instructions"), detail);
        }
    }

    pub fn turn_input<'a>(&self, job: &'a Job) -> Cow<'a, str> {
        self.record_instructions(job);
        if self.instructions.mode == Mode::Inline {
            Cow::Owned(inline(job))
        } else {
            Cow::Borrowed(&job.input)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opencode_preserves_user_config_or_declines_to_modify_it() {
        let path = Path::new("/private dir/指令.md");
        let raw = r#"{"instructions":["existing.md"],"agent":{"build":{"temperature":0.2}}}"#;
        let merged: Value =
            serde_json::from_str(&opencode_config(Some(raw), path).unwrap()).unwrap();
        assert_eq!(merged["instructions"], json!(["existing.md", path]));
        assert_eq!(merged["agent"]["build"]["temperature"], 0.2);
        for invalid in [
            r#"{"instructions":"custom.md"}"#,
            "// JSONC\n{}",
            "null",
            "[]",
        ] {
            assert!(opencode_config(Some(invalid), path).is_none());
        }
    }
}
