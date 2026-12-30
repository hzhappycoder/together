use super::{Choice, Config};
use crate::desktop::{Desk, view};
use anyhow::{Context, Result, ensure};
use std::path::PathBuf;
use together::{
    domain::{Agent, Id, Protocol},
    runtime::Runtime,
    store::executable,
    tr,
};

impl Config {
    fn new_draft(&mut self, r: &Runtime) -> (Agent, i32) {
        let mut draft = Agent::default();
        let mut index = if self.choices.is_empty() { -1 } else { 0 };
        if let Some(saved) = &r.profile().agent_defaults
            && let Some(i) = r.products().iter().position(|p| p.matches(&saved.engine))
        {
            index = i as i32;
            // Model and effort IDs belong to the executable that provided them.
            if r.products()[i].routes().contains(&saved.engine) && executable(&saved.engine.path) {
                self.choices[i] = Choice::automatic(saved.engine.clone());
                draft.model = saved.model.clone();
                draft.effort = saved.effort.clone();
            }
        }
        (draft, index)
    }

    pub fn open(&mut self, r: &Runtime, d: &Desk, id: Id, copy: bool) -> Result<()> {
        d.set_menu_id(0);
        ensure!(
            !d.get_scanning(),
            tr!("Please wait while we look for engines")
        );
        self.choices = Self::defaults(r);
        let (a, index) = if id == 0 {
            self.new_draft(r)
        } else {
            let a = r
                .profile()
                .agents
                .get(id - 1)
                .context(tr!("Agent not found"))?;
            let a = if copy { a.copy_draft() } else { a.clone() };
            let current = Choice {
                engine: a.engine.clone(),
                connection: a.connection,
            };
            // Show both paths in advanced settings for dual-protocol products. Keep the path
            // selector available even with a single protocol.
            let index = if let Some(i) = self.choices.iter().position(|c| {
                c.engine == a.engine
                    || (a.engine.kind.has_alternatives() && c.engine.same_product(&a.engine))
            }) {
                self.choices[i] = current;
                i as i32
            } else {
                self.choices.push(current);
                (self.choices.len() - 1) as i32
            };
            (a, index)
        };
        self.sync_engines(d);
        self.edit = a.id;
        self.origin = id;
        d.set_focus_card(-1);
        d.set_agent_name(a.name.as_str().into());
        d.set_engine_index(index);
        d.set_model(a.model.into());
        d.set_model_query("".into());
        d.set_directory(a.cwd.display().to_string().into());
        d.set_original(if copy {
            d.get_directory()
        } else {
            Default::default()
        });
        d.set_instruction(a.instruction.into());
        d.set_intro(a.intro.into());
        d.set_editing(a.id != 0);
        d.set_new_session(false);
        d.set_form_title(
            if copy {
                tr!("Duplicate agent")
            } else if id == 0 {
                tr!("Create agent")
            } else {
                tr!("Edit agent")
            }
            .into(),
        );
        d.set_form_error("".into());
        self.avatar(r, d);
        self.levels_for(d, a.effort);
        d.set_form(true);
        self.load(r, d);
        Ok(())
    }

    pub fn close(&mut self, d: &Desk) {
        self.loading.renew();
        d.set_route_open(false);
        d.set_form(false);
        d.set_focus_card(self.origin as i32);
        d.set_loading(false);
    }

    fn avatar(&self, r: &Runtime, d: &Desk) {
        let id = if self.edit == 0 {
            r.profile().agents.len() + 1
        } else {
            self.edit
        };
        d.set_preview(view::person(id, d.get_agent_name().trim(), None))
    }

    pub fn change(&mut self, r: &Runtime, d: &Desk, key: &str) {
        if key == "models" {
            self.models(d);
            return;
        }
        d.set_form_error("".into());
        match key {
            "name" => self.avatar(r, d),
            "engine" => {
                d.set_issue("".into());
                d.set_model("".into());
                d.set_model_query("".into());
                self.levels(d, false);
                self.load(r, d)
            }
            "refresh" => self.load(r, d),
            "model" => {
                d.set_model(d.get_model().trim().into());
                self.levels(d, false);
                if self
                    .selected(d)
                    .is_some_and(|e| e.kind.protocol() == Protocol::Acp)
                {
                    self.load(r, d)
                }
            }
            _ => {}
        }
    }

    pub(super) fn agent(&self, d: &Desk) -> Result<Agent> {
        let choice = self
            .choices
            .get(d.get_engine_index() as usize)
            .context(tr!("Choose an available engine first"))?;
        let effort = self.effort(d);
        let mut model = d.get_model().trim().to_string();
        if d.get_setup() {
            // An explicit effort is valid for the displayed model, even if the CLI default changes.
            if model.is_empty() && !effort.is_empty() {
                model = d.get_default_model().to_string();
            }
            return Ok(Agent {
                engine: choice.engine.clone(),
                connection: choice.connection,
                model,
                effort,
                ..Agent::default()
            });
        }
        Ok(Agent {
            id: self.edit,
            disabled: false,
            name: d.get_agent_name().trim().to_string(),
            engine: choice.engine.clone(),
            connection: choice.connection,
            model,
            effort,
            cwd: PathBuf::from(d.get_directory().trim()),
            instruction: d.get_instruction().to_string(),
            intro: d.get_intro().to_string(),
            revision: 0,
        })
    }

    pub fn session_hint(&self, r: &Runtime, d: &Desk) {
        let changed = self.edit != 0
            && self
                .agent(d)
                .is_ok_and(|agent| agent.needs_new_session(&r.profile().agents[self.edit - 1]));
        if changed != d.get_new_session() {
            d.set_new_session(changed);
        }
    }

    pub fn save(&mut self, r: &mut Runtime, d: &Desk) -> Result<()> {
        if !d.get_form() {
            return Ok(());
        }
        let agent = self.agent(d)?;
        r.save_agent(agent)?;
        self.close(d);
        if self.edit == 0 {
            d.set_filter("".into());
            d.set_show_last(d.get_show_last() + 1)
        }
        view::cards(r, d);
        Ok(())
    }
}
