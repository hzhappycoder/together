mod collaboration;
mod context;
mod migration;
mod persistence;
mod routes;
mod search;
mod turns;
mod wrap_up;

use serde_json::{Value, json};
use together::{
    domain::*,
    store::{Profile, Store},
};
fn team() -> Vec<Agent> {
    (1..=6)
        .map(|id| Agent {
            id,
            name: format!("成员{id}"),
            intro: "可公开".into(),
            instruction: "不可公开".into(),
            revision: 1,
            ..Default::default()
        })
        .collect()
}
fn start() -> (Task, Ticket) {
    let mut t = Task::new(3, "话题");
    t.send_user("用户原话".into()).unwrap();
    let j = t.schedule(&team()).remove(0);
    (t, j.ticket)
}
fn call(t: &mut Task, who: Ticket, v: Value) -> Value {
    t.handle(&team(), who, serde_json::from_value(v).unwrap())
        .unwrap()
}
fn rejected(t: &mut Task, who: Ticket, v: Value) {
    assert!(
        t.handle(&team(), who, serde_json::from_value(v).unwrap())
            .is_err()
    );
}
