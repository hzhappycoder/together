//! Connection choices for the agent editor, based on local discovery.
use super::{Choice, Config};
use crate::desktop::{Desk, RouteOption, model};
use anyhow::{Context, Result, ensure};
use std::path::Path;
use together::{
    domain::{Connection, Engine, Id, Protocol},
    runtime::Runtime,
    store::executable,
    tr,
};

pub(super) fn path_label(engine: &Engine) -> String {
    if let Some(home) = std::env::home_dir()
        && Path::new(&home).is_absolute()
        && let Ok(relative) = engine.path.strip_prefix(home)
    {
        return format!("~{}{}", std::path::MAIN_SEPARATOR, relative.display());
    }
    engine.path.display().to_string()
}

impl Config {
    pub fn routes(&mut self, r: &Runtime, d: &Desk, index: Id) -> Result<()> {
        if d.get_scanning() || d.get_starting() {
            return Ok(());
        }
        let current = self.choices.get(index).context(tr!("Choose an engine"))?;
        let kind = current.engine.kind.product();
        ensure!(kind.has_alternatives(), tr!("Choose an engine"));
        let available = r
            .products()
            .iter()
            .find(|p| p.matches(&current.engine))
            .map_or(&[][..], |p| p.routes());
        let pinned = current.connection == Connection::Automatic
            && (!d.get_model().is_empty() || d.get_level() > 0);
        let preferred = if pinned {
            executable(&current.engine.path).then_some(&current.engine)
        } else {
            available
                .iter()
                .find(|e| executable(&e.path))
                .or_else(|| executable(&current.engine.path).then_some(&current.engine))
        };
        let detail = match preferred {
            Some(e) if pinned => tr!("Using {} for this model", e.kind.protocol_label()),
            Some(e) => tr!("Try {} first", e.kind.protocol_label()),
            None => tr!("This agent is unavailable. Rescan or choose another agent.").to_owned(),
        };
        let mut items = vec![RouteOption {
            title: tr!("Automatic (recommended)").into(),
            detail: detail.into(),
            found: preferred.is_some(),
            limited: preferred.is_some_and(|e| e.kind.chat_only()),
            changes_program: preferred.is_some_and(|e| *e != current.engine),
        }];
        self.route_choices.clear();
        self.route_choices
            .push(preferred.cloned().map(Choice::automatic));
        let mut selected = 0;
        // Keep the saved executable visible even if it moved or the scan missed it.
        let saved = (!available.contains(&current.engine)).then_some(&current.engine);
        for engine in available.iter().chain(saved) {
            if current.connection == Connection::Fixed && engine == &current.engine {
                selected = items.len() as i32;
            }
            let title = if engine.kind.protocol() == Protocol::Acp {
                tr!("ACP adapter").to_owned()
            } else {
                tr!("Native · {}", engine.kind.protocol_label())
            };
            let found = executable(&engine.path);
            let path = path_label(engine);
            items.push(RouteOption {
                title: title.into(),
                detail: if found {
                    path
                } else {
                    tr!("Not found · {}", path)
                }
                .into(),
                found,
                limited: engine.kind.chat_only(),
                changes_program: engine != &current.engine,
            });
            self.route_choices.push(Some(Choice {
                engine: engine.clone(),
                connection: Connection::Fixed,
            }));
        }
        d.set_route_product(kind.product_title().into());
        d.set_route_index(index as i32);
        d.set_route_choice(selected);
        d.set_route_options(model(items));
        d.set_route_open(true);
        Ok(())
    }

    pub fn apply_route(&mut self, r: &Runtime, d: &Desk, id: Id) -> Result<()> {
        if !d.get_route_open() {
            return Ok(());
        }
        let index = d.get_route_index() as usize;
        d.set_route_open(false);
        let next = self
            .route_choices
            .get(id)
            .and_then(Option::as_ref)
            .context(tr!("Choose an available engine first"))?
            .clone();
        let previous = self
            .choices
            .get_mut(index)
            .context(tr!("Choose an engine"))?;
        ensure!(
            executable(&next.engine.path) && previous.engine.same_product(&next.engine),
            tr!("This agent is unavailable. Rescan or choose another agent.")
        );
        let switched = previous.engine != next.engine;
        let mode_changed = previous.connection != next.connection;
        *previous = next;
        self.sync_engines(d);
        d.set_engine_index(index as i32);
        if switched {
            self.change(r, d, "engine");
        } else if mode_changed {
            self.change(r, d, "refresh");
        }
        Ok(())
    }
}
