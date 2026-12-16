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

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub async fn start(
    canvas: eframe::web_sys::HtmlCanvasElement,
) -> Result<(), wasm_bindgen::JsValue> {
    let page = canvas
        .owner_document()
        .and_then(|doc| doc.document_element());
    let options = eframe::WebOptions {
        should_prevent_default: Box::new(move |event| {
            let overflowing = page.as_ref().is_some_and(|root| {
                root.scroll_width() > root.client_width()
                    || root.scroll_height() > root.client_height()
            });
            !allow_page_pan(event, overflowing)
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
