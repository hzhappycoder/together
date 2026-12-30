//! Discover and apply model and effort identifiers without translating wire values.
use super::{Model, field, session::new_session};
use crate::engine::rpc::Rpc;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::Path;

pub(in crate::engine::adapters) fn models(
    rpc: &mut Rpc,
    cwd: &Path,
    chosen: &str,
) -> Result<Vec<Model>> {
    let session = new_session(rpc, cwd)?;
    let mut list = vec![];
    fn add(list: &mut Vec<Model>, options: &Value) {
        for o in options.as_array().into_iter().flatten() {
            if let Some(s) = o["value"].as_str().or_else(|| o["modelId"].as_str()) {
                list.push(Model {
                    name: s.to_string(),
                    ..Default::default()
                });
            } else if o["options"].is_array() {
                add(list, &o["options"])
            }
        }
    }
    if let Some(config) = model_config(&session) {
        add(&mut list, &config["options"])
    }
    if list.is_empty() {
        add(&mut list, &session["models"]["availableModels"])
    }
    if let Some(m) = list
        .iter_mut()
        .find(|m| Some(m.name.as_str()) == current_model(&session))
    {
        m.is_default = true;
        m.efforts = effort_levels(&session);
        m.default_effort = current_effort(&session);
    }
    if let Some(m) = list.iter_mut().find(|m| !m.is_default && m.name == chosen) {
        let (_, options) = configure(rpc, field(&session, "sessionId")?, &session, chosen, "")?;
        m.efforts = effort_levels(&options);
        m.default_effort = current_effort(&options);
    }
    Ok(list)
}

fn effort_config(v: &Value) -> Option<&Value> {
    v["configOptions"].as_array()?.iter().find(|o| {
        o["category"] == "thought_level"
            || matches!(
                o["id"].as_str(),
                Some("effort" | "reasoning_effort" | "reasoningEffort" | "thought_level")
            )
    })
}

fn current_model(session: &Value) -> Option<&str> {
    model_config(session)
        .and_then(|c| c["currentValue"].as_str())
        .or_else(|| session["models"]["currentModelId"].as_str())
}

fn current_effort(options: &Value) -> Option<String> {
    effort_config(options)?["currentValue"]
        .as_str()
        .map(String::from)
}

fn effort_levels(options: &Value) -> Vec<String> {
    effort_config(options)
        .and_then(|e| e["options"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|o| {
            o["value"]
                .as_str()
                .filter(|s| *s != "default")
                .map(String::from)
        })
        .collect()
}

pub(super) fn configure(
    rpc: &mut Rpc,
    sid: &str,
    session: &Value,
    model: &str,
    effort: &str,
) -> Result<(Option<String>, Value)> {
    let mut current = current_model(session).map(String::from);
    let mut changed = Value::Null;
    let mut options = session;
    if !model.is_empty() && current.as_deref() != Some(model) {
        if let Some(c) = model_config(session) {
            changed = rpc.call(
                "session/set_config_option",
                json!({"sessionId":sid,"configId":c["id"],"value":model}),
            )?;
            options = &changed;
            current = model_config(options)
                .and_then(|c| c["currentValue"].as_str())
                .map(String::from);
            ensure!(
                current.as_ref().is_none_or(|s| s == model),
                tr!("Engine did not apply the selected model")
            );
        } else {
            rpc.call(
                "session/set_model",
                json!({"sessionId":sid,"modelId":model}),
            )?;
            current = None;
        }
    }
    if !effort.is_empty() {
        let option = effort_config(options).context(tr!(
            "Engine did not report reasoning effort. Use the default."
        ))?;
        ensure!(
            effort_levels(options).iter().any(|s| s == effort),
            tr!("This model does not support the selected reasoning effort")
        );
        let result = rpc.call(
            "session/set_config_option",
            json!({"sessionId":sid,"configId":option["id"],"value":effort}),
        )?;
        ensure!(
            effort_config(&result).is_some_and(|o| o["currentValue"] == effort),
            tr!("Engine did not confirm the selected reasoning effort")
        );
        if let Some(l) = &rpc.link {
            l.run_info(
                tr!("Reasoning effort · {}", crate::i18n::effort_label(effort)),
                "",
            )
        }
    }
    Ok((current, changed))
}

fn model_config(v: &Value) -> Option<&Value> {
    v["configOptions"]
        .as_array()?
        .iter()
        .find(|o| o["category"] == "model" || o["id"] == "model")
}
