mod chats;
mod connections;
mod delivery;
mod layout;
mod observation;
mod onboarding;
mod performance;
mod team;
mod workflow;

use super::*;
use slint::{
    ComponentHandle, ModelRc, PhysicalSize, VecModel,
    platform::{
        self, Platform, WindowAdapter,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};
use std::rc::Rc;

pub(super) struct Headless;
impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
}
fn frame(ui: &App, name: &str, w: u32, h: u32) {
    ui.window().set_size(PhysicalSize::new(w, h));
    for _ in 0..3 {
        platform::update_timers_and_animations();
        let _ = ui.window().take_snapshot().unwrap();
    }
    let img = ui.window().take_snapshot().unwrap();
    assert_eq!(img.width(), w);
    let file = std::fs::File::create(format!("target/{name}.png")).unwrap();
    let mut encoder = png::Encoder::new(file, w, h);
    // The software renderer leaves the fourth byte unused on opaque windows.
    // Encode RGB so normal PNG viewers don't treat the UI as transparent.
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let pixels = img
        .as_bytes()
        .chunks_exact(4)
        .flat_map(|p| &p[..3])
        .copied()
        .collect::<Vec<_>>();
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&pixels)
        .unwrap();
}
fn press(ui: &App, key: impl Into<slint::SharedString>) {
    let text = key.into();
    ui.window()
        .dispatch_event(platform::WindowEvent::KeyPressed { text: text.clone() });
    ui.window()
        .dispatch_event(platform::WindowEvent::KeyReleased { text });
    platform::update_timers_and_animations();
}

fn hover(ui: &App, x: f32, y: f32) {
    ui.window()
        .dispatch_event(platform::WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(x, y),
        });
    platform::update_timers_and_animations();
}

fn click(ui: &App, x: f32, y: f32) {
    click_button(ui, x, y, platform::PointerEventButton::Left);
}
fn click_button(ui: &App, x: f32, y: f32, button: platform::PointerEventButton) {
    use slint::platform::WindowEvent;
    let position = slint::LogicalPosition::new(x, y);
    for e in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        ui.window().dispatch_event(e)
    }
    platform::update_timers_and_animations();
}
fn until(mut f: impl FnMut() -> bool) {
    let now = std::time::Instant::now();
    while !f() {
        assert!(now.elapsed().as_secs() < 8, "UI timed out");
        std::thread::sleep(std::time::Duration::from_millis(45));
        platform::update_timers_and_animations();
    }
}

fn failed_engine() -> std::path::PathBuf {
    test_engine().with_file_name("fail.py")
}

fn test_engine() -> std::path::PathBuf {
    std::path::absolute(env!("CARGO_MANIFEST_DIR"))
        .unwrap()
        .join("tests/fixtures/engine.py")
}

// Keep UI scans independent of the programs installed on the developer's machine.
fn fixture(kind: together::domain::Kind) -> together::domain::Engine {
    together::domain::Engine {
        kind,
        path: test_engine(),
    }
}

fn scans<const N: usize>(
    results: [Vec<together::domain::Engine>; N],
) -> impl Fn() -> Vec<together::domain::Engine> {
    let results = std::sync::Mutex::new(results.into_iter());
    move || results.lock().unwrap().next().expect("unexpected rescan")
}

fn saved_profile(runtime: &together::runtime::Runtime) -> together::store::Profile {
    serde_json::from_slice(&std::fs::read(runtime.root().join("profile.json")).unwrap()).unwrap()
}

// Install deterministic history timestamps between UI interactions without live engines.
fn replace_snapshots(runtime: &mut together::runtime::Runtime, tasks: &[together::domain::Task]) {
    use together::{runtime::Runtime, store::Store};
    let root = runtime.root().to_owned();
    let tmp = tempfile::tempdir().unwrap();
    *runtime = Runtime::open(tmp.path()).unwrap();
    let store = Store::open(&root).unwrap();
    for t in tasks {
        store.task(t).unwrap();
    }
    drop(store);
    *runtime = Runtime::open(&root).unwrap();
}
