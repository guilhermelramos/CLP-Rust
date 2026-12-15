//! Native dialogs, app directories, and lightweight session persistence.
use directories::ProjectDirs;
use eframe::egui::ThemePreference;
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

const MAX_RECENT: usize = 8;

/// Unsaved project snapshot stored by periodic autosave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionDraft {
    pub ron: String,
    pub origin: Option<PathBuf>,
    pub pending_text: Option<String>,
}

/// Saved student progress across lessons (best stars 1..=3) and fault-hunt high score.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Progress {
    pub stars: BTreeMap<String, u8>,
    pub hunt_best: u32,
}

impl Progress {
    pub fn record_stars(&mut self, lesson_id: &str, earned: u8) -> bool {
        let clamped = earned.min(3);
        if clamped == 0 {
            return false;
        }
        let entry = self.stars.entry(lesson_id.to_owned()).or_insert(0);
        if clamped > *entry {
            *entry = clamped;
            true
        } else {
            false
        }
    }

    pub fn record_hunt(&mut self, score: u32) -> bool {
        if score > self.hunt_best {
            self.hunt_best = score;
            true
        } else {
            false
        }
    }

    pub fn total_stars(&self) -> usize {
        self.stars.values().map(|&s| usize::from(s)).sum()
    }
}

pub fn load_progress() -> Progress {
    data_dir()
        .map(|dir| load_progress_in(&dir))
        .unwrap_or_default()
}

pub fn save_progress(progress: &Progress) -> std::io::Result<()> {
    let Some(dir) = data_dir() else {
        return Ok(());
    };
    save_progress_in(&dir, progress)
}

pub(crate) fn load_progress_in(dir: &Path) -> Progress {
    let Ok(text) = fs::read_to_string(dir.join("progress.txt")) else {
        return Progress::default();
    };
    let mut progress = Progress::default();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(rest) = line.strip_prefix("lesson:")
            && let Some((id, raw)) = rest.split_once('=')
            && let Ok(stars) = raw.trim().parse::<u8>()
        {
            progress.record_stars(id.trim(), stars);
        } else if let Some(raw) = line.strip_prefix("hunt_best=")
            && let Ok(score) = raw.trim().parse::<u32>()
        {
            progress.record_hunt(score);
        }
    }
    progress
}

pub(crate) fn save_progress_in(dir: &Path, progress: &Progress) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let mut out = String::new();
    for (id, stars) in &progress.stars {
        out.push_str(&format!("lesson:{id}={stars}\n"));
    }
    out.push_str(&format!("hunt_best={}\n", progress.hunt_best));
    let target = dir.join("progress.txt");
    let staging = dir.join("progress.txt.tmp");
    fs::write(&staging, out)?;
    match fs::rename(&staging, &target) {
        Ok(()) => Ok(()),
        Err(err) => {
            #[cfg(windows)]
            if target.exists() {
                fs::remove_file(&target)?;
                return fs::rename(&staging, &target).or(Err(err));
            }
            let _ = fs::remove_file(&staging);
            Err(err)
        }
    }
}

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

pub fn remember(path: &Path) {
    if let Some(config) = config_dir() {
        remember_in(&config, path);
    }
}

pub fn recent_files() -> Vec<PathBuf> {
    config_dir()
        .map(|config| recent_files_in(&config))
        .unwrap_or_default()
}

pub fn clear_recent() {
    if let Some(config) = config_dir() {
        let _ = fs::remove_file(config.join("recent-files"));
    }
}

pub fn save_autosave(
    ron: &str,
    origin: Option<&Path>,
    pending_text: Option<&str>,
) -> io::Result<bool> {
    let Some(data) = data_dir() else {
        return Ok(false);
    };
    save_autosave_in(&data, ron, origin, pending_text)?;
    Ok(true)
}

pub fn load_autosave() -> Option<SessionDraft> {
    let data = data_dir()?;
    load_autosave_in(&data)
}

pub fn clear_autosave() {
    if let Some(data) = data_dir() {
        clear_autosave_in(&data);
    }
}

pub fn save_theme(pref: ThemePreference) {
    if let Some(config) = config_dir() {
        save_theme_in(&config, pref);
    }
}

pub fn load_theme() -> Option<ThemePreference> {
    let config = config_dir()?;
    load_theme_in(&config)
}

fn remember_in(config: &Path, path: &Path) {
    if fs::create_dir_all(config).is_err() {
        return;
    }
    if let Some(parent) = path.parent().and_then(|p| p.to_str()) {
        let _ = fs::write(config.join("last-directory"), parent);
    }
    if let Some(entry) = path.to_str() {
        let mut items: Vec<String> = fs::read_to_string(config.join("recent-files"))
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && *line != entry)
            .map(ToOwned::to_owned)
            .collect();
        items.insert(0, entry.to_owned());
        items.truncate(MAX_RECENT);
        let _ = fs::write(config.join("recent-files"), items.join("\n"));
    }
}

fn recent_files_in(config: &Path) -> Vec<PathBuf> {
    fs::read_to_string(config.join("recent-files"))
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_file())
        .take(MAX_RECENT)
        .collect()
}

pub(crate) fn save_autosave_in(
    data: &Path,
    ron: &str,
    origin: Option<&Path>,
    pending_text: Option<&str>,
) -> io::Result<()> {
    fs::create_dir_all(data)?;
    let target = data.join("autosave.ron");
    let staging = data.join("autosave.ron.tmp");
    fs::write(&staging, ron)?;
    if target.exists() {
        let _ = fs::remove_file(&target);
    }
    fs::rename(&staging, &target)?;
    let origin_file = data.join("autosave-origin");
    if let Some(path) = origin.and_then(|p| p.to_str()) {
        fs::write(origin_file, path)?;
    } else if origin_file.exists() {
        let _ = fs::remove_file(origin_file);
    }
    let source_file = data.join("autosave-source");
    if let Some(text) = pending_text {
        let staging_src = data.join("autosave-source.tmp");
        fs::write(&staging_src, text)?;
        if source_file.exists() {
            let _ = fs::remove_file(&source_file);
        }
        fs::rename(&staging_src, &source_file)?;
    } else if source_file.exists() {
        let _ = fs::remove_file(source_file);
    }
    Ok(())
}

pub(crate) fn load_autosave_in(data: &Path) -> Option<SessionDraft> {
    let ron = fs::read_to_string(data.join("autosave.ron")).ok()?;
    if ron.trim().is_empty() {
        return None;
    }
    let origin = fs::read_to_string(data.join("autosave-origin"))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let pending_text = fs::read_to_string(data.join("autosave-source")).ok();
    Some(SessionDraft {
        ron,
        origin,
        pending_text,
    })
}

pub(crate) fn clear_autosave_in(data: &Path) {
    let _ = fs::remove_file(data.join("autosave.ron"));
    let _ = fs::remove_file(data.join("autosave.ron.tmp"));
    let _ = fs::remove_file(data.join("autosave-origin"));
    let _ = fs::remove_file(data.join("autosave-source"));
    let _ = fs::remove_file(data.join("autosave-source.tmp"));
}

fn save_theme_in(config: &Path, pref: ThemePreference) {
    if fs::create_dir_all(config).is_err() {
        return;
    }
    let tag = match pref {
        ThemePreference::Light => "light",
        ThemePreference::Dark => "dark",
        ThemePreference::System => "system",
    };
    let _ = fs::write(config.join("theme"), tag);
}

fn load_theme_in(config: &Path) -> Option<ThemePreference> {
    match fs::read_to_string(config.join("theme")).ok()?.trim() {
        "light" => Some(ThemePreference::Light),
        "dark" => Some(ThemePreference::Dark),
        "system" => Some(ThemePreference::System),
        _ => None,
    }
}

pub fn tutorial_seen() -> bool {
    config_dir().is_some_and(|dir| dir.join("tutorial-seen").is_file())
}

pub fn mark_tutorial_seen() {
    if let Some(config) = config_dir()
        && fs::create_dir_all(&config).is_ok()
    {
        let _ = fs::write(config.join("tutorial-seen"), "1");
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("clpsim-{name}-{}-{stamp}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn progress_roundtrip_is_monotonic() -> std::io::Result<()> {
        let dir = temp_dir("progress");
        let mut p = Progress::default();
        assert!(p.record_stars("motor", 2));
        assert!(!p.record_stars("motor", 1));
        assert!(p.record_stars("motor", 3));
        assert!(p.record_hunt(850));
        assert!(!p.record_hunt(400));
        save_progress_in(&dir, &p)?;
        let loaded = load_progress_in(&dir);
        assert_eq!(loaded, p);
        assert_eq!(loaded.total_stars(), 3);
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn remember_deduplicates_and_caps_recent_files() -> io::Result<()> {
        let dir = temp_dir("recent");
        let mut files = Vec::new();
        for i in 0..10 {
            let file = dir.join(format!("proj-{i}.ron"));
            fs::write(&file, "demo")?;
            remember_in(&dir, &file);
            files.push(file);
        }
        // Re-opening an older file moves it to the top without duplicating.
        remember_in(&dir, &files[2]);
        let recent = recent_files_in(&dir);
        assert_eq!(recent.len(), MAX_RECENT);
        assert_eq!(recent[0], files[2]);
        assert_eq!(recent[1], files[9]);
        assert_eq!(recent.iter().filter(|p| **p == files[2]).count(), 1);
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn autosave_and_theme_roundtrip_and_clear() -> io::Result<()> {
        let dir = temp_dir("autosave");
        assert_eq!(load_autosave_in(&dir), None);
        let origin = dir.join("tank.ron");
        save_autosave_in(&dir, "(project: 1)", Some(&origin), Some("NO(A) COIL(B)"))?;
        assert_eq!(
            load_autosave_in(&dir),
            Some(SessionDraft {
                ron: "(project: 1)".into(),
                origin: Some(origin),
                pending_text: Some("NO(A) COIL(B)".into()),
            })
        );
        clear_autosave_in(&dir);
        assert_eq!(load_autosave_in(&dir), None);

        save_theme_in(&dir, ThemePreference::Dark);
        assert_eq!(load_theme_in(&dir), Some(ThemePreference::Dark));
        save_theme_in(&dir, ThemePreference::System);
        assert_eq!(load_theme_in(&dir), Some(ThemePreference::System));
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
