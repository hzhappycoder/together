use super::*;
use together::i18n::Language;

fn working() -> (Task, Ticket, Ticket) {
    let (mut task, host) = start();
    call(
        &mut task,
        host,
        json!({"action":"direct","to":2,"text":"check"}),
    );
    let peer = task.schedule(&team())[0].ticket;
    (task, host, peer)
}

fn answers(task: &Task) -> Vec<&str> {
    task.entries
        .iter()
        .filter_map(Entry::chat)
        .filter(|m| m.room == MAIN && m.from == HOST)
        .map(|m| m.text.as_str())
        .collect()
}

fn review(task: &mut Task) -> (Ticket, Value) {
    let jobs = task.schedule(&team());
    assert_eq!(jobs.len(), 1);
    let job = &jobs[0];
    assert_eq!(job.ticket.actor.0, HOST);
    assert!(task.schedule(&team()).is_empty());
    let input = serde_json::from_str::<Value>(&job.input).unwrap();
    assert_eq!(
        input["new_messages"].as_array().unwrap().last().unwrap()["type"],
        "wrap_up_review"
    );
    (job.ticket, input)
}

#[test]
fn one_review_collects_late_reports_without_restarting_the_group() {
    for (lang, hint) in [
        (Language::Zh, "伙伴均已结束"),
        (Language::En, "All teammate turns"),
    ] {
        lang.activate();
        let (mut task, host) = start();
        call(
            &mut task,
            host,
            json!({"action":"create","members":[2,3],"title":"Checks"}),
        );
        call(
            &mut task,
            host,
            json!({"action":"post","room":1,"text":"review"}),
        );
        let peers = task.schedule(&team());
        let (a, b) = (peers[0].ticket, peers[1].ticket);
        call(
            &mut task,
            a,
            json!({"action":"post","room":1,"text":"early report"}),
        );
        let skipped = task.members[&3].pending[0];
        assert!(!task.finish(&team(), host, Ok("premature answer".into())));
        assert!(task.wrapping_up() && task.accepts(a) && task.accepts(b));
        assert_eq!(task.members[&3].delivery(skipped), Some(Delivery::Skipped));
        assert!(answers(&task).is_empty());
        assert!(task.schedule(&team()).is_empty());
        for blocked in [
            json!({"action":"invite","room":1,"members":[4]}),
            json!({"action":"direct","to":3,"text":"more work"}),
            json!({"action":"create","members":[4],"title":"extra"}),
            json!({"action":"dissolve","room":1}),
            json!({"action":"leave","room":1}),
        ] {
            rejected(&mut task, a, blocked);
        }
        assert_eq!(task.rooms.len(), 1);
        let late = call(
            &mut task,
            b,
            json!({"action":"post","room":1,"text":"late correction","mention":[2]}),
        );
        assert_eq!(
            task.members[&2].delivery(late["message"].as_u64().unwrap() as Id),
            Some(Delivery::Skipped)
        );
        assert!(!task.finish(&team(), b, Ok("private notes".into())));
        assert!(task.schedule(&team()).is_empty());
        call(
            &mut task,
            a,
            json!({"action":"direct","to":1,"text":"remaining risk"}),
        );
        assert!(!task.finish(&team(), a, Ok("[SILENT]".into())));
        let (last, input) = review(&mut task);
        assert!(task.reviewing());
        let messages = &input["new_messages"];
        assert_eq!(messages[0]["text"], "early report");
        assert_eq!(messages[1]["text"], "late correction");
        assert_eq!(messages[2]["text"], "remaining risk");
        assert_eq!(messages[3]["unsent_draft"], "premature answer");
        assert!(messages[3]["text"].as_str().unwrap().contains(hint));
        assert!(!input.to_string().contains("private notes"));
        rejected(
            &mut task,
            last,
            json!({"action":"direct","to":2,"text":"start again"}),
        );
        call(&mut task, last, json!({"action":"history","room":0}));
        assert!(task.finish(&team(), last, Ok("one answer".into())));
        assert_eq!(answers(&task), ["one answer"]);
        assert!(!task.wrapping_up() && task.schedule(&team()).is_empty());
        assert!(!task.finish(&team(), host, Ok("duplicate".into())));
        task.send_user("follow up".into()).unwrap();
        let new = task.schedule(&team())[0].ticket;
        call(
            &mut task,
            new,
            json!({"action":"post","room":1,"text":"another request"}),
        );
        let jobs = task.schedule(&team());
        assert_eq!(jobs.len(), 2);
        assert!(
            jobs.iter().all(
                |j| j.input.contains("another request") && !j.input.contains("late correction")
            )
        );
    }
}

#[test]
fn explicit_wrap_up_handles_silence_failures_and_missing_summaries_once() {
    for result in [Ok("[WRAP_UP]".into()), Err("private failure".into())] {
        let (mut task, host, peer) = working();
        assert!(!task.finish(&team(), host, Ok("[WRAP_UP]".into())));
        assert!(task.wrapping_up());
        task.finish(&team(), peer, result.clone());
        let (last, input) = review(&mut task);
        assert_eq!(
            input["new_messages"].as_array().unwrap().len(),
            if result.is_err() { 2 } else { 1 }
        );
        assert!(!input.to_string().contains("private failure"));
        assert!(!task.finish(&team(), last, Ok("[WRAP_UP]".into())));
        assert!(task.schedule(&team()).is_empty() && !task.wrapping_up());
        assert!(!task.members[&HOST].error.is_empty());
        assert!(answers(&task).is_empty());
    }
}

#[test]
fn unseen_reports_force_review_even_after_the_sender_finished() {
    let (mut task, host, peer) = working();
    call(
        &mut task,
        peer,
        json!({"action":"direct","to":1,"text":"new finding"}),
    );
    task.finish(&team(), peer, Ok(String::new()));
    assert!(!task.finish(&team(), host, Ok("stale".into())));
    let (last, input) = review(&mut task);
    assert_eq!(input["new_messages"][0]["text"], "new finding");
    assert!(task.finish(&team(), last, Ok("corrected".into())));
    assert_eq!(answers(&task), ["corrected"]);
}

#[test]
fn urgent_updates_leave_work_running_and_only_the_assistant_controls_delivery() {
    let (mut task, host, peer) = working();
    assert!(task.finish(&team(), host, Ok("[UPDATE]\r\nNeed approval".into())));
    assert_eq!(answers(&task), ["Need approval"]);
    assert!(!task.wrapping_up() && task.accepts(peer));
    call(
        &mut task,
        peer,
        json!({"action":"direct","to":1,"text":"[WRAP_UP]"}),
    );
    task.finish(&team(), peer, Ok("[UPDATE]\nprivate".into()));
    let last = task.schedule(&team())[0].ticket;
    assert!(!task.wrapping_up());
    assert!(task.finish(&team(), last, Ok("literal [UPDATE] and [WRAP_UP]".into())));
    assert_eq!(
        answers(&task),
        ["Need approval", "literal [UPDATE] and [WRAP_UP]"]
    );
}

#[test]
fn follow_up_supersedes_unsent_answer_and_can_reuse_the_same_team() {
    for during_review in [false, true] {
        let (mut task, host, peer) = working();
        task.members.get_mut(&2).unwrap().session = Some("peer-session".into());
        task.finish(&team(), host, Ok("old draft".into()));
        if !during_review {
            task.send_user("change scope".into()).unwrap();
            assert!(task.schedule(&team()).is_empty());
        }
        task.finish(&team(), peer, Ok(String::new()));
        let new = if during_review {
            let (last, _) = review(&mut task);
            task.send_user("change scope".into()).unwrap();
            assert!(!task.finish(&team(), last, Ok("old answer".into())));
            task.schedule(&team()).remove(0)
        } else {
            task.schedule(&team()).remove(0)
        };
        assert!(new.input.contains("change scope") && !task.wrapping_up());
        let input: Value = serde_json::from_str(&new.input).unwrap();
        let note = input["new_messages"].as_array().unwrap().last().unwrap();
        assert_eq!(
            note["unsent_draft"],
            if during_review {
                "old answer"
            } else {
                "old draft"
            }
        );
        assert!(answers(&task).is_empty());
        call(
            &mut task,
            new.ticket,
            json!({"action":"direct","to":2,"text":"follow up"}),
        );
        assert_eq!(
            task.schedule(&team())[0].session.as_deref(),
            Some("peer-session")
        );
    }
}

#[test]
fn stop_or_crash_discards_the_review_and_never_replays_a_draft() {
    for during_review in [false, true] {
        let (mut task, host, peer) = working();
        task.finish(&team(), host, Ok("held".into()));
        let running = if during_review {
            task.finish(&team(), peer, Ok(String::new()));
            review(&mut task).0
        } else {
            peer
        };
        let mut recovered: Task =
            serde_json::from_value(serde_json::to_value(&task).unwrap()).unwrap();
        recovered.recover();
        task.stop();
        assert!(!task.finish(&team(), running, Ok("late".into())));
        for t in [&mut recovered, &mut task] {
            assert!(!t.wrapping_up() && t.schedule(&team()).is_empty());
            assert!(answers(t).is_empty());
            t.send_user("new".into()).unwrap();
            let job = t.schedule(&team()).remove(0);
            assert!(!job.input.contains("held") && !job.input.contains("wrap_up_review"));
        }
    }
}

#[test]
fn group_failure_reaches_review_without_forwarding_private_work() {
    Language::En.activate();
    let (mut t, host) = start();
    call(
        &mut t,
        host,
        json!({"action":"create","members":[2,3],"title":"group"}),
    );
    call(
        &mut t,
        host,
        json!({"action":"post","room":1,"text":"check"}),
    );
    let peers = t.schedule(&team());
    call(
        &mut t,
        peers[0].ticket,
        json!({"action":"direct","to":3,"text":"private note"}),
    );
    t.finish(&team(), host, Ok("[WRAP_UP]".into()));
    t.finish(&team(), peers[1].ticket, Err("private error".into()));
    t.finish(&team(), peers[0].ticket, Ok("[SILENT]".into()));
    let (ticket, input) = review(&mut t);
    assert!(
        input["new_messages"][0]["text"]
            .as_str()
            .unwrap()
            .contains("failed during wrap-up: 1")
    );
    assert!(!input.to_string().contains("private"));
    assert!(!t.finish(&team(), ticket, Err("cannot summarize".into())));
    assert!(!t.wrapping_up() && t.schedule(&team()).is_empty());
    assert!(answers(&t).is_empty());
}
