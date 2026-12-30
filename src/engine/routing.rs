//! Separate products from executables. Scans inspect files only. Probe candidates without sending
//! prompts once the user selects a product.
use super::{Cancel, probe};
use crate::{
    domain::{Agent, Engine},
    platform::executable,
};
use anyhow::{Result, bail, ensure};

#[derive(Clone, Debug)]
pub struct Product {
    routes: Vec<Engine>,
}

impl Product {
    pub fn preferred(&self) -> &Engine {
        &self.routes[0]
    }

    pub fn routes(&self) -> &[Engine] {
        &self.routes
    }

    pub fn matches(&self, engine: &Engine) -> bool {
        self.preferred().same_product(engine)
    }
}

/// Group only known variants. Keep custom commands, regional editions, and unrelated projects
/// with the same name separate.
pub fn products(engines: &[Engine]) -> Vec<Product> {
    let mut result: Vec<Product> = Vec::new();
    for e in engines {
        if let Some(p) = result.iter_mut().find(|p| p.matches(e)) {
            if !p.routes.contains(e) {
                p.routes.push(e.clone());
            }
        } else {
            result.push(Product {
                routes: vec![e.clone()],
            });
        }
    }
    for p in &mut result {
        p.routes.sort_by_key(|e| e.kind.priority());
    }
    result.sort_by_key(|p| p.preferred().kind.product());
    result
}

/// Use the same order in the editor, on first connection, and for new sessions. Honor fixed
/// executables and explicit model settings.
pub fn candidates(agent: &Agent, available: &[Product]) -> Vec<Engine> {
    if agent.auto_select()
        && let Some(p) = available.iter().find(|p| p.matches(&agent.engine))
    {
        let routes: Vec<_> = p
            .routes()
            .iter()
            .filter(|e| executable(&e.path))
            .cloned()
            .collect();
        if !routes.is_empty() {
            return routes;
        }
    }
    vec![agent.engine.clone()]
}

/// Probe in an empty temporary directory without user content. Never reroute or replay
/// automatically once a real session starts.
pub fn connect(routes: &[Engine], cancel: Cancel) -> Result<Engine> {
    let first = routes
        .first()
        .ok_or_else(|| anyhow::anyhow!(tr!("Choose an available engine first")))?;
    ensure!(
        routes.iter().all(|e| first.same_product(e)),
        tr!("Inconsistent session engine")
    );
    let mut errors = Vec::new();
    for e in routes {
        ensure!(!cancel.stopped(), tr!("Canceled"));
        match probe(e, cancel.clone()) {
            Ok(()) => {
                ensure!(!cancel.stopped(), tr!("Canceled"));
                return Ok(e.clone());
            }
            Err(error) => errors.push(format!("{} · {error:#}", e.kind.protocol_label())),
        }
    }
    ensure!(!cancel.stopped(), tr!("Canceled"));
    bail!("{}", errors.join("\n"))
}

/// Let the operation connect directly to a lone candidate to avoid creating an extra empty
/// session.
pub fn select_for_session(routes: &[Engine], cancel: Cancel) -> Result<Engine> {
    ensure!(!cancel.stopped(), tr!("Canceled"));
    match routes {
        [only] => Ok(only.clone()),
        _ => connect(routes, cancel),
    }
}
