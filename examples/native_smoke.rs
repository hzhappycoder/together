//! Shows a real desktop window for a moment. Does not read user profiles or run engines.
slint::include_modules!();
#[path = "../src/desktop/window.rs"]
mod window;
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::time::{Duration, Instant};

fn strings(values: impl Iterator<Item = SharedString>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(values.collect::<Vec<_>>()))
}

#[cfg(target_os = "macos")]
fn check_file_dialog_menu() {
    use objc2::{MainThreadMarker, sel};
    use objc2_app_kit::{NSApplication, NSEventModifierFlags};
    use together::i18n::Language;

    let app = NSApplication::sharedApplication(MainThreadMarker::new().unwrap());
    let bar = app.mainMenu().unwrap();
    let count = bar.numberOfItems();
    for (language, title, paste) in [
        (Language::Zh, "编辑", "粘贴"),
        (Language::En, "Edit", "Paste"),
    ] {
        language.activate();
        window::with_file_dialog_menu(|| {
            let menu = bar.itemAtIndex(count).unwrap().submenu().unwrap();
            assert_eq!(menu.title().to_string(), title);
            for (action, key) in [
                (sel!(paste:), "v"),
                (sel!(selectAll:), "a"),
                (sel!(copy:), "c"),
                (sel!(cut:), "x"),
            ] {
                let item = menu
                    .itemArray()
                    .iter()
                    .find(|item| item.action() == Some(action))
                    .unwrap();
                assert_eq!(item.keyEquivalent().to_string(), key);
                assert_eq!(
                    item.keyEquivalentModifierMask(),
                    NSEventModifierFlags::Command
                );
                assert!(item.target().is_none());
                if action == sel!(paste:) {
                    assert_eq!(item.title().to_string(), paste);
                }
            }
        });
        assert_eq!(bar.numberOfItems(), count);
    }
    Language::System.activate();
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let app = window::create()?;
    let desk = app.global::<Desk>();
    window::set_fonts(&desk);
    window::select_language(&desk, together::i18n::Language::System)?;
    assert_eq!(desk.get_language_label(), together::tr!("Language"));
    println!(
        "{}",
        together::tr!(
            "System preferences {:?}, selected {}",
            sys_locale::get_locales().collect::<Vec<_>>(),
            together::i18n::code()
        )
    );
    let start = Instant::now();
    let engines = together::engine::scan();
    let products = together::engine::products(&engines);
    let found: Vec<_> = products.iter().map(|p| p.preferred()).collect();
    let elapsed = start.elapsed().as_secs_f64() * 1000.;
    desk.set_scan_clock(chrono::Local::now().format("%H:%M:%S").to_string().into());
    desk.set_scan_elapsed(format!("{elapsed:.1}").into());
    desk.set_engine_brands(ModelRc::new(VecModel::from(
        found
            .iter()
            .map(|e| {
                let product = e.kind.product();
                EngineBrand {
                    key: product.program().into(),
                    badge: product.badge().into(),
                }
            })
            .collect::<Vec<_>>(),
    )));
    desk.set_engines(strings(found.iter().map(|e| e.display().into())));
    if found.len() == 1 {
        desk.set_engine_index(0);
    }
    println!(
        "{}",
        together::tr!(
            "Found {} products with {} connections in {:.1} ms",
            found.len(),
            engines.len(),
            elapsed
        )
    );
    #[cfg(target_os = "macos")]
    let closed = {
        let called = std::rc::Rc::new(std::cell::Cell::new(false));
        let flag = called.clone();
        app.window().on_close_requested(move || {
            flag.set(true);
            slint::CloseRequestResponse::KeepWindowShown
        });
        called
    };
    #[cfg(target_os = "macos")]
    window::guard_quit_menu()?;
    let weak = app.as_weak();
    let timer = Timer::default();
    let writers = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let pending = writers.clone();
    let stage = std::cell::Cell::new(0);
    let blank_frames = std::cell::Cell::new(0);
    timer.start(TimerMode::Repeated, Duration::from_millis(700), move || {
        let Some(app) = weak.upgrade() else { return };
        let desk = app.global::<Desk>();
        let index = stage.get();
        #[cfg(target_os = "macos")]
        if index == 2 {
            check_file_dialog_menu();
            let (menu, item) = window::app_menu_item(objc2::sel!(performClose:))
                .expect(together::tr!("Could not find the Quit menu item"));
            assert!(menu.itemAtIndex(item).unwrap().target().is_some());
            assert!(menu.itemAtIndex(item).unwrap().isEnabled());
            menu.performActionForItemAtIndex(item);
            stage.set(3);
            return;
        }
        if index >= 2 {
            #[cfg(target_os = "macos")]
            {
                assert!(closed.get());
                assert!(app.window().is_visible());
            }
            slint::quit_event_loop().unwrap();
            return;
        }
        let image = app
            .window()
            .take_snapshot()
            .expect(together::tr!("Native renderer did not return a snapshot"));
        // The native renderer can still be initializing on the first timer tick.
        let bytes = image.as_bytes();
        if bytes
            .chunks_exact(4)
            .step_by(32)
            .all(|pixel| pixel == &bytes[..4])
        {
            blank_frames.set(blank_frames.get() + 1);
            assert!(
                blank_frames.get() <= 8,
                "{}",
                together::tr!("The native window stayed blank")
            );
            app.window().request_redraw();
            return;
        }
        if index == 0 {
            desk.set_setup(false);
            let assistant = together::tr!("Assistant");
            desk.set_people(ModelRc::new(VecModel::from(vec![Person {
                id: 1,
                name: assistant.into(),
                glyph: assistant.chars().take(1).collect::<String>().into(),
                ..Default::default()
            }])));
            desk.set_solo(true);
            desk.set_total(1);
            desk.set_greeting(true);
            app.window().request_redraw();
        }
        stage.set(index + 1);
        pending.borrow_mut().push(std::thread::spawn(move || {
            let path = format!("target/native-{index}.png");
            let mut encoder = png::Encoder::new(
                std::fs::File::create(&path).unwrap(),
                image.width(),
                image.height(),
            );
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(image.as_bytes())
                .unwrap();
            println!("{path} {} x {}", image.width(), image.height());
        }));
    });
    app.run()?;
    for t in writers.borrow_mut().drain(..) {
        t.join().unwrap();
    }
    assert!(std::fs::read("target/native-0.png")? != std::fs::read("target/native-1.png")?);
    Ok(())
}
