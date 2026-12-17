use clp_gui::Workbench;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    let path = std::env::args_os().nth(1);
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1400.0, 880.0])
            .with_min_inner_size([920.0, 620.0]),
        persistence_path: Workbench::layout_path(),
        ..Default::default()
    };
    eframe::run_native(
        "clpsim  •  Laboratório de automação",
        options,
        Box::new(move |cc| {
            Workbench::configure(&cc.egui_ctx);
            let check_recovery = path.is_none();
            let mut app = if let Some(file) = path {
                Workbench::from_path(file.into())?
            } else {
                Workbench::from_lesson("tank")?
            };
            app.enable_progress_persistence();
            app.enable_session_persistence(&cc.egui_ctx, check_recovery);
            app.restore_layout(cc.storage);
            app.start_tutorial_if_first_run();
            Ok(Box::new(app))
        }),
    )
}

#[cfg(target_arch = "wasm32")]
fn main() {}

// eframe maps touchstart and touchmove to primary press and pointer motion.
// Keep handling release in the app so a tap cannot also trigger a browser click.
#[cfg(any(target_arch = "wasm32", test))]
fn allow_page_pan(event: &eframe::egui::Event, overflowing: bool) -> bool {
    use eframe::egui::{Event, PointerButton};
    overflowing
        && matches!(
            event,
            Event::PointerButton {
                button: PointerButton::Primary,
                pressed: true,
                ..
            } | Event::PointerMoved(_)
        )
}

/// Browser scrolling stays available whenever the page overflows (small windows or browser
/// zoom): touch panning on the canvas and the mouse wheel must both reach the rest of the page.
#[cfg(any(target_arch = "wasm32", test))]
fn allow_page_scroll(event: &eframe::egui::Event, overflowing: bool) -> bool {
    allow_page_pan(event, overflowing)
        || (overflowing && matches!(event, eframe::egui::Event::MouseWheel { .. }))
}

/// On narrow phones the bench lives in `#stage`, which scrolls horizontally on its own so the
/// page layout viewport stays at the real device width. Scrolling must be released when either
/// the page or that bench scroller overflows; otherwise the bench could not be panned to its
/// right-hand panels.
#[cfg(target_arch = "wasm32")]
fn page_overflows(document: &eframe::web_sys::Document) -> bool {
    let root_overflows = document.document_element().is_some_and(|root| {
        root.scroll_width() > root.client_width() || root.scroll_height() > root.client_height()
    });
    let bench_overflows = document
        .get_element_by_id("stage")
        .is_some_and(|stage| stage.scroll_width() > stage.client_width());
    root_overflows || bench_overflows
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub async fn start(
    canvas: eframe::web_sys::HtmlCanvasElement,
) -> Result<(), wasm_bindgen::JsValue> {
    let overflow_document = canvas.owner_document();
    let options = eframe::WebOptions {
        should_prevent_default: Box::new(move |event| {
            let overflowing = overflow_document.as_ref().is_some_and(page_overflows);
            !allow_page_scroll(event, overflowing)
        }),
        ..Default::default()
    };
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast as _;
        let prevent_bookmark = wasm_bindgen::closure::Closure::<
            dyn FnMut(eframe::web_sys::KeyboardEvent),
        >::new(move |event: eframe::web_sys::KeyboardEvent| {
            if (event.ctrl_key() || event.meta_key()) && event.key().eq_ignore_ascii_case("d") {
                event.prevent_default();
            }
        });
        canvas.add_event_listener_with_callback(
            "keydown",
            prevent_bookmark.as_ref().unchecked_ref(),
        )?;
        prevent_bookmark.forget();
    }
    eframe::WebRunner::new()
        .start(
            canvas,
            options,
            Box::new(|cc| {
                Workbench::configure(&cc.egui_ctx);
                // Scrolling the page or resizing the browser moves the visible slice of the
                // canvas; repaint so windows and context menus stay inside it.
                {
                    use wasm_bindgen::JsCast as _;
                    let repaint_ctx = cc.egui_ctx.clone();
                    let repaint =
                        wasm_bindgen::closure::Closure::<dyn FnMut(eframe::web_sys::Event)>::new(
                            move |_| repaint_ctx.request_repaint(),
                        );
                    if let Some(window) = eframe::web_sys::window() {
                        for event in ["scroll", "resize"] {
                            let _ = window.add_event_listener_with_callback(
                                event,
                                repaint.as_ref().unchecked_ref(),
                            );
                        }
                    }
                    // Element scroll events do not reach the window: listen to the bench scroller
                    // itself so overlays follow the visible slice when the bench is panned.
                    let stage = eframe::web_sys::window()
                        .and_then(|window| window.document())
                        .and_then(|document| document.get_element_by_id("stage"));
                    if let Some(stage) = stage {
                        let _ = stage.add_event_listener_with_callback(
                            "scroll",
                            repaint.as_ref().unchecked_ref(),
                        );
                    }
                    repaint.forget();
                }
                let mut app = Workbench::from_lesson("tank")?;
                app.enable_progress_persistence();
                app.enable_session_persistence(&cc.egui_ctx, true);
                app.restore_layout(cc.storage);
                Ok(Box::new(app))
            }),
        )
        .await
}

#[test]
fn web_pan_only_releases_drag_start_and_motion_on_overflowing_pages() {
    use eframe::egui::{Event, Modifiers, PointerButton, Pos2};
    let button = |button, pressed| Event::PointerButton {
        pos: Pos2::ZERO,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    };
    for event in [
        button(PointerButton::Primary, true),
        Event::PointerMoved(Pos2::ZERO),
    ] {
        assert!(!allow_page_pan(&event, false));
        assert!(allow_page_pan(&event, true));
    }
    for event in [
        button(PointerButton::Primary, false),
        button(PointerButton::Secondary, true),
        Event::PointerGone,
        Event::Copy,
    ] {
        assert!(!allow_page_pan(&event, true));
    }
}

#[test]
fn web_wheel_scrolls_an_overflowing_page_but_stays_in_the_app_when_everything_fits() {
    use eframe::egui::{Event, Modifiers, MouseWheelUnit, PointerButton, Pos2, Vec2};
    let wheel = |modifiers| Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: Vec2::new(0.0, -120.0),
        modifiers,
        phase: eframe::egui::TouchPhase::Move,
        source: eframe::egui::MouseWheelSource::Unknown,
    };
    let scroll = wheel(Modifiers::NONE);
    assert!(!allow_page_scroll(&scroll, false));
    assert!(allow_page_scroll(&scroll, true));
    // Other events keep their old behaviour.
    let primary_press = Event::PointerButton {
        pos: Pos2::ZERO,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    };
    let secondary_press = Event::PointerButton {
        pos: Pos2::ZERO,
        button: PointerButton::Secondary,
        pressed: true,
        modifiers: Modifiers::NONE,
    };
    assert!(!allow_page_scroll(&primary_press, false));
    assert!(allow_page_scroll(&primary_press, true));
    assert!(!allow_page_scroll(&secondary_press, true));
    assert!(!allow_page_scroll(&Event::PointerGone, true));
    assert!(!allow_page_scroll(&Event::Copy, true));
}
