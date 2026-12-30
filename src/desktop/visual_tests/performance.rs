//! Repeatable, opt-in model and snapshot timings. No renderer, account, or live CLI is used.
use super::*;
use slint::Model;
use std::{hint::black_box, time::Instant};
use together::{
    domain::{Activity, Agent, Status, Task},
    i18n::Language,
    runtime::Runtime,
    store::{Profile, Store},
};

fn measure(label: &str, mut run: impl FnMut()) {
    run();
    let mut samples = [0.0; 31];
    for ms in &mut samples {
        let start = Instant::now();
        run();
        *ms = start.elapsed().as_secs_f64() * 1000.;
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "{label} median={:.3} p95={:.3} ms",
        samples[15], samples[29]
    );
}

fn history(profile: &Profile, rounds: usize, search: bool) -> Task {
    let mut task = Task::new(1, if search { "工作记录" } else { "测试" });
    for i in 0..rounds {
        let (question, answer) = if search {
            (
                format!("示例 {i} 请说明当前运行情况"),
                "**结果** 示例文本 ".repeat(15),
            )
        } else {
            (
                format!("问题 {i} 说明当前运行情况"),
                "**结果** 示例文本 \n\n- 运行状态 `OK`\n- 测试成功\n\n".repeat(5),
            )
        };
        task.send_user(question).unwrap();
        let ticket = task.schedule(&profile.agents)[0].ticket;
        task.activity(
            1,
            Activity::new("执行测试", "x".repeat(512), Status::Success),
        );
        task.finish(&profile.agents, ticket, Ok(answer));
    }
    task
}

#[test]
#[ignore = "Synthetic model benchmarks. Run in release mode with --nocapture."]
fn long_chat_cost() {
    platform::set_platform(Box::new(Headless)).unwrap();
    let ui = App::new().unwrap();
    let d = ui.global::<Desk>();
    d.set_task(1);
    let profile = Profile {
        agents: vec![Agent {
            id: 1,
            name: "管家".into(),
            ..Default::default()
        }],
        language: Language::Zh,
        ..Default::default()
    };
    profile.language.activate();
    for rounds in [100, 1_000, 3_000] {
        let dir = tempfile::tempdir().unwrap();
        let source = Store::open(dir.path()).unwrap();
        source.profile(&profile).unwrap();
        source.task(&history(&profile, rounds, false)).unwrap();
        drop(source);
        let r = Runtime::open(dir.path()).unwrap();
        let task = r.chat(1).unwrap();
        let size = dir.path().join("tasks/1.json").metadata().unwrap().len();
        println!(
            "rounds={rounds} entries={} bytes={size}",
            task.entries.len()
        );
        // Use a separate target so timing repeated writes never bypasses Runtime's lock.
        let target = tempfile::tempdir().unwrap();
        let store = Store::open(target.path()).unwrap();
        store.profile(&profile).unwrap();
        measure("clone", || {
            black_box(task.clone());
        });
        measure("save", || store.task(task).unwrap());
        measure("load", || {
            black_box(store.load().unwrap());
        });
        let mut read = view::Reading::default();
        let mut timeline = view::Timeline::default();
        view::history(&r, &d);
        view::refresh(&r, &d, &read, true, &mut timeline);
        measure("list", || {
            view::history(&r, &d);
            view::refresh(&r, &d, &read, false, &mut timeline)
        });
        measure("reset", || {
            view::history(&r, &d);
            view::refresh(&r, &d, &read, true, &mut timeline)
        });
        read.navigate(Some(view::View::Member(1)));
        d.set_no_right(false);
        measure("member", || {
            view::history(&r, &d);
            view::refresh(&r, &d, &read, false, &mut timeline)
        });
        d.set_no_right(true);
        measure("member hidden", || {
            view::history(&r, &d);
            view::refresh(&r, &d, &read, false, &mut timeline)
        });
        d.set_no_right(false);
        measure("save+member", || {
            store.task(task).unwrap();
            view::history(&r, &d);
            view::refresh(&r, &d, &read, false, &mut timeline);
        });
        let mut active = task.clone();
        active.send_user("next".into()).unwrap();
        active.schedule(&profile.agents);
        let mut ix = 0;
        measure("200 unique work", || {
            for _ in 0..200 {
                ix += 1;
                let mut action = Activity::new("test", "", Status::Running);
                action.key = ix.to_string();
                active.activity(1, action);
            }
        });
    }

    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    store.profile(&profile).unwrap();
    let mut task = history(&profile, 100, true);
    for id in 1..=100 {
        task.id = id;
        store.task(&task).unwrap();
    }
    measure("load all", || {
        black_box(store.load().unwrap());
    });
    drop(store);
    let r = Runtime::open(dir.path()).unwrap();
    let mut search = view::Search::default();
    for (query, expected) in [("无命中", 0), ("结果", 10_000), ("示例", 20_000)] {
        d.set_query(query.into());
        measure(&format!("search {query}"), || search.run(&r, &d));
        let rows = d.get_search_results();
        println!("first page={}", rows.row_count());
        while rows.row_count() < expected {
            let old = rows.row_count();
            search.more(&r);
            assert!(rows.row_count() > old);
        }
        assert_eq!(rows.row_count(), expected);
    }
}
