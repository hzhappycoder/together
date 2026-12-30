use super::{Config, Reply};
use crate::desktop::{Desk, model};
use slint::Model as _;
use together::{
    domain::{Engine, Protocol},
    engine::{self, Model},
    i18n::effort_label,
    runtime::Runtime,
    tr,
};

impl Config {
    pub(super) fn selected(&self, d: &Desk) -> Option<&Engine> {
        self.choices
            .get(d.get_engine_index() as usize)
            .map(|c| &c.engine)
    }

    pub(super) fn list(&self, d: &Desk) -> &[Model] {
        self.selected(d)
            .and_then(|e| self.cache.get(e))
            .map_or(&[], Vec::as_slice)
    }

    pub(super) fn models(&self, d: &Desk) {
        let q = d.get_model_query().trim().to_lowercase();
        let list = self
            .list(d)
            .iter()
            .filter(|m| m.name.to_lowercase().contains(&q))
            .map(|m| m.name.as_str().into())
            .collect::<Vec<slint::SharedString>>();
        if !d.get_models().iter().eq(list.iter().cloned()) {
            d.set_models(model(list))
        }
    }

    pub(super) fn effort(&self, d: &Desk) -> String {
        self.efforts
            .get(d.get_level() as usize)
            .cloned()
            .unwrap_or_default()
    }

    pub(super) fn levels(&mut self, d: &Desk, keep: bool) {
        self.levels_for(d, if keep { self.effort(d) } else { String::new() });
    }

    pub(super) fn levels_for(&mut self, d: &Desk, selected: String) {
        let mut values = vec![String::new()];
        let list = self.list(d);
        let default = list.iter().find(|m| m.is_default);
        d.set_default_model(default.map_or("", |m| &m.name).into());
        let current = if d.get_setup() && d.get_model().is_empty() {
            default
        } else {
            list.iter().find(|m| m.name == d.get_model().as_str())
        };
        if let Some(m) = current {
            values.extend(m.efforts.iter().filter(|v| !v.is_empty()).cloned());
        }
        // Keep legacy settings in the editor, but only offer supported values on first launch.
        let idx = values
            .iter()
            .position(|v| v == &selected)
            .unwrap_or_else(|| {
                if d.get_setup() {
                    return 0;
                }
                values.push(selected);
                values.len() - 1
            });
        let mut labels: Vec<_> = values.iter().map(|v| effort_label(v).into()).collect();
        if d.get_setup()
            && let Some(effort) = current.and_then(|m| m.default_effort.as_ref())
            && !effort.is_empty()
            && values.contains(effort)
        {
            labels[0] = tr!("Default ({})", effort_label(effort)).into();
        }
        self.efforts = values;
        d.set_levels(model(labels));
        d.set_level(idx as i32);
    }

    pub(super) fn load(&mut self, r: &Runtime, d: &Desk) {
        let (g, token) = self.loading.renew();
        self.models(d);
        d.set_models_unavailable(false);
        d.set_model_hint(Default::default());
        let Ok(agent) = self.agent(d) else {
            d.set_loading(false);
            d.set_model_hint(tr!("No local agents found. Rescan in Settings.").into());
            return;
        };
        let routes = engine::candidates(&agent, r.products());
        // Some CLIs only accept model IDs typed by the user. Don't start them just to
        // report an empty list or offer a retry that can never succeed.
        if d.get_setup()
            && routes.iter().all(|e| {
                matches!(
                    e.kind.protocol(),
                    Protocol::Ask
                        | Protocol::Amp
                        | Protocol::CodeArts
                        | Protocol::Oz
                        | Protocol::Zulu
                )
            })
        {
            d.set_loading(false);
            return;
        }
        let tx = self.tx.clone();
        d.set_loading(true);
        self.spawn_engine(move || {
            let requested = agent.engine;
            let mut selected = requested.clone();
            let result = (|| {
                selected = engine::select_for_session(&routes, token.clone())?;
                engine::models_for(&selected, &agent.model, token)
            })();
            let _ = tx.send(Reply::Models(g, requested, selected, result));
        });
    }
}
