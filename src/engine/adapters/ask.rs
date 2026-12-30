//! Read-only, single-turn queries. Keep user text out of argv and avoid implicit state such as
//! the last session across tasks.
use super::Rpc;
use crate::{
    domain::{Job, Kind},
    engine::{instructions::inline, rpc::Interrupt},
};
use anyhow::{Context, Result, ensure};
use std::{process::Command, time::Instant};
use tempfile::TempDir;

pub(super) fn prepare(cmd: &mut Command, kind: Kind, job: Option<&Job>) -> Result<Option<TempDir>> {
    let Some(job) = job else {
        cmd.arg("--version");
        return Ok(None);
    };
    let model = &job.agent.model;
    if !model.is_empty() {
        cmd.arg("--model").arg(model);
    }
    if kind == Kind::Aider {
        // Aider mixes banners, model output, errors, and usage on stdout. Read only the separate
        // response record.
        let dir = super::private_dir()?;
        let request = dir.path().join("request.txt");
        crate::platform::private_file(&request, inline(job).as_bytes())?;
        cmd.arg("--message-file").arg(request);
        cmd.args([
            "--chat-mode",
            "ask",
            "--no-auto-commits",
            "--no-git",
            "--no-pretty",
            "--no-stream",
            "--no-analytics",
            "--no-check-update",
            "--no-show-release-notes",
            "--no-suggest-shell-commands",
            "--no-notifications",
            "--no-restore-chat-history",
        ]);
        for (flag, name) in [
            ("--llm-history-file", "result"),
            ("--chat-history-file", "history"),
            ("--input-history-file", "input"),
        ] {
            cmd.arg(flag).arg(dir.path().join(name));
        }
        return Ok(Some(dir));
    }
    cmd.args(["--print", "--silent", "--readonly"]);
    Ok(None)
}

pub(super) fn probe(rpc: &mut Rpc) -> Result<()> {
    rpc.finish_input();
    let version = rpc.collect_text(Some(Instant::now()))?;
    ensure!(
        version.lines().any(|s| {
            let s = s.trim().to_ascii_lowercase();
            let v = s
                .strip_prefix("aider ")
                .unwrap_or(&s)
                .trim_start_matches('v');
            v.split('.')
                .take(2)
                .filter(|part| part.parse::<u32>().is_ok())
                .count()
                == 2
        }),
        tr!("Could not verify the command-line version.")
    );
    Ok(())
}

pub(super) fn run(rpc: &mut Rpc, job: &Job) -> Result<String> {
    if job.session.is_some() {
        rpc.forget_session();
    }
    rpc.interrupt = Some(Interrupt::Process);
    if job.agent.engine.kind != Kind::Aider {
        rpc.send(inline(job).into())?;
    }
    rpc.finish_input();
    let output = rpc.collect_text(None)?;
    rpc.interrupt = None;
    let answer = if let super::Launch::Files(dir) = &rpc.adapter {
        let raw = std::fs::read_to_string(dir.path().join("result")).unwrap_or_default();
        aider_reply(&raw).context(tr!(
            "No answer returned. Check the model and sign-in in the terminal."
        ))?
    } else {
        output.trim().to_string()
    };
    ensure!(
        !answer.trim().is_empty(),
        tr!("No answer returned. Check the model and sign-in in the terminal.")
    );
    Ok(answer)
}

fn aider_reply(raw: &str) -> Option<String> {
    let (_, last) = raw.rsplit_once("\nLLM RESPONSE ")?;
    let (_, response) = last.split_once('\n')?;
    let lines: Option<Vec<_>> = response
        .lines()
        .map(|s| s.strip_prefix("ASSISTANT "))
        .collect();
    Some(lines?.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::aider_reply;

    #[test]
    fn only_model_output_is_returned() {
        assert_eq!(
            aider_reply("TO LLM now\nUSER secret\nUSER LLM RESPONSE then\nUSER ASSISTANT bad"),
            None
        );
        assert_eq!(aider_reply("TO LLM now\nUSER question\nLLM RESPONSE now\nASSISTANT first\nASSISTANT \nASSISTANT last\n").as_deref(), Some("first\n\nlast"));
        assert_eq!(
            aider_reply("TO LLM t\nLLM RESPONSE t\nASSISTANT good\nUSER other"),
            None
        );
    }
}
