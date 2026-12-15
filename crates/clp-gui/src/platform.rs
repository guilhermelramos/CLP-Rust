//! Native dialogs and app directories are kept outside the editor.
use directories::ProjectDirs;
use std::{fs, path::PathBuf};

fn directories() -> Option<ProjectDirs> {
    ProjectDirs::from("org", "clpsim", "clpsim")
}

pub fn background(task: impl FnOnce() + Send + 'static) {
    std::thread::spawn(task);
}

pub fn config_dir() -> Option<PathBuf> {
    directories().map(|dirs| dirs.config_dir().to_owned())
}
pub fn data_dir() -> Option<PathBuf> {
    directories().map(|dirs| dirs.data_dir().to_owned())
}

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

pub fn remember(path: &std::path::Path) {
    if let Some(config) = config_dir()
        && let Some(parent) = path.parent().and_then(|p| p.to_str())
        && fs::create_dir_all(&config).is_ok()
    {
        let _ = fs::write(config.join("last-directory"), parent);
    }
}

pub fn open() -> Option<PathBuf> {
    dialog()
        .set_title("Abrir projeto ou cenário")
        .add_filter("Projeto ou cenário", &["ron", "toml"])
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
