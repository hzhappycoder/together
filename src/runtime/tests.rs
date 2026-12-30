//! Inject signals at the runtime boundary without starting a CLI.
use super::*;
use crate::domain::*;
use serde_json::{Value, json};
use std::fs;

fn running() -> (tempfile::TempDir, Runtime, Ticket) {
    let dir = tempfile::tempdir().unwrap();
    let mut r = Runtime::open(dir.path()).unwrap();
    r.profile.agents = (1..=2)
        .map(|id| Agent {
            id,
            name: format!("a{id}"),
            ..Default::default()
        })
        .collect();
    r.save_profile().unwrap();
    let mut t = Task::new(1, "test");
    t.send_user("question".into()).unwrap();
    let ticket = t.schedule(&r.profile.agents)[0].ticket;
    r.save_chat(t).unwrap();
    (dir, r, ticket)
}

fn hide_tasks(r: &Runtime) {
    fs::rename(r.root().join("tasks"), r.root().join("hidden")).unwrap();
}
fn restore_tasks(r: &Runtime) {
    fs::rename(r.root().join("hidden"), r.root().join("tasks")).unwrap();
}
fn finish(r: &mut Runtime, ticket: Ticket) {
    r.tx.send((ticket, Signal::Finished(Ok("answer".into()))))
        .unwrap();
    r.pump(0);
}

#[test]
fn failed_final_save_recovers_on_exit_or_before_migration_without_replaying() {
    for migrate in [true, false] {
        let (home, mut r, ticket) = running();
        let other = tempfile::tempdir().unwrap();
        hide_tasks(&r);
        finish(&mut r, ticket);
        assert!(r.unsaved().unwrap().contains("test"));
        assert!(r.shutdown().is_err());
        let target = r.migration_target(other.path()).unwrap();
        assert!(r.begin_migration(target.clone()).is_err());
        assert!(!target.exists());
        restore_tasks(&r);
        if migrate {
            let job = r.begin_migration(target).unwrap();
            r.finish_migration(job).unwrap();
        }
        r.shutdown().unwrap();
        assert!(r.unsaved().is_none() && r.workers.is_empty());
        drop(r);
        let r = Runtime::open(home.path()).unwrap();
        let task = r.chat(1).unwrap();
        assert_eq!(task.last_main_message().unwrap().1.text, "answer");
        assert_eq!(task.state, State::Open);
        assert!(task.unread);
        assert_eq!(task.sequence, 1);
    }
}

#[test]
fn failed_send_keeps_original_and_deleted_dirty_chat_stays_deleted() {
    let (_home, mut r, ticket) = running();
    hide_tasks(&r);
    assert!(r.send(1, "not delivered".into()).is_err());
    assert!(r.send(0, "not delivered".into()).is_err());
    assert_eq!(r.chats().len(), 1);
    assert_eq!(
        r.chat(1).unwrap().last_main_message().unwrap().1.text,
        "question"
    );
    finish(&mut r, ticket);
    restore_tasks(&r);
    r.delete_chat(1).unwrap();
    r.retry_saves().unwrap();
    assert!(r.unsaved().is_none());
    assert!(!r.root().join("tasks/1.json").exists());
}

fn tool(r: &Runtime, ticket: Ticket, request: Value) -> mpsc::Receiver<Result<Value, String>> {
    let (tx, rx) = mpsc::channel();
    r.tx.send((ticket, Signal::Tool(request, tx))).unwrap();
    rx
}

#[test]
fn reads_skip_disk_and_failed_tool_writes_have_no_delivery_or_success_receipt() {
    let (_home, mut r, ticket) = running();
    hide_tasks(&r);
    for name in ["discover", "history"] {
        let rx = tool(&r, ticket, json!({"action":name}));
        assert!(r.pump(1).is_empty());
        assert!(rx.recv().unwrap().is_ok());
        assert!(r.unsaved().is_none() && r.take_error().is_empty());
    }
    let rx = tool(
        &r,
        ticket,
        json!({"action":"direct","to":2,"text":"discard"}),
    );
    let read = tool(&r, ticket, json!({"action":"history"}));
    r.pump(1);
    assert!(rx.recv().unwrap().is_err());
    assert!(read.recv().unwrap().is_err());
    assert!(r.chat(1).unwrap().rooms.is_empty() && r.workers.is_empty());
    assert!(r.unsaved().is_some());
    assert!(matches!(&r.chat(1).unwrap().entries.last().unwrap().body,
        Body::Work { action, .. } if action.status == Status::Failed));
    restore_tasks(&r);
    r.retry_saves().unwrap();
    assert!(r.unsaved().is_none());
    let saved: Task =
        serde_json::from_slice(&fs::read(r.root().join("tasks/1.json")).unwrap()).unwrap();
    assert!(saved.rooms.is_empty());
    assert!(matches!(&saved.entries.last().unwrap().body,
        Body::Work{action,..} if action.status == Status::Failed));
    assert!(r.chat(1).unwrap().rooms.is_empty() && r.workers.is_empty());
    let rx = tool(
        &r,
        ticket,
        json!({"action":"create","title":"ok","members":[2]}),
    );
    r.pump(1);
    assert_eq!(rx.recv().unwrap().unwrap()["room"], 1);
    let saved: Task =
        serde_json::from_slice(&fs::read(r.root().join("tasks/1.json")).unwrap()).unwrap();
    assert_eq!(saved.rooms[0].title, "ok");
    finish(&mut r, ticket);
}

#[test]
fn approval_requires_saved_intent_and_retry_saving_never_resends_a_decision() {
    for allow in [true, false] {
        let (_home, mut r, ticket) = running();
        let (reply, rx) = mpsc::channel();
        r.tx.send((
            ticket,
            Signal::Approval {
                title: "test".into(),
                detail: "details".into(),
                reply,
            },
        ))
        .unwrap();
        r.pump(1);
        let id = r.approval(1).unwrap().id;
        hide_tasks(&r);
        if allow {
            assert!(r.decide(1, id, true).is_err());
            assert!(rx.try_recv().is_err());
            assert!(r.approval(1).is_some());
            restore_tasks(&r);
        }
        r.decide(1, id, allow).unwrap();
        assert_eq!(rx.recv().unwrap(), allow);
        assert!(r.approval(1).is_none());
        if !allow {
            assert!(r.unsaved().is_some());
            assert!(!r.take_error().is_empty());
            restore_tasks(&r);
        }
        r.retry_saves().unwrap();
        assert!(r.unsaved().is_none() && r.decide(1, id, allow).is_err());
        assert!(rx.recv().is_err());
        finish(&mut r, ticket);
    }
}

#[test]
fn shutdown_drains_a_full_channel_before_joining_workers() {
    let (_home, mut r, ticket) = running();
    for _ in 0..SIGNAL_CAPACITY {
        r.tx.try_send((
            ticket,
            Signal::Work(Activity::new("queued", "", Status::Info)),
        ))
        .unwrap();
    }
    assert!(matches!(
        r.tx.try_send((ticket, Signal::Unconfirmed)),
        Err(mpsc::TrySendError::Full(_))
    ));
    let cancel = Cancel::default();
    let link = Link::new(ticket, r.root().to_owned(), r.tx.clone(), cancel.clone());
    let worker = crate::i18n::spawn(move || {
        link.emit(Signal::Unconfirmed);
        link.emit(Signal::Finished(Err("canceled".into())));
    });
    r.workers.insert(ticket, (cancel, worker));
    r.shutdown().unwrap();
    let t = r.chat(1).unwrap();
    assert_eq!(t.active(), 0);
    assert_eq!(t.state, State::Unconfirmed);
    assert!(r.unsaved().is_none() && r.workers.is_empty());
    assert!(r.rx.try_recv().is_err());
}

#[test]
fn close_between_frames_keeps_completed_reply_and_does_not_start_queued_input() {
    let (home, mut r, ticket) = running();
    r.send(1, "queued".into()).unwrap();
    r.tx.send((ticket, Signal::Finished(Ok("completed".into()))))
        .unwrap();
    r.shutdown().unwrap();
    drop(r);

    let r = Runtime::open(home.path()).unwrap();
    let t = r.chat(1).unwrap();
    assert_eq!(t.last_main_message().unwrap().1.text, "completed");
    assert_eq!(t.sequence, 1);
    assert_eq!(t.state, State::Stopped);
    assert!(t.members[&HOST].pending.is_empty());
    assert_eq!(t.members[&HOST].skipped.len(), 1);
}

#[test]
fn sending_commits_once_and_successful_queries_do_not_replace_the_snapshot() {
    let (_home, mut r, ticket) = running();
    let before = r.store.writes.attempts.get();
    let read = tool(&r, ticket, json!({"action":"history"}));
    let discover = tool(&r, ticket, json!({"action":"discover"}));
    assert!(r.pump(1).is_empty());
    assert!(read.recv().unwrap().is_ok() && discover.recv().unwrap().is_ok());
    assert_eq!(r.store.writes.attempts.get(), before);
    // The empty test engine will fail asynchronously. Its terminal event is
    // deliberately left in the channel until after inspecting the pre-launch write.
    let id = r.send(0, "new chat".into()).unwrap();
    assert_eq!(r.store.writes.attempts.get(), before + 1);
    let on_disk: Task =
        serde_json::from_slice(&fs::read(r.root().join(format!("tasks/{id}.json"))).unwrap())
            .unwrap();
    assert_eq!(on_disk.active(), 1);
    assert_eq!(on_disk.last_main_message().unwrap().1.text, "new chat");
    assert!(r.workers.keys().any(|ticket| ticket.task == TaskId(id)));
    finish(&mut r, ticket);
}

#[test]
fn failed_outcome_write_keeps_sent_approval_single_use() {
    let (_home, mut r, ticket) = running();
    let (reply, rx) = mpsc::channel();
    r.tx.send((
        ticket,
        Signal::Approval {
            title: "one".into(),
            detail: "two".into(),
            reply,
        },
    ))
    .unwrap();
    r.pump(1);
    let request = r.approval(1).unwrap().id;
    r.store
        .writes
        .fail_at
        .set(r.store.writes.attempts.get() + 2);
    r.decide(1, request, true).unwrap();
    assert!(rx.recv().unwrap());
    assert!(r.approval(1).is_none() && r.unsaved().is_some());
    assert!(!r.take_error().is_empty());
    let snapshot = || -> Task {
        serde_json::from_slice(&fs::read(_home.path().join("tasks/1.json")).unwrap()).unwrap()
    };
    assert!(
        matches!(&snapshot().entries.last().unwrap().body, Body::Work{action,..} if action.status == Status::Running)
    );
    r.retry_saves().unwrap();
    assert!(r.unsaved().is_none() && r.decide(1, request, true).is_err());
    assert!(
        matches!(&snapshot().entries.last().unwrap().body, Body::Work{action,..} if action.status == Status::Info)
    );
    assert!(rx.recv().is_err());
    finish(&mut r, ticket);
}

#[test]
#[ignore = "Measures a synthetic burst at the desktop polling interval."]
fn queue_burst_cost() {
    use std::{
        collections::VecDeque,
        time::{Duration, Instant},
    };
    let (_home, mut r, ticket) = running();
    let mut enqueued = VecDeque::new();
    let mut payload = 0;
    // One producer fills the queue before the first tick. Each key is unique
    // so work-only batches expose exactly the number of consumed events.
    for i in 0..SIGNAL_CAPACITY {
        let mut action = Activity::new("progress", "x".repeat(512), Status::Running);
        action.key = i.to_string();
        payload += action.key.len() + action.title.len() + action.detail.len();
        enqueued.push_back(Instant::now());
        r.tx.try_send((ticket, Signal::Work(action))).unwrap();
    }
    println!("task=1 queued={} payload_bytes={payload}", enqueued.len());
    let writes = r.store.writes.attempts.get();
    let mut deadline = Instant::now();
    while let Some(&oldest) = enqueued.front() {
        deadline += Duration::from_millis(40);
        thread::sleep(deadline.saturating_duration_since(Instant::now()));
        let start = Instant::now();
        let changed = r.pump(1);
        let elapsed = start.elapsed();
        let consumed = changed.work_only(1).unwrap().len();
        assert!(consumed > 0);
        enqueued.drain(..consumed);
        println!(
            "oldest_ms={:.2} pump_ms={:.2} consumed={consumed} remaining={}",
            (start - oldest).as_secs_f64() * 1000.,
            elapsed.as_secs_f64() * 1000.,
            enqueued.len()
        );
    }
    assert_eq!(
        r.store.writes.attempts.get() - writes,
        SIGNAL_CAPACITY.div_ceil(200)
    );
    finish(&mut r, ticket);
}

#[test]
fn progress_reports_only_changed_rows_and_ignores_late_work_after_stop() {
    let (_home, mut r, ticket) = running();
    let writes = r.store.writes.attempts.get();
    let before = r.chat(1).unwrap().entries.len();
    for (status, text) in [(Status::Running, "details"), (Status::Success, "")] {
        let mut action = Activity::new("same tool", text, status);
        action.key = "shared".into();
        r.tx.send((ticket, Signal::Work(action))).unwrap();
    }
    let changed = r.pump(1);
    assert!(!changed.history);
    let rows = changed.work_only(1).unwrap();
    assert_eq!(rows.iter().copied().collect::<Vec<_>>(), [before + 1]);
    let entry = r.chat(1).unwrap().entries.last().unwrap();
    assert!(matches!(&entry.body, Body::Work{action,..}
        if action.detail == "details" && action.status == Status::Success));
    assert_eq!(r.store.writes.attempts.get(), writes + 1);

    r.stop(1);
    let writes = r.store.writes.attempts.get();
    let stale = tool(
        &r,
        ticket,
        json!({"action":"direct","to":2,"text":"too late"}),
    );
    r.tx.send((
        ticket,
        Signal::Work(Activity::new("late", "", Status::Info)),
    ))
    .unwrap();
    assert!(r.pump(1).is_empty());
    assert!(stale.recv().unwrap().is_err());
    assert_eq!(r.store.writes.attempts.get(), writes);
    finish(&mut r, ticket);
    let t = r.chat(1).unwrap();
    assert!(t.rooms.is_empty() && !t.unread);
    assert_eq!(t.last_main_message().unwrap().1.text, "question");
}

#[test]
fn retry_of_multiple_dirty_chats_clears_only_the_successfully_saved_ones() {
    let (_home, mut r, first) = running();
    let mut second = Task::new(2, "second");
    second.send_user("question".into()).unwrap();
    let ticket = second.schedule(&r.profile.agents)[0].ticket;
    r.save_chat(second).unwrap();
    hide_tasks(&r);
    finish(&mut r, first);
    finish(&mut r, ticket);
    let names = r.unsaved().unwrap();
    assert!(names.contains("test") && names.contains("second"));
    restore_tasks(&r);
    r.store
        .writes
        .fail_at
        .set(r.store.writes.attempts.get() + 1);
    assert!(r.retry_saves().is_err());
    let names = r.unsaved().unwrap();
    assert!(names.contains("test") && !names.contains("second"));
    let attempts = r.store.writes.attempts.get();
    r.retry_saves().unwrap();
    assert_eq!(r.store.writes.attempts.get(), attempts + 1);
    assert!(r.unsaved().is_none());
}

#[test]
fn phase_only_updates_do_not_write_snapshots_or_survive_their_turn() {
    let (_home, mut r, ticket) = running();
    let writes = r.store.writes.attempts.get();
    let initial = serde_json::to_value(r.chat(1).unwrap()).unwrap();
    r.tx.send((ticket, Signal::Phase(TurnPhase::Thinking)))
        .unwrap();
    let changed = r.pump(1);
    assert!(changed.work_only(1).unwrap().is_empty());
    assert!(!changed.history);
    assert_eq!(r.chat(1).unwrap().members[&HOST].phase, TurnPhase::Thinking);
    assert_eq!(serde_json::to_value(r.chat(1).unwrap()).unwrap(), initial);
    assert_eq!(r.store.writes.attempts.get(), writes);
    r.stop(1);
    r.tx.send((ticket, Signal::Phase(TurnPhase::Writing)))
        .unwrap();
    assert!(r.pump(1).is_empty());
    finish(&mut r, ticket);
    r.tx.send((ticket, Signal::Phase(TurnPhase::Thinking)))
        .unwrap();
    assert!(r.pump(1).is_empty());
    assert_eq!(r.chat(1).unwrap().members[&HOST].phase, TurnPhase::Working);
}

#[test]
fn public_work_notes_are_redacted_saved_and_never_delivered_as_messages() {
    let (home, mut r, ticket) = running();
    let initial = r.chat(1).unwrap().entries.len();
    let report = tool(
        &r,
        ticket,
        json!({"action":"progress","text":"Checked logs. token=PRIVATE"}),
    );
    r.pump(1);
    assert_eq!(report.recv().unwrap().unwrap()["entry"], initial + 1);
    let t = r.chat(1).unwrap();
    assert_eq!(t.entries.len(), initial + 1);
    assert_eq!(t.active(), 1);
    assert!(t.rooms.is_empty() && !t.unread && t.members.len() == 1 && r.workers.is_empty());
    let saved: Task =
        serde_json::from_slice(&fs::read(home.path().join("tasks/1.json")).unwrap()).unwrap();
    assert!(matches!(&saved.entries.last().unwrap().body,
        Body::Work {agent: HOST,action} if action.kind == ActivityKind::Progress
            && action.detail == format!("Checked logs. token={}",tr!("[redacted]"))));
    let invalid = tool(&r, ticket, json!({"action":"progress","text":"  "}));
    r.pump(1);
    assert!(invalid.recv().unwrap().is_err());
    finish(&mut r, ticket);
    let late = tool(&r, ticket, json!({"action":"progress","text":"too late"}));
    assert!(r.pump(1).is_empty());
    assert!(late.recv().unwrap().is_err());
}
