use clp_gui::Workbench;

fn main() -> eframe::Result {
    let path = std::env::args_os().nth(1);
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1400.0, 880.0])
            .with_min_inner_size([920.0, 620.0]),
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
            app.start_tutorial_if_first_run();
            Ok(Box::new(app))
        }),
    )
}
