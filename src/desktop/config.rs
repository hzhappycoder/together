//! Engine discovery, model cache, and unsaved editor state. Each background
//! operation has an independent generation, so stale replies cannot win.
mod editor;
mod engines;
mod models;
mod routes;

use super::Desk;
use anyhow::Result;
use std::{
    collections::BTreeMap,
    sync::{Arc, mpsc},
};
use together::tr;
use together::{
    domain::{Agent, Connection, Engine, Id},
    engine::{self, Cancel, Model},
    runtime::Runtime,
};

enum Reply {
    Scan(Vec<Engine>, std::time::Duration),
    Probe(Agent, Result<Engine>),
    Models(u64, Engine, Engine, Result<Vec<Model>>),
}

#[derive(Clone)]
struct Choice {
    engine: Engine,
    connection: Connection,
}

impl Choice {
    fn automatic(engine: Engine) -> Self {
        Self {
            connection: if engine.kind.has_alternatives() {
                Connection::Automatic
            } else {
                Connection::Fixed
            },
            engine,
        }
    }
}

#[derive(Default)]
struct Operation {
    generation: u64,
    token: Cancel,
}

impl Operation {
    fn renew(&mut self) -> (u64, Cancel) {
        self.token.cancel();
        self.generation += 1;
        self.token = Default::default();
        (self.generation, self.token.clone())
    }
}

pub struct Config {
    tx: mpsc::Sender<Reply>,
    rx: mpsc::Receiver<Reply>,
    choices: Vec<Choice>,
    route_choices: Vec<Option<Choice>>,
    scanner: Arc<dyn Fn() -> Vec<Engine> + Send + Sync>,
    cache: BTreeMap<Engine, Vec<Model>>,
    // Keep these protocol values in sync with the translated labels in Desk.levels. Persist only
    // the values.
    efforts: Vec<String>,
    edit: Id,
    origin: Id,
    probe: Operation,
    loading: Operation,
    workers: Vec<std::thread::JoinHandle<()>>,
}

impl Config {
    pub fn new(scanner: impl Fn() -> Vec<Engine> + Send + Sync + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            choices: vec![],
            route_choices: vec![],
            scanner: Arc::new(scanner),
            cache: BTreeMap::new(),
            efforts: vec![],
            edit: 0,
            origin: 0,
            probe: Default::default(),
            loading: Default::default(),
            workers: Vec::new(),
        }
    }

    fn spawn_engine(&mut self, work: impl FnOnce() + Send + 'static) {
        // Changing the selection cancels old requests without blocking the UI.
        self.workers.retain(|worker| !worker.is_finished());
        self.workers.push(together::i18n::spawn(work));
    }

    pub fn shutdown(&mut self) {
        // A launcher can still be starting when the last window closes. Let
        // every generation finish process-tree cleanup before exiting.
        self.probe.token.cancel();
        self.loading.token.cancel();
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn describe_error(e: anyhow::Error) -> String {
    let text = engine::redact(&format!("{e:#}"));
    let lower = text.to_ascii_lowercase();
    if lower.contains("api key")
        || lower.contains("authentication")
        || lower.contains("auth required")
    {
        tr!(
            "Sign in or set up an API key in your terminal first. {}",
            text
        )
    } else {
        text
    }
}

impl Config {
    pub fn poll(&mut self, r: &mut Runtime, d: &Desk) -> Result<bool> {
        let mut entered = false;
        while let Ok(reply) = self.rx.try_recv() {
            match reply {
                Reply::Scan(engines, elapsed) => {
                    r.update_engines(&engines);
                    self.scanned(r, d);
                    d.set_scan_clock(chrono::Local::now().format("%H:%M:%S").to_string().into());
                    d.set_scan_elapsed(format!("{:.1}", elapsed.as_secs_f64() * 1000.0).into());
                    d.set_scanning(false);
                }
                Reply::Probe(agent, result) => {
                    d.set_starting(false);
                    let engine = match result {
                        Ok(e) => e,
                        Err(_) => {
                            d.set_issue(tr!(
                                "Couldn’t connect to {}. Check that you can use it on this computer, then try again.",
                                agent.engine.title()
                            ).into());
                            continue;
                        }
                    };
                    if !r.profile().agents.is_empty() {
                        continue;
                    }
                    let limited = engine.kind.chat_only();
                    let a = Agent {
                        engine,
                        name: tr!("Assistant").into(),
                        intro: if limited {
                            tr!("I answer questions in this chat.").into()
                        } else {
                            tr!("Tell me what you need. I’ll bring in the right teammates to help you get it done.").into()
                        },
                        ..agent
                    };
                    r.save_agent(a)?;
                    d.set_setup(false);
                    d.set_limited_assistant(limited);
                    d.set_greeting(true);
                    d.set_issue("".into());
                    entered = true;
                }
                Reply::Models(g, requested, e, result) => {
                    if !(d.get_form() || d.get_setup())
                        || g != self.loading.generation
                        || self.selected(d) != Some(&requested)
                    {
                        continue;
                    }
                    d.set_loading(false);
                    if requested != e {
                        if !self.agent(d)?.auto_select() {
                            continue;
                        }
                        self.choices[d.get_engine_index() as usize].engine = e.clone();
                        self.sync_engines(d);
                        self.models(d);
                        self.levels(d, false);
                    }
                    match result {
                        Ok(list) => {
                            if self.cache.get(&e) != Some(&list) {
                                self.cache.insert(e, list);
                                self.models(d);
                                self.levels(d, true);
                            }
                        }
                        Err(_) if d.get_setup() => d.set_models_unavailable(true),
                        Err(e) => d.set_model_hint(
                            tr!("You can use the default · {}", describe_error(e)).into(),
                        ),
                    }
                }
            }
        }
        Ok(entered)
    }
}

#[test]
fn shutdown_joins_replaced_and_active_engine_requests() {
    use std::time::{Duration, Instant};

    let mut config = Config::new(Vec::new);
    let (completed, results) = mpsc::channel();
    for (id, token) in [
        config.loading.renew().1,
        config.loading.renew().1,
        config.probe.renew().1,
    ]
    .into_iter()
    .enumerate()
    {
        let completed = completed.clone();
        config.spawn_engine(move || {
            let start = Instant::now();
            while !token.stopped() {
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(1));
            }
            completed.send(id).unwrap();
        });
    }
    config.shutdown();
    let mut finished: Vec<_> = results.try_iter().collect();
    finished.sort_unstable();
    assert_eq!(finished, [0, 1, 2]);
}
