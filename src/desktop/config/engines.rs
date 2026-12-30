use super::{Choice, Config, Reply};
use crate::desktop::{Desk, model, view};
use anyhow::{Result, ensure};
use together::{
    domain::{Connection, Id},
    engine,
    runtime::Runtime,
    store::executable,
    tr,
};

impl Config {
    pub fn scan(&self, d: &Desk) {
        if d.get_scanning() || d.get_starting() {
            return;
        }
        d.set_scan_programs(engine::scan_programs().join(" · ").into());
        d.set_scanning(true);
        d.set_issue("".into());
        let tx = self.tx.clone();
        let scanner = self.scanner.clone();
        together::i18n::spawn(move || {
            let start = std::time::Instant::now();
            let found = scanner();
            let _ = tx.send(Reply::Scan(found, start.elapsed()));
        });
    }

    pub(super) fn defaults(r: &Runtime) -> Vec<Choice> {
        r.products()
            .iter()
            .map(|p| Choice::automatic(p.preferred().clone()))
            .collect()
    }

    pub(super) fn scanned(&mut self, r: &Runtime, d: &Desk) {
        let mut next = Self::defaults(r);
        let previous = self.selected(d);
        let selected = previous
            .and_then(|old| next.iter().position(|c| c.engine.same_product(old)))
            .or_else(|| (next.len() == 1).then_some(0));
        // Preserve the program that provided the selected model if it is still installed.
        let keep = selected.is_some_and(|i| {
            if let Some(old) = previous
                && r.products()[i].routes().contains(old)
            {
                next[i].engine = old.clone();
                return true;
            }
            false
        });
        self.choices = next;
        d.set_detected_count(self.choices.len() as i32);
        self.sync_engines(d);
        if d.get_setup() {
            d.set_engine_index(selected.map_or(-1, |i| i as i32));
            self.change(r, d, if keep { "refresh" } else { "engine" });
        } else {
            view::cards(r, d);
        }
    }

    pub fn start(&mut self, r: &Runtime, d: &Desk, index: Id) -> Result<()> {
        if d.get_starting() || d.get_scanning() {
            return Ok(());
        }
        ensure!(
            d.get_engine_index() == index as i32,
            tr!("Choose an engine")
        );
        let agent = self.agent(d)?;
        let tx = self.tx.clone();
        let routes = engine::candidates(&agent, r.products());
        ensure!(
            routes.iter().any(|e| executable(&e.path)),
            tr!("This agent is unavailable. Rescan or choose another agent.")
        );
        if d.get_loading() {
            self.loading.renew();
            d.set_loading(false);
            d.set_models_unavailable(true);
        }
        let (_, token) = self.probe.renew();
        d.set_starting(true);
        d.set_issue("".into());
        self.spawn_engine(move || {
            let result = engine::connect(&routes, token);
            let _ = tx.send(Reply::Probe(agent, result));
        });
        Ok(())
    }

    pub(super) fn sync_engines(&self, d: &Desk) {
        let names = self
            .choices
            .iter()
            .map(|c| {
                let e = &c.engine;
                let mut label = e.display();
                if !d.get_setup() && !executable(&e.path) {
                    label = tr!("{} (unavailable)", label);
                }
                if !d.get_setup()
                    && self
                        .choices
                        .iter()
                        .any(|other| other.engine.title() == e.title() && e != &other.engine)
                {
                    label = format!("{} · {}", label, super::routes::path_label(e));
                }
                label.into()
            })
            .collect();
        d.set_engine_brands(model(
            self.choices.iter().map(|c| c.engine.kind.into()).collect(),
        ));
        d.set_methods(model(
            self.choices
                .iter()
                .map(|c| {
                    let e = &c.engine;
                    if !e.kind.has_alternatives() {
                        return Default::default();
                    }
                    if c.connection == Connection::Automatic {
                        tr!("Automatic").into()
                    } else if e.kind.protocol() == together::domain::Protocol::Acp {
                        e.kind.protocol_label().into()
                    } else {
                        tr!("Native").into()
                    }
                })
                .collect(),
        ));
        d.set_engines(model(names));
    }

    pub fn retranslate(&mut self, d: &Desk) {
        self.sync_engines(d);
        if d.get_setup() {
            self.levels(d, true);
        }
        d.set_issue("".into());
    }
}
