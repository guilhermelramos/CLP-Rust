//! Native dialogs, app directories, and lightweight session persistence.
use clp_profiles::Profile;
use clp_scenario::Project;
#[cfg(not(target_arch = "wasm32"))]
use directories::ProjectDirs;

#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use native::*;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub(crate) use web::*;

pub const DOWNLOADS: bool = cfg!(target_arch = "wasm32");

pub enum Import {
    Project(Box<Project>, Option<PathBuf>),
    Ladder(String),
    Profile(Box<Profile>),
}

pub enum Kind {
    Project,
    Ladder,
    Profile,
}

pub type Selection = std::sync::mpsc::Receiver<Result<Import, String>>;

use eframe::egui::ThemePreference;
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

const MAX_RECENT: usize = 8;
const AUTOSAVE_BUNDLE: &str = "autosave.draft";
const AUTOSAVE_HEADER_V1: &str = "clpsim-autosave-v1";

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
    /// Best stars per challenge id, kept apart so the lesson trail keeps its own total.
    pub challenges: BTreeMap<String, u8>,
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

    /// Keeps the best result of a challenge; returns whether it improved.
    pub fn record_challenge(&mut self, challenge_id: &str, earned: u8) -> bool {
        let clamped = earned.min(3);
        if clamped == 0 {
            return false;
        }
        let entry = self.challenges.entry(challenge_id.to_owned()).or_insert(0);
        if clamped > *entry {
            *entry = clamped;
            true
        } else {
            false
        }
    }

    pub fn challenge_total(&self) -> usize {
        self.challenges.values().map(|&s| usize::from(s)).sum()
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
    if let Some(dir) = data_dir() {
        return load_progress_in(&dir);
    }
    #[cfg(target_arch = "wasm32")]
    {
        let saved = web::read(web::PROGRESS_KEY).unwrap_or_default();
        merge_progress(Progress::default(), &saved)
    }
    #[cfg(not(target_arch = "wasm32"))]
    Progress::default()
}

pub fn save_progress(progress: &Progress) -> io::Result<()> {
    if let Some(dir) = data_dir() {
        return save_progress_in(&dir, progress);
    }
    #[cfg(target_arch = "wasm32")]
    {
        // A second tab may have improved a different score since this one loaded.
        let stored = web::read(web::PROGRESS_KEY).unwrap_or_default();
        let best = merge_progress(progress.clone(), &stored);
        web::write(web::PROGRESS_KEY, &encode_progress(&best))?;
    }
    Ok(())
}

pub(crate) fn load_progress_in(dir: &Path) -> Progress {
    let Some(text) = read_with_backup(&dir.join("progress.txt")) else {
        return Progress::default();
    };
    merge_progress(Progress::default(), &text)
}

/// A fresh load starts from zero. A running tab keeps the best results from both sessions.
fn merge_progress(mut progress: Progress, text: &str) -> Progress {
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(rest) = line.strip_prefix("lesson:")
            && let Some((id, raw)) = rest.split_once('=')
            && let Ok(stars) = raw.trim().parse::<u8>()
        {
            progress.record_stars(id.trim(), stars);
        } else if let Some(rest) = line.strip_prefix("challenge:")
            && let Some((id, raw)) = rest.split_once('=')
            && let Ok(stars) = raw.trim().parse::<u8>()
        {
            progress.record_challenge(id.trim(), stars);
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
    write_atomic(&dir.join("progress.txt"), encode_progress(progress))
}

fn encode_progress(progress: &Progress) -> String {
    let mut out = String::new();
    for (id, stars) in &progress.stars {
        out.push_str(&format!("lesson:{id}={stars}\n"));
    }
    for (id, stars) in &progress.challenges {
        out.push_str(&format!("challenge:{id}={stars}\n"));
    }
    out.push_str(&format!("hunt_best={}\n", progress.hunt_best));
    out
}

fn sibling_with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

fn read_with_backup(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .or_else(|_| fs::read_to_string(sibling_with_suffix(path, ".bak")))
        .ok()
}

fn remove_with_backup(path: &Path) {
    let _ = fs::remove_file(path);
    let _ = fs::remove_file(sibling_with_suffix(path, ".tmp"));
    let _ = fs::remove_file(sibling_with_suffix(path, ".bak"));
}

fn write_atomic(target: &Path, contents: impl AsRef<[u8]>) -> io::Result<()> {
    write_atomic_with(target, contents, |from, to| fs::rename(from, to))
}

fn write_atomic_with<F>(target: &Path, contents: impl AsRef<[u8]>, rename: F) -> io::Result<()>
where
    F: FnMut(&Path, &Path) -> io::Result<()>,
{
    let staging = sibling_with_suffix(target, ".tmp");
    let backup = sibling_with_suffix(target, ".bak");
    if let Err(err) = fs::write(&staging, contents) {
        let _ = fs::remove_file(&staging);
        return Err(err);
    }
    replace_file_with(&staging, target, &backup, rename)
}

/// Replace `target` with `staging` without deleting `target` or an existing `backup` before the
/// new file is in place. If direct rename fails (for example on Windows), move `target` to
/// `backup` first (refusing to overwrite an already-existing `backup` so neither file is lost),
/// rename `staging` to `target`, and delete `backup` only after success; on failure, roll back.
fn replace_file_with<F>(
    staging: &Path,
    target: &Path,
    backup: &Path,
    mut rename: F,
) -> io::Result<()>
where
    F: FnMut(&Path, &Path) -> io::Result<()>,
{
    match rename(staging, target) {
        Ok(()) => {
            if backup.is_file() {
                let _ = fs::remove_file(backup);
            }
            Ok(())
        }
        Err(first_err) => {
            if !target.is_file() || !staging.is_file() || backup.exists() {
                let _ = fs::remove_file(staging);
                return Err(first_err);
            }
            if rename(target, backup).is_err() {
                let _ = fs::remove_file(staging);
                return Err(first_err);
            }
            match rename(staging, target) {
                Ok(()) => {
                    let _ = fs::remove_file(backup);
                    Ok(())
                }
                Err(second_err) => {
                    let _ = rename(backup, target);
                    let _ = fs::remove_file(staging);
                    Err(second_err)
                }
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn directories() -> Option<ProjectDirs> {
    ProjectDirs::from("org", "clpsim", "clpsim")
}

#[cfg(not(target_arch = "wasm32"))]
pub fn background(task: impl FnOnce() + Send + 'static) {
    std::thread::spawn(task);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn config_dir() -> Option<PathBuf> {
    directories().map(|dirs| dirs.config_dir().to_owned())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn data_dir() -> Option<PathBuf> {
    directories().map(|dirs| dirs.data_dir().to_owned())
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
    if let Some(data) = data_dir() {
        save_autosave_in(&data, ron, origin, pending_text)?;
        return Ok(true);
    }
    #[cfg(target_arch = "wasm32")]
    {
        let bundle = encode_autosave_draft(ron, None, pending_text);
        web::write(web::DRAFT_KEY, &bundle)?;
        Ok(true)
    }
    #[cfg(not(target_arch = "wasm32"))]
    Ok(false)
}

pub fn load_autosave() -> Option<SessionDraft> {
    if let Some(data) = data_dir() {
        return load_autosave_in(&data);
    }
    #[cfg(target_arch = "wasm32")]
    {
        let mut draft = decode_autosave_draft(&web::read(web::DRAFT_KEY)?)?;
        draft.origin = None;
        Some(draft)
    }
    #[cfg(not(target_arch = "wasm32"))]
    None
}

pub fn clear_autosave() {
    if let Some(data) = data_dir() {
        clear_autosave_in(&data);
    }
    #[cfg(target_arch = "wasm32")]
    eframe::web::storage::local_storage_remove(web::DRAFT_KEY);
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

fn push_len_field(out: &mut String, key: &str, value: Option<&str>) {
    match value {
        Some(text) => {
            out.push_str(&format!("{key}:{}\n", text.len()));
            out.push_str(text);
            out.push('\n');
        }
        None => {
            out.push_str(&format!("{key}:-\n"));
        }
    }
}

fn take_len_field<'a>(rest: &'a str, key: &str) -> Option<(Option<&'a str>, &'a str)> {
    let (header, after_header) = rest.split_once('\n')?;
    let spec = header.strip_prefix(key)?.strip_prefix(':')?;
    if spec == "-" {
        return Some((None, after_header));
    }
    let len: usize = spec.parse().ok()?;
    let value = after_header.get(..len)?;
    let tail = after_header.get(len..)?.strip_prefix('\n')?;
    Some((Some(value), tail))
}

fn encode_autosave_draft(ron: &str, origin: Option<&Path>, pending_text: Option<&str>) -> String {
    let origin = origin
        .and_then(Path::to_str)
        .filter(|s| !s.trim().is_empty());
    let mut out = String::from(AUTOSAVE_HEADER_V1);
    out.push('\n');
    push_len_field(&mut out, "ron", Some(ron));
    push_len_field(&mut out, "origin", origin);
    push_len_field(&mut out, "pending_text", pending_text);
    out
}

fn decode_autosave_draft(raw: &str) -> Option<SessionDraft> {
    let (header, rest) = raw.split_once('\n')?;
    if header != AUTOSAVE_HEADER_V1 {
        return None;
    }
    let (ron, rest) = take_len_field(rest, "ron")?;
    let ron = ron?;
    if ron.trim().is_empty() {
        return None;
    }
    let (origin, rest) = take_len_field(rest, "origin")?;
    let (pending_text, rest) = take_len_field(rest, "pending_text")?;
    if !rest.is_empty() {
        return None;
    }
    let origin = origin.filter(|s| !s.trim().is_empty()).map(PathBuf::from);
    Some(SessionDraft {
        ron: ron.to_owned(),
        origin,
        pending_text: pending_text.map(ToOwned::to_owned),
    })
}

fn clear_legacy_autosave_in(data: &Path) {
    remove_with_backup(&data.join("autosave.ron"));
    remove_with_backup(&data.join("autosave-origin"));
    remove_with_backup(&data.join("autosave-source"));
}

fn load_legacy_autosave_in(data: &Path) -> Option<SessionDraft> {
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

pub(crate) fn save_autosave_in(
    data: &Path,
    ron: &str,
    origin: Option<&Path>,
    pending_text: Option<&str>,
) -> io::Result<()> {
    save_autosave_with(data, ron, origin, pending_text, |from, to| {
        fs::rename(from, to)
    })
}

fn save_autosave_with<F>(
    data: &Path,
    ron: &str,
    origin: Option<&Path>,
    pending_text: Option<&str>,
    rename: F,
) -> io::Result<()>
where
    F: FnMut(&Path, &Path) -> io::Result<()>,
{
    fs::create_dir_all(data)?;
    let encoded = encode_autosave_draft(ron, origin, pending_text);
    write_atomic_with(&data.join(AUTOSAVE_BUNDLE), encoded, rename)?;
    clear_legacy_autosave_in(data);
    Ok(())
}

fn read_autosave_bundle(path: &Path) -> Option<SessionDraft> {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| decode_autosave_draft(&raw))
}

fn is_valid_project_ron(draft: &SessionDraft) -> bool {
    clp_scenario::Project::parse_ron(&draft.ron).is_ok()
}

pub(crate) fn load_autosave_in(data: &Path) -> Option<SessionDraft> {
    let bundle = data.join(AUTOSAVE_BUNDLE);
    let backup = sibling_with_suffix(&bundle, ".bak");
    let primary = read_autosave_bundle(&bundle);
    if let Some(ref draft) = primary
        && is_valid_project_ron(draft)
    {
        return primary;
    }
    let fallback = read_autosave_bundle(&backup);
    if let Some(ref draft) = fallback
        && is_valid_project_ron(draft)
    {
        return fallback;
    }
    if let Some(draft) = primary.or(fallback) {
        return Some(draft);
    }
    if bundle.exists() || backup.exists() {
        return None;
    }
    load_legacy_autosave_in(data)
}

pub(crate) fn clear_autosave_in(data: &Path) {
    remove_with_backup(&data.join(AUTOSAVE_BUNDLE));
    clear_legacy_autosave_in(data);
}

fn save_theme_in(config: &Path, pref: ThemePreference) {
    if fs::create_dir_all(config).is_err() {
        return;
    }
    let _ = fs::write(config.join("theme"), theme_tag(pref));
}

pub(crate) fn theme_tag(pref: ThemePreference) -> &'static str {
    match pref {
        ThemePreference::Light => "light",
        ThemePreference::Dark => "dark",
        ThemePreference::System => "system",
    }
}

fn load_theme_in(config: &Path) -> Option<ThemePreference> {
    parse_theme(&fs::read_to_string(config.join("theme")).ok()?)
}

pub(crate) fn parse_theme(tag: &str) -> Option<ThemePreference> {
    match tag.trim() {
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
    fn browser_progress_survives_reload_and_merges_bests_across_tabs() {
        let mut tank = Progress::default();
        tank.record_stars("tank", 3);
        tank.record_challenge("reversao", 2);
        tank.record_hunt(850);
        let saved = encode_progress(&tank);
        assert_eq!(merge_progress(Progress::default(), &saved), tank);

        let mut other_tab = Progress::default();
        other_tab.record_stars("motor", 2);
        other_tab.record_stars("tank", 1);
        other_tab.record_challenge("reversao", 3);
        other_tab.record_hunt(100);
        let best = merge_progress(other_tab, &saved);
        let restored = merge_progress(Progress::default(), &encode_progress(&best));
        assert_eq!(restored.stars.get("tank"), Some(&3));
        assert_eq!(restored.total_stars(), 5);
        assert_eq!(restored.challenge_total(), 3);
        assert_eq!(restored.hunt_best, 850);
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
        assert!(p.record_challenge("reversao", 2));
        assert!(!p.record_challenge("reversao", 1));
        assert!(!p.record_challenge("reversao", 0));
        assert!(p.record_challenge("reversao", 3));
        save_progress_in(&dir, &p)?;
        let loaded = load_progress_in(&dir);
        assert_eq!(loaded, p);
        assert_eq!(loaded.total_stars(), 3);
        assert_eq!(loaded.challenge_total(), 3);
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

    #[test]
    fn safe_replace_swaps_via_backup_and_preserves_target_on_rename_failures() -> io::Result<()> {
        let dir = temp_dir("safe-replace");
        let target = dir.join("progress.txt");
        let staging = sibling_with_suffix(&target, ".tmp");
        let backup = sibling_with_suffix(&target, ".bak");

        // 1. Direct rename fails once (Windows-style overwrite error): backup swap succeeds and removes .bak.
        fs::write(&target, "lesson:motor=2\nhunt_best=100\n")?;
        fs::write(&staging, "lesson:motor=3\nhunt_best=250\n")?;
        let mut first_failed = false;
        replace_file_with(&staging, &target, &backup, |from, to| {
            if !first_failed && from == staging && to == target {
                first_failed = true;
                return Err(io::Error::new(io::ErrorKind::AlreadyExists, "exists"));
            }
            fs::rename(from, to)
        })?;
        assert_eq!(
            fs::read_to_string(&target)?,
            "lesson:motor=3\nhunt_best=250\n"
        );
        assert!(!staging.exists());
        assert!(!backup.exists());

        // 2. Second rename (staging -> target) also fails: original target is rolled back intact.
        fs::write(&staging, "lesson:motor=3\nlesson:tank=3\nhunt_best=500\n")?;
        let res = replace_file_with(&staging, &target, &backup, |from, to| {
            if from == staging && to == target {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "locked staging",
                ));
            }
            fs::rename(from, to)
        });
        assert_eq!(
            res.err().map(|e| e.kind()),
            Some(io::ErrorKind::PermissionDenied)
        );
        assert_eq!(
            fs::read_to_string(&target)?,
            "lesson:motor=3\nhunt_best=250\n",
            "existing progress must be restored when replacement fails"
        );
        assert!(!staging.exists());
        assert!(!backup.exists());

        // 3. Moving target to backup fails: target is never removed.
        fs::write(&staging, "lesson:tank=1\n")?;
        let res = replace_file_with(&staging, &target, &backup, |_from, _to| {
            Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied"))
        });
        assert_eq!(
            res.err().map(|e| e.kind()),
            Some(io::ErrorKind::PermissionDenied)
        );
        assert_eq!(
            fs::read_to_string(&target)?,
            "lesson:motor=3\nhunt_best=250\n"
        );
        assert!(!staging.exists());

        // 4. Even if rollback fails after moving target -> backup, .bak stays on disk and load_progress recovers it.
        fs::write(&staging, "corrupt")?;
        let res = replace_file_with(&staging, &target, &backup, |from, to| {
            if from == target && to == backup {
                return fs::rename(from, to);
            }
            Err(io::Error::new(io::ErrorKind::PermissionDenied, "io fault"))
        });
        assert_eq!(
            res.err().map(|e| e.kind()),
            Some(io::ErrorKind::PermissionDenied)
        );
        assert!(!target.exists());
        assert!(backup.is_file());
        let recovered = load_progress_in(&dir);
        assert_eq!(recovered.stars.get("motor"), Some(&3));
        assert_eq!(recovered.hunt_best, 250);

        // 5. Overwriting via save_progress_in leaves no .tmp/.bak files behind.
        let mut updated = recovered;
        updated.record_stars("tank", 2);
        save_progress_in(&dir, &updated)?;
        assert_eq!(load_progress_in(&dir), updated);
        assert!(!staging.exists());
        assert!(!backup.exists());

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn autosave_bundle_is_atomic_recovers_backup_and_reads_legacy() -> io::Result<()> {
        let dir = temp_dir("autosave-atomic");
        let motor_origin = dir.join("motor.ron");
        let tank_origin = dir.join("tank.ron");
        let motor_ron = clp_scenario::LESSONS
            .iter()
            .find(|lesson| lesson.id == "motor")
            .and_then(|lesson| lesson.project().ok())
            .and_then(|project| project.to_ron().ok())
            .ok_or_else(|| io::Error::other("motor lesson RON"))?;
        let tank_ron = clp_scenario::LESSONS
            .iter()
            .find(|lesson| lesson.id == "tank")
            .and_then(|lesson| lesson.project().ok())
            .and_then(|project| project.to_ron().ok())
            .ok_or_else(|| io::Error::other("tank lesson RON"))?;
        let motor_draft = SessionDraft {
            ron: motor_ron.clone(),
            origin: Some(motor_origin.clone()),
            pending_text: Some("NO(START".into()),
        };
        let tank_draft = SessionDraft {
            ron: tank_ron.clone(),
            origin: Some(tank_origin.clone()),
            pending_text: Some("NO(LEVEL\r\nCOIL(PUMP)".into()),
        };

        // 1. Legacy three-file autosave is still readable before migration.
        fs::write(dir.join("autosave.ron"), &motor_ron)?;
        fs::write(
            dir.join("autosave-origin"),
            motor_origin.to_string_lossy().as_ref(),
        )?;
        fs::write(dir.join("autosave-source"), "NO(START")?;
        assert_eq!(load_autosave_in(&dir), Some(motor_draft.clone()));

        // 2. A failed bundle write over legacy files leaves the legacy draft intact and unmixed.
        let bundle = dir.join(AUTOSAVE_BUNDLE);
        let staging = sibling_with_suffix(&bundle, ".tmp");
        let backup = sibling_with_suffix(&bundle, ".bak");
        fs::create_dir(&staging)?;
        assert!(
            save_autosave_in(
                &dir,
                &tank_ron,
                Some(&tank_origin),
                tank_draft.pending_text.as_deref()
            )
            .is_err()
        );
        assert_eq!(
            load_autosave_in(&dir),
            Some(motor_draft.clone()),
            "failed migration must never mix legacy fields with new draft"
        );
        fs::remove_dir(&staging)?;

        // 3. Successful save publishes the unified bundle and removes legacy files.
        save_autosave_in(
            &dir,
            &motor_ron,
            Some(&motor_origin),
            motor_draft.pending_text.as_deref(),
        )?;
        assert!(bundle.is_file());
        assert!(!dir.join("autosave.ron").exists());
        assert!(!dir.join("autosave-origin").exists());
        assert!(!dir.join("autosave-source").exists());
        assert_eq!(load_autosave_in(&dir), Some(motor_draft.clone()));

        // 4. Blocking staging while overwriting with tank leaves the entire motor draft intact.
        fs::create_dir(&staging)?;
        assert!(
            save_autosave_in(
                &dir,
                &tank_ron,
                Some(&tank_origin),
                tank_draft.pending_text.as_deref()
            )
            .is_err()
        );
        assert_eq!(load_autosave_in(&dir), Some(motor_draft.clone()));
        fs::remove_dir(&staging)?;

        // 5. Mid-swap rename failure where rollback also fails keeps .bak with the full motor draft.
        let res = save_autosave_with(
            &dir,
            &tank_ron,
            Some(&tank_origin),
            tank_draft.pending_text.as_deref(),
            |from, to| {
                if from == bundle && to == backup {
                    return fs::rename(from, to);
                }
                Err(io::Error::new(io::ErrorKind::PermissionDenied, "io fault"))
            },
        );
        assert!(res.is_err());
        assert!(!bundle.exists());
        assert!(backup.is_file());
        assert_eq!(
            load_autosave_in(&dir),
            Some(motor_draft.clone()),
            "backup recovery must restore the entire previous draft without mixing fields"
        );

        // 6a. Truncated bundle alongside valid .bak falls back cleanly to the complete .bak draft.
        fs::write(&bundle, "clpsim-autosave-v1\nron:999\ntruncated")?;
        assert_eq!(load_autosave_in(&dir), Some(motor_draft.clone()));

        // 6b. Denying all renames while primary is truncated must never delete the pre-existing valid .bak.
        let res = save_autosave_with(
            &dir,
            &tank_ron,
            Some(&tank_origin),
            tank_draft.pending_text.as_deref(),
            |_from, _to| Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied")),
        );
        assert!(res.is_err());
        assert!(
            backup.is_file(),
            "pre-existing valid .bak must remain intact when rename fails"
        );
        assert_eq!(load_autosave_in(&dir), Some(motor_draft.clone()));

        // 6c. Structurally valid bundle with invalid internal RON still falls back to the valid .bak.
        let mut corrupt_tank_ron = tank_ron.clone();
        corrupt_tank_ron.replace_range(..1, "!");
        let corrupt_bundle = encode_autosave_draft(
            &corrupt_tank_ron,
            Some(&tank_origin),
            tank_draft.pending_text.as_deref(),
        );
        fs::write(&bundle, corrupt_bundle)?;
        assert_eq!(
            load_autosave_in(&dir),
            Some(motor_draft.clone()),
            "invalid internal RON in primary must fall back to valid .bak without rejecting incomplete pending_text"
        );

        // 7. Subsequent successful save replaces with tank (including multiline CRLF text) and cleans .bak.
        save_autosave_in(
            &dir,
            &tank_ron,
            Some(&tank_origin),
            tank_draft.pending_text.as_deref(),
        )?;
        assert_eq!(load_autosave_in(&dir), Some(tank_draft.clone()));
        assert!(!backup.exists());
        assert!(!staging.exists());

        // 7b. Valid target with a truncated .bak: if direct rename fails, both files stay untouched
        // and the valid target remains visible (never displaced to an unreadable slot).
        fs::write(&backup, "clpsim-autosave-v1\nron:999\ntruncated")?;
        let res = save_autosave_with(
            &dir,
            &motor_ron,
            Some(&motor_origin),
            motor_draft.pending_text.as_deref(),
            |from, to| {
                if from == staging && to == bundle {
                    return Err(io::Error::new(io::ErrorKind::AlreadyExists, "exists"));
                }
                fs::rename(from, to)
            },
        );
        assert!(res.is_err());
        assert!(bundle.is_file());
        assert!(backup.is_file());
        assert!(!staging.exists());
        assert_eq!(load_autosave_in(&dir), Some(tank_draft.clone()));

        // 7c. Valid newer target (tank) with a valid older .bak (motor): if direct rename fails,
        // both files stay untouched and load_autosave_in still returns the newer tank draft.
        let motor_bundle = encode_autosave_draft(
            &motor_ron,
            Some(&motor_origin),
            motor_draft.pending_text.as_deref(),
        );
        fs::write(&backup, motor_bundle)?;
        let res = save_autosave_with(
            &dir,
            &motor_ron,
            Some(&motor_origin),
            motor_draft.pending_text.as_deref(),
            |from, to| {
                if from == staging && to == bundle {
                    return Err(io::Error::new(io::ErrorKind::AlreadyExists, "exists"));
                }
                fs::rename(from, to)
            },
        );
        assert!(res.is_err());
        assert!(bundle.is_file());
        assert!(backup.is_file());
        assert!(!staging.exists());
        assert_eq!(load_autosave_in(&dir), Some(tank_draft));
        let _ = fs::remove_file(&backup);

        // 8. Empty pending_text (Some("")) stays distinct from None.
        save_autosave_in(&dir, &tank_ron, None, Some(""))?;
        assert_eq!(
            load_autosave_in(&dir),
            Some(SessionDraft {
                ron: tank_ron.clone(),
                origin: None,
                pending_text: Some(String::new()),
            })
        );
        save_autosave_in(&dir, &tank_ron, None, None)?;
        assert_eq!(
            load_autosave_in(&dir),
            Some(SessionDraft {
                ron: tank_ron,
                origin: None,
                pending_text: None,
            })
        );

        clear_autosave_in(&dir);
        assert_eq!(load_autosave_in(&dir), None);
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
