use super::*;

pub(super) async fn run(
    cx: &mut AsyncApp,
    window_handle: AnyWindowHandle,
    view: &Entity<Desktop>,
    gate: &lifecycle::ExitGate,
) {
    let dir = std::env::var_os("AI_FACTORY_DATA_DIR").expect("Use an isolated test directory");
    // AppKit constrains initial bounds to the display. Request the exact
    // content viewport after opening, before comparing to the reference.
    let dimensions = match std::env::var("AI_FACTORY_TEST_WIDTH").as_deref() {
        Ok("1000") => size(px(1000.), px(680.)),
        Ok("1600") => size(px(1600.), px(1000.)),
        _ => size(px(1440.), px(960.)),
    };
    window_handle
        .update(cx, |_, window, _| window.resize(dimensions))
        .unwrap();
    check_sync_animation(cx, window_handle, view).await;
    for page in [0, 1, 2, 11, 3, 4, 6, 7, 8, 12, 9, 10, 5] {
        cx.background_executor()
            .timer(Duration::from_millis(300))
            .await;
        view.update(cx, |v, cx| match page {
            11 => v.workflow_smoke(cx),
            6..=10 | 12 => v.visit_preferences(page, cx),
            _ => v.visit(page, cx),
        });
        cx.background_executor()
            .timer(Duration::from_millis(300))
            .await;
        window_handle
            .update(cx, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
                window.draw(cx).clear(cx);
                if page == 5 {
                    view.update(cx, |v, cx| v.focus_field(window, cx));
                    window.draw(cx).clear(cx);
                }
                let path = std::path::PathBuf::from(&dir).join(format!("{page}.png"));
                let frame = window.render_to_image().unwrap();
                eprintln!(
                    "Viewport {:?}, rendered {:?}",
                    window.viewport_size(),
                    frame.dimensions()
                );
                frame.save(path).unwrap();
            })
            .unwrap();
        eprintln!("Captured page {page}");
    }
    window_handle
        .update(cx, |_, window, cx| {
            view.update(cx, |v, cx| v.edit_command(window, cx));
        })
        .unwrap();
    view.update(cx, |v, cx| v.check_draft(cx));
    window_handle
        .update(cx, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            view.update(cx, |v, cx| v.focus_field(window, cx));
            window.draw(cx).clear(cx);
        })
        .unwrap();
    window_handle
        .update(cx, |_, w, cx| {
            assert!(w.dispatch_keystroke(Keystroke::parse("cmd-w").unwrap(), cx))
        })
        .unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(500))
        .await;
    assert!(mac_app().isHidden());
    assert!(!gate.can_exit());
    eprintln!("Cmd-W hid the window");
    cx.update(bring_forward);
    cx.background_executor()
        .timer(Duration::from_millis(500))
        .await;
    window_handle
        .update(cx, |_, w, cx| {
            // GPUI is_visible also reports false for fully occluded windows.
            // AppKit distinguishes those from hidden windows.
            assert!(!mac_app().isHidden());
            assert!(
                mac_app()
                    .windows()
                    .iter()
                    .any(|window| window.title().to_string() == "AI Factory" && window.isVisible())
            );
            eprintln!("Window restored");
            assert!(w.dispatch_keystroke(Keystroke::parse("cmd-q").unwrap(), cx));
        })
        .unwrap();
}

async fn check_sync_animation(cx: &mut AsyncApp, handle: AnyWindowHandle, view: &Entity<Desktop>) {
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    let capture = |cx: &mut AsyncApp| {
        handle
            .update(cx, |_, window, _| {
                let frame = window.render_to_image().unwrap();
                let scale = window.scale_factor();
                let width = (190. * scale) as u32;
                let height = (72. * scale) as u32;
                image::imageops::crop_imm(&frame, frame.width() - width, 0, width, height)
                    .to_image()
            })
            .unwrap()
    };
    for (manual, automatic) in [(true, false), (false, true), (false, false)] {
        view.update(cx, |v, cx| v.set_syncing_for_test(manual, automatic, cx));
        handle
            .update(cx, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })
            .unwrap();
        cx.background_executor()
            .timer(Duration::from_millis(150))
            .await;
        let before = capture(cx);
        cx.background_executor()
            .timer(Duration::from_millis(300))
            .await;
        assert_eq!(
            before != capture(cx),
            manual || automatic,
            "Expected rotation only while syncing (manual={manual}, automatic={automatic})"
        );
    }
    eprintln!("Sync icon rotates during manual and automatic sync and stops when idle");
}

pub(super) async fn window_size(cx: &mut AsyncApp, handle: AnyWindowHandle) {
    let target = size(px(1136.), px(744.));
    let first = std::env::args().any(|arg| arg == "--resize");
    if first {
        handle
            .update(cx, |_, window, _| window.resize(target))
            .unwrap();
    }
    cx.background_executor()
        .timer(Duration::from_millis(600))
        .await;
    let move_only = std::env::args().any(|arg| arg == "--move-only");
    let expected = if first || move_only {
        point(px(73.), px(92.))
    } else {
        point(px(154.), px(117.))
    };
    if first {
        move_window(expected);
    }
    let check = |cx: &mut AsyncApp, origin: Point<Pixels>| {
        handle
            .update(cx, |_, window, _| {
                eprintln!(
                    "Window content {:?}, position {:?}",
                    window.viewport_size(),
                    window.bounds().origin
                );
                assert_eq!(window.viewport_size(), target);
                assert_eq!(window.bounds().origin, origin);
            })
            .unwrap();
    };
    check(cx, expected);
    if move_only {
        let next = point(px(154.), px(117.));
        move_window(next);
        cx.background_executor()
            .timer(Duration::from_millis(300))
            .await;
        check(cx, next);
    }
    if first {
        handle
            .update(cx, |_, window, cx| {
                assert!(window.dispatch_keystroke(Keystroke::parse("cmd-w").unwrap(), cx))
            })
            .unwrap();
        cx.background_executor()
            .timer(Duration::from_millis(300))
            .await;
        assert!(mac_app().isHidden());
        cx.update(bring_forward);
        cx.background_executor()
            .timer(Duration::from_millis(300))
            .await;
    }
    handle
        .update(cx, |_, window, cx| {
            assert_eq!(window.viewport_size(), target);
            assert!(window.dispatch_keystroke(Keystroke::parse("cmd-q").unwrap(), cx));
        })
        .unwrap();
}

fn move_window(position: Point<Pixels>) {
    let win = mac_app()
        .windows()
        .iter()
        .find(|w| w.title().to_string() == "AI Factory")
        .unwrap();
    let screen = win.screen().unwrap().frame();
    let mut origin = screen.origin;
    origin.x += position.x.as_f32() as f64;
    origin.y += screen.size.height - position.y.as_f32() as f64;
    win.setFrameTopLeftPoint(origin);
}
