use super::{Import, Kind, Profile, Project, Selection, config_dir, data_dir};
use std::{fs, path::PathBuf};
fn dialog() -> rfd::FileDialog {
    let mut dialog = rfd::FileDialog::new();
    if let Some(path) = config_dir()
        .and_then(|dir| fs::read_to_string(dir.join("last-directory")).ok())
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
    {
        dialog = dialog.set_directory(path);
    }
    dialog
}

pub fn open() -> Option<PathBuf> {
    dialog()
        .set_title("Abrir projeto ou cenário")
        .add_filter("Projeto clpsim", &["clpsim"])
        .add_filter("Projeto RON legado", &["ron"])
        .add_filter("Cenário TOML", &["toml"])
        .pick_file()
}

pub fn open_ladder() -> Option<PathBuf> {
    dialog()
        .set_title("Importar Ladder")
        .add_filter("Ladder", &["ld"])
        .pick_file()
}

pub fn open_profile() -> Option<PathBuf> {
    dialog()
        .set_title("Carregar perfil TOML")
        .add_filter("Perfil", &["toml"])
        .pick_file()
}

pub fn save(extension: &str) -> Option<PathBuf> {
    let mut dialog = dialog();
    if let Some(data) = data_dir()
        && fs::create_dir_all(&data).is_ok()
    {
        dialog = dialog.set_directory(data);
    }
    let default = format!("projeto.{extension}");
    let mut path = dialog
        .add_filter("clpsim", &[extension])
        .set_file_name(default)
        .save_file()?;
    if path.extension().is_none() {
        path.set_extension(extension);
    }
    Some(path)
}

pub const OPEN_LABEL: &str = "Abrir projeto ou cenário…    Ctrl+O";

pub fn select(kind: Kind, ctx: &eframe::egui::Context) -> Selection {
    let (tx, rx) = std::sync::mpsc::channel();
    let result = match kind {
        Kind::Project => open().map(|path| {
            Project::load(&path)
                .map(|p| Import::Project(Box::new(p), Some(path)))
                .map_err(|e| e.to_string())
        }),
        Kind::Ladder => open_ladder().map(|path| {
            fs::read_to_string(path)
                .map(Import::Ladder)
                .map_err(|e| e.to_string())
        }),
        Kind::Profile => open_profile().map(|path| {
            Profile::load(path)
                .map(|p| Import::Profile(Box::new(p)))
                .map_err(|e| e.to_string())
        }),
    };
    if let Some(result) = result {
        let _ = tx.send(result);
    }
    ctx.request_repaint();
    rx
}

pub fn export(extension: &str, text: &str) -> clp_scenario::Result<Option<PathBuf>> {
    if let Some(path) = save(extension) {
        clp_scenario::save_text(&path, text)?;
        return Ok(Some(path));
    }
    Ok(None)
}

pub fn trace(project: &Project) -> clp_scenario::Result<Option<clp_scenario::Report>> {
    save("csv")
        .map(|path| clp_scenario::save_trace(project, path))
        .transpose()
}

pub fn save_project(
    project: &Project,
    path: Option<PathBuf>,
) -> clp_scenario::Result<Option<PathBuf>> {
    let path = path.or_else(|| save("clpsim"));
    if let Some(path) = &path {
        project.save(path)?;
    }
    Ok(path)
}
