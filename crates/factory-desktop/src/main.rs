#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod context {
    pub mod factory;
}
mod lifecycle;
mod native;
mod notifications;
mod startup;
#[cfg(all(feature = "visual-tests", debug_assertions, target_os = "macos"))]
mod visual_tests;
mod window_placement;
use context::factory::Desktop;
use factory_core::Factory;
use gpui::{prelude::*, *};
use native::{Instance, Tray};
use std::{borrow::Cow, sync::Arc, time::Duration};

struct Assets;
impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let bytes: &'static [u8] = if path == "logo.png" {
            include_bytes!("../assets/logo.png")
        } else {
            include!(concat!(env!("OUT_DIR"), "/icons.rs"))
        };
        Ok(Some(Cow::Borrowed(bytes)))
    }
    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(vec![])
    }
}
actions!(factory, [Quit, Close]);
#[cfg(target_os = "macos")]
fn mac_app() -> objc2::rc::Retained<objc2_app_kit::NSApplication> {
    let main = objc2::MainThreadMarker::new().expect("AppKit event thread");
    objc2_app_kit::NSApplication::sharedApplication(main)
}
fn bring_forward(cx: &mut App) {
    #[cfg(target_os = "macos")]
    if mac_app().isHidden() {
        mac_app().unhide(None);
    }
    cx.activate(true);
    for window in cx.windows() {
        let _ = window.update(cx, |_, window, _| window.activate_window());
    }
}
fn hide(cx: &mut App) {
    #[cfg(target_os = "macos")]
    cx.hide();
    #[cfg(not(target_os = "macos"))]
    for handle in cx.windows() {
        let _ = handle.update(cx, |_, window, _| window.minimize_window());
    }
}
fn quit(cx: &mut App, factory: &Arc<Factory>, gate: &Arc<lifecycle::ExitGate>) {
    if !gate.request_shutdown() {
        return;
    }
    let factory = factory.clone();
    let gate = gate.clone();
    let task = tokio::spawn(async move {
        factory.shutdown().await;
        gate.finish_shutdown();
        eprintln!("AI Factory shutdown complete");
    });
    cx.spawn(async move |cx| {
        if let Err(e) = task.await {
            eprintln!("Shutdown failed: {e}");
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
}

fn main() {
    if let Err(e) = run() {
        eprintln!("AI Factory could not start: {e:#}");
        rfd::MessageDialog::new()
            .set_title("AI Factory")
            .set_description(format!("AI Factory could not start. {e}"))
            .set_level(rfd::MessageLevel::Error)
            .show();
        std::process::exit(1);
    }
}
fn run() -> anyhow::Result<()> {
    let root = native::root()?;
    #[cfg(all(feature = "visual-tests", debug_assertions, target_os = "macos"))]
    if std::env::args().any(|a| a == "--visual-tests") {
        anyhow::ensure!(
            std::env::var_os("AI_FACTORY_DATA_DIR").is_some() && root.read_dir()?.next().is_none(),
            "Visual tests need an empty AI_FACTORY_DATA_DIR"
        );
    }
    #[cfg(all(feature = "visual-tests", debug_assertions, target_os = "macos"))]
    if std::env::args().any(|a| a == "--window-size-test") {
        anyhow::ensure!(
            std::env::var_os("AI_FACTORY_DATA_DIR").is_some()
                && root.join(".window-size-test").is_file(),
            "Use the isolated window size test script"
        );
    }
    let Some(instance) = Instance::acquire(&root)? else {
        return Ok(());
    };
    let runtime = tokio::runtime::Runtime::new()?;
    let _guard = runtime.enter();
    let placement_path = root.join("window-size.json");
    let factory = Factory::open(root)?;
    let gate = Arc::new(lifecycle::ExitGate::default());
    let app = gpui_platform::application()
        .with_assets(Assets)
        .with_quit_mode(QuitMode::Explicit);
    app.on_reopen(bring_forward);
    app.run(move |cx| {
        gpui_component::init(cx);
        gpui_component::Theme::change(gpui_component::ThemeMode::Dark, None, cx);
        cx.text_system()
            .add_fonts(vec![
                Cow::Borrowed(include_bytes!("../assets/Geist-Regular.ttf")),
                Cow::Borrowed(include_bytes!("../assets/Geist-Medium.ttf")),
                Cow::Borrowed(include_bytes!("../assets/Geist-SemiBold.ttf")),
                Cow::Borrowed(include_bytes!("../assets/Geist-Bold.ttf")),
            ])
            .expect("Bundled Geist fonts");
        let tray = Tray::new()
            .map_err(|e| eprintln!("Tray unavailable: {e}"))
            .ok();
        let background = tray.is_some() && std::env::args().any(|a| a == "--background");
        let mut events = factory.subscribe();
        notifications::install(&factory);
        let placement = window_placement::load(&placement_path, cx);
        let saved_size = placement.map(|(_, bounds)| bounds.size);
        let dimensions = saved_size.unwrap_or(size(px(1440.), px(960.)));
        #[cfg(all(feature = "visual-tests", debug_assertions))]
        let dimensions = match std::env::var("AI_FACTORY_TEST_WIDTH").as_deref() {
            Ok("1000") => window_placement::minimum(),
            Ok("1600") => size(px(1600.), px(1000.)),
            _ if std::env::args().any(|a| a == "--visual-tests") => size(px(1440.), px(960.)),
            _ => dimensions,
        };
        let bounds = placement
            .map(|(_, bounds)| bounds)
            .unwrap_or_else(|| Bounds::centered(None, dimensions, cx));
        let (send, receive) = tokio::sync::oneshot::channel();
        let engine = factory.clone();
        let handle = cx.open_window(
            WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("AI Factory".into()),
                    ..Default::default()
                }),
                display_id: placement.map(|(id, _)| id),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(
                    if cfg!(all(feature = "visual-tests", debug_assertions))
                        && std::env::args().any(|a| a == "--visual-tests")
                    {
                        dimensions
                    } else {
                        window_placement::minimum()
                    },
                ),
                show: !background,
                focus: !background,
                app_id: Some(native::ID.into()),
                ..Default::default()
            },
            move |window, cx| {
                // AppKit can round the initial content height up by one point.
                // Reapply the saved content size to prevent drift on every relaunch.
                #[cfg(target_os = "macos")]
                if let Some(saved) = saved_size
                    && window.viewport_size() != saved
                {
                    window.resize(saved);
                }
                window.on_window_should_close(cx, |_, cx| {
                    #[cfg(target_os = "macos")]
                    cx.hide();
                    #[cfg(not(target_os = "macos"))]
                    cx.defer(hide);
                    false
                });
                let desktop = cx.new(|cx| {
                    window_placement::track(placement_path, window, cx);
                    Desktop::new(engine, tray, window, cx)
                });
                let _ = send.send(desktop.clone());
                cx.new(|cx| gpui_component::Root::new(desktop, window, cx))
            },
        );
        cx.bind_keys([
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-w", Close, None),
        ]);
        cx.on_action(|_: &Close, cx| hide(cx));
        let f = factory.clone();
        let g = gate.clone();
        cx.on_action(move |_: &Quit, cx| quit(cx, &f, &g));
        cx.set_menus([
            Menu::new("AI Factory").items([MenuItem::action("Quit AI Factory", Quit)]),
            Menu::new("File").items([MenuItem::action("Close Window", Close)]),
        ]);
        let f = factory.clone();
        let g = gate.clone();
        cx.on_app_quit(move |_| {
            if g.request_shutdown() {
                tokio::runtime::Handle::current().block_on(f.shutdown());
                g.finish_shutdown();
            }
            async {}
        })
        .detach();

        factory.start();
        cx.spawn(async move |cx| {
            let _window = match handle.await {
                Ok(window) => window,
                Err(e) => {
                    eprintln!("AI Factory window failed: {e}");
                    cx.update(|cx| quit(cx, &factory, &gate));
                    return;
                }
            };
            let Ok(view) = receive.await else {
                return;
            };
            if !background {
                cx.update(bring_forward);
            }
            #[cfg(all(feature = "visual-tests", debug_assertions, target_os = "macos"))]
            if std::env::args().any(|a| a == "--visual-tests") {
                visual_tests::run(cx, AnyWindowHandle::from(_window), &view, &gate).await;
            }
            #[cfg(all(feature = "visual-tests", debug_assertions, target_os = "macos"))]
            if std::env::args().any(|a| a == "--window-size-test") {
                visual_tests::window_size(cx, _window.into()).await;
            }
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let mut changed = false;
                for _ in 0..256 {
                    match events.try_recv() {
                        Ok(_) | Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => {
                            changed = true
                        }
                        Err(_) => break,
                    }
                }
                let action = Tray::action();
                let reopen = instance.requested();
                cx.update(|cx| {
                    if changed {
                        view.update(cx, |this, cx| this.events(cx));
                    }
                    if reopen || action.as_deref() == Some("show") {
                        bring_forward(cx);
                    }
                    if action.as_deref() == Some("quit") {
                        quit(cx, &factory, &gate);
                    }
                });
                if gate.can_exit() {
                    break;
                }
            }
        })
        .detach();
    });
    Ok(())
}
