//! Slint bindings and desktop application lifecycle.
use together::tr;
slint::include_modules!();
mod clipboard;
mod config;
mod controller;
mod keywords;
mod selection;
mod view;
mod window;

impl From<together::domain::Kind> for EngineBrand {
    fn from(kind: together::domain::Kind) -> Self {
        let product = kind.product();
        Self {
            key: product.program().into(),
            badge: product.badge().into(),
        }
    }
}

impl TextFile {
    fn new(name: &str, content: &str) -> Self {
        Self {
            name: name.into(),
            content: content.into(),
            size: content.len() as i32,
        }
    }
}

fn model<T: Clone + 'static>(items: Vec<T>) -> slint::ModelRc<T> {
    slint::ModelRc::new(slint::VecModel::from(items))
}

pub(super) fn run() -> anyhow::Result<()> {
    use slint::ComponentHandle;
    let ui = window::create()?;
    let state = match together::store::data_dir()
        .and_then(|path| controller::Controller::new(&ui, &path))
    {
        Ok(ctrl) => std::rc::Rc::new(std::cell::RefCell::new(ctrl)),
        Err(e) => {
            rfd::MessageDialog::new()
                .set_title(tr!("Could not open Together"))
                .set_description(format!("{e:#}"))
                .set_level(rfd::MessageLevel::Error)
                .show();
            return Err(e);
        }
    };
    let timer = controller::bind(&ui, state.clone());
    #[cfg(target_os = "macos")]
    window::guard_quit_menu()?;
    ui.run()?;
    timer.stop();
    if let Err(e) = state.borrow_mut().close(&ui.global::<Desk>()) {
        rfd::MessageDialog::new()
            .set_title(tr!("Could not finish saving Together data"))
            .set_description(format!("{e:#}"))
            .set_level(rfd::MessageLevel::Error)
            .show();
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod visual_tests;
