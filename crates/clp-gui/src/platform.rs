//! Native dialogs and app directories are kept outside the editor.
use directories::ProjectDirs;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn progress_roundtrip_is_monotonic() -> std::io::Result<()> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("clpsim-progress-{}-{stamp}", std::process::id()));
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
}
