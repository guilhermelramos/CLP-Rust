//! F6: the desktop workbench opens and renders a `.clpsim` project with its optional ST field.
use clp_gui::Workbench;
use clp_scenario::{LESSONS, Project};
use eframe::egui;
use std::error::Error;

#[test]
fn clpsim_file_with_optional_st_opens_and_renders() -> Result<(), Box<dyn Error>> {
    let mut project = LESSONS
        .iter()
        .find(|lesson| lesson.id == "motor")
        .ok_or("motor lesson missing")?
        .project()?;
    let st = "(* Texto Estruturado guardado para a F2/linguagens *)\nKM := START OR KM;";
    project.st = Some(st.into());
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("partida direta.clpsim");
    project.save(&path)?;
    let loaded = Project::load(&path)?;
    assert_eq!(loaded, project);
    assert_eq!(loaded.st.as_deref(), Some(st));

    let mut workbench = Workbench::from_path(path)?;
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        )),
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| workbench.show(ui));
    output.textures_delta.clear();
    Ok(())
}
