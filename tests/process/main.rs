mod adapters;
mod context;
mod control;
mod instructions;
mod native;
mod platform;
mod routes;
mod sessions;
mod wrap_up;

use std::{
    thread,
    time::{Duration, Instant},
};
use together::{domain::*, engine, runtime::Runtime};

fn fixture(name: impl AsRef<std::path::Path>) -> std::path::PathBuf {
    std::path::absolute(env!("CARGO_MANIFEST_DIR"))
        .unwrap()
        .join("tests/fixtures")
        .join(name)
}

fn script_path(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    if cfg!(windows) {
        dir.join(format!("{name}.py"))
    } else {
        dir.join(name)
    }
}

fn copy_local_cli(source: &std::path::Path, target: &std::path::Path) {
    std::fs::copy(source, target).unwrap();
    std::fs::copy(fixture("loopback.py"), target.with_file_name("loopback.py")).unwrap();
}

fn setup() -> (tempfile::TempDir, Runtime) {
    let tmp = tempfile::tempdir().unwrap();
    let mut r = Runtime::open(tmp.path()).unwrap();
    for (kind, name) in [(Kind::Codex, "管家"), (Kind::OpenCode, "同伴")] {
        let mut a = Agent {
            name: name.into(),
            engine: Engine {
                kind,
                path: fixture("engine.py"),
            },
            ..Default::default()
        };
        if kind == Kind::Codex {
            a.effort = "low".into()
        }
        r.save_agent(a).unwrap();
    }
    (tmp, r)
}
fn wait(r: &mut Runtime, done: impl Fn(&Runtime) -> bool) {
    let start = Instant::now();
    while !done(r) {
        assert!(start.elapsed() < Duration::from_secs(30), "{:?}", r.chats());
        thread::sleep(Duration::from_millis(10));
        r.pump(0);
    }
    assert_eq!(r.take_error(), "");
    assert!(r.unsaved().is_none());
}
fn answers(t: &Task) -> Vec<&str> {
    t.entries
        .iter()
        .filter_map(Entry::chat)
        .filter(|m| m.from == HOST && m.room == MAIN)
        .map(|m| m.text.as_str())
        .collect()
}
