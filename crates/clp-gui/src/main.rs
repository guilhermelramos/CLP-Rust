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

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub async fn start(
    canvas: eframe::web_sys::HtmlCanvasElement,
) -> Result<(), wasm_bindgen::JsValue> {
    eframe::WebRunner::new()
        .start(
            canvas,
            Default::default(),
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
