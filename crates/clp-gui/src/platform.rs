//! Native dialogs, app directories, and lightweight session persistence.
use clp_profiles::Profile;
use clp_scenario::Project;
use clp_scenario::lesson::LessonReport;
use clp_scenario::progress::{AttemptResult, ProgressEntry, ProgressStore, StudentProgress};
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

use crate::style::AppTheme;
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
/// This is the compatibility view for the current screens; the versioned
/// [`StudentProgress`] model is the storage format and supports attempts, dates
/// and hints.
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

    /// Records one declarative `Validar Solução` attempt through the official
    /// [`StudentProgress::record_lesson_validation`] and refreshes this
    /// best-stars view; returns whether the best stars improved.
    pub fn record_lesson_validation(&mut self, lesson_id: &str, report: &LessonReport) -> bool {
        let before = self.stars.get(lesson_id).copied().unwrap_or(0);
        let mut student = StudentProgress::from(&*self);
        if student
            .record_lesson_validation(lesson_id, report, 0)
            .is_err()
        {
            return false;
        }
        let updated = Self::from(&student);
        let improved = updated.stars.get(lesson_id).copied().unwrap_or(0) > before;
        *self = updated;
        improved
    }
}

impl From<&StudentProgress> for Progress {
    fn from(student: &StudentProgress) -> Self {
        let stars = student
            .lessons
            .iter()
            .filter_map(|(id, entry)| {
                entry
                    .best_result
                    .filter(|result| result.passed && result.stars > 0)
                    .map(|result| (id.clone(), result.stars))
            })
            .collect();
        let challenges = student
            .challenges
            .iter()
            .filter_map(|(id, entry)| {
                entry
                    .best_result
                    .filter(|result| result.passed && result.stars > 0)
                    .map(|result| (id.clone(), result.stars))
            })
            .collect();
        Self {
            stars,
            challenges,
            hunt_best: student.hunt_best,
        }
    }
}

impl From<&Progress> for StudentProgress {
    fn from(progress: &Progress) -> Self {
        let mut student = Self {
            hunt_best: progress.hunt_best,
            ..Self::default()
        };
        for (id, &stars) in &progress.stars {
            if stars > 0 {
                student.lessons.insert(
                    id.clone(),
                    ProgressEntry {
                        attempts: 1,
                        best_result: Some(AttemptResult::from_legacy_stars(stars)),
                        last_attempt_ms: None,
                        completed_at_ms: None,
                        hints_used: 0,
                    },
                );
            }
        }
        for (id, &stars) in &progress.challenges {
            if stars > 0 {
                student.challenges.insert(
                    id.clone(),
                    ProgressEntry {
                        attempts: 1,
                        best_result: Some(AttemptResult::from_legacy_stars(stars)),
                        last_attempt_ms: None,
                        completed_at_ms: None,
                        hints_used: 0,
                    },
                );
            }
        }
        student
    }
}

fn merge_legacy_entry(entries: &mut BTreeMap<String, ProgressEntry>, id: &str, stars: u8) {
    if stars == 0 {
        return;
    }
    let entry = entries.entry(id.to_owned()).or_default();
    let current = entry
        .best_result
        .filter(|result| result.passed)
        .map_or(0, |result| result.stars);
    if stars > current {
        if entry.attempts == 0 {
            entry.attempts = 1;
        } else if entry.best_result.is_some() {
            entry.attempts = entry.attempts.saturating_add(1);
        } else {
            entry.attempts = entry.attempts.max(1);
        }
        entry.best_result = Some(AttemptResult::from_legacy_stars(stars));
        entry.hints_used = 0;
    } else if entry.attempts == 0 {
        entry.attempts = 1;
        entry.best_result = Some(AttemptResult::from_legacy_stars(stars));
    }
}

/// Merges the old stars view without erasing richer attempts/dates/hints when
/// the stars did not change.
fn merge_legacy_view(student: &mut StudentProgress, legacy: &Progress) {
    for (id, &stars) in &legacy.stars {
        merge_legacy_entry(&mut student.lessons, id, stars);
    }
    for (id, &stars) in &legacy.challenges {
        merge_legacy_entry(&mut student.challenges, id, stars);
    }
    student.hunt_best = student.hunt_best.max(legacy.hunt_best);
}

/// Desktop file slot: `progress.txt` in the user's data directory. The same
/// slot held the legacy text format, so loading migrates it in memory and the
/// next save writes the versioned format.
struct DataDirProgressStore<'a> {
    dir: &'a Path,
}

impl ProgressStore for DataDirProgressStore<'_> {
    fn load(&self) -> clp_scenario::Result<Option<String>> {
        let path = self.dir.join("progress.txt");
        match fs::read_to_string(&path) {
            Ok(text) => Ok(Some(text)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let backup = sibling_with_suffix(&path, ".bak");
                match fs::read_to_string(&backup) {
                    Ok(text) => Ok(Some(text)),
                    Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
                    Err(source) => Err(clp_scenario::Error::File {
                        path: backup,
                        source,
                    }),
                }
            }
            Err(source) => Err(clp_scenario::Error::File { path, source }),
        }
    }

    fn save(&mut self, encoded: &str) -> clp_scenario::Result<()> {
        fs::create_dir_all(self.dir).map_err(|source| clp_scenario::Error::File {
            path: self.dir.to_owned(),
            source,
        })?;
        let path = self.dir.join("progress.txt");
        write_atomic(&path, encoded).map_err(|source| clp_scenario::Error::File { path, source })
    }
}

#[cfg(target_arch = "wasm32")]
struct WebProgressStore;

#[cfg(target_arch = "wasm32")]
impl ProgressStore for WebProgressStore {
    fn load(&self) -> clp_scenario::Result<Option<String>> {
        Ok(web::read(web::PROGRESS_KEY))
    }

    fn save(&mut self, encoded: &str) -> clp_scenario::Result<()> {
        web::write(web::PROGRESS_KEY, encoded).map_err(|source| {
            clp_scenario::Error::Progress(format!(
                "não foi possível salvar o progresso no navegador: {source}"
            ))
        })
    }
}

/// Versioned student progress in the user's data directory (desktop) or
/// `localStorage` (wasm). Returns a clear error for corrupt or future files.
pub fn load_student_progress() -> clp_scenario::Result<StudentProgress> {
    if let Some(dir) = data_dir() {
        return load_student_progress_in(&dir);
    }
    #[cfg(target_arch = "wasm32")]
    {
        StudentProgress::load_from(&WebProgressStore)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Ok(StudentProgress::default())
    }
}

pub fn save_student_progress(progress: &StudentProgress) -> clp_scenario::Result<()> {
    if let Some(dir) = data_dir() {
        return save_student_progress_in(&dir, progress);
    }
    #[cfg(target_arch = "wasm32")]
    {
        // Another tab may have improved other lessons since this tab loaded.
        let mut store = WebProgressStore;
        let mut merged = StudentProgress::load_from(&store)?;
        merged.merge_best(progress);
        merged.save_to(&mut store)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Ok(())
    }
}

pub(crate) fn load_student_progress_in(dir: &Path) -> clp_scenario::Result<StudentProgress> {
    StudentProgress::load_from(&DataDirProgressStore { dir })
}

pub(crate) fn save_student_progress_in(
    dir: &Path,
    progress: &StudentProgress,
) -> clp_scenario::Result<()> {
    let store = DataDirProgressStore { dir };
    if store.load()?.is_some() {
        // Never overwrite a corrupt or future-version file on save.
        StudentProgress::load_from(&store)?;
    }
    let mut store = DataDirProgressStore { dir };
    progress.save_to(&mut store)
}

pub fn load_progress() -> Progress {
    let student = load_student_progress().unwrap_or_default();
    Progress::from(&student)
}

pub fn save_progress(progress: &Progress) -> io::Result<()> {
    let mut student =
        load_student_progress().map_err(|error| io::Error::other(error.to_string()))?;
    merge_legacy_view(&mut student, progress);
    save_student_progress(&student).map_err(|error| io::Error::other(error.to_string()))
}

/// Wall-clock milliseconds for progress timestamps: Unix epoch on desktop and
/// the browser's performance clock on wasm (which does not panic without a host
/// clock).
pub fn now_ms() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis().min(u128::from(u64::MAX)) as u64)
            .unwrap_or(0)
    }
    #[cfg(target_arch = "wasm32")]
    {
        eframe::web_sys::window()
            .and_then(|window| window.performance())
            .map_or(0, |performance| performance.now() as u64)
    }
}

/// Records a declarative `Validar Solução` attempt in the versioned student
/// progress ([`StudentProgress::record_lesson_validation`], including attempts,
/// dates, hints and checks) and returns the updated best-stars view.
pub fn save_lesson_validation(
    lesson_id: &str,
    report: &LessonReport,
    at_ms: u64,
) -> io::Result<Progress> {
    let mut student =
        load_student_progress().map_err(|error| io::Error::other(error.to_string()))?;
    student
        .record_lesson_validation(lesson_id, report, at_ms)
        .map_err(|error| io::Error::other(error.to_string()))?;
    save_student_progress(&student).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(Progress::from(&student))
}

#[cfg(test)]
pub(crate) fn load_progress_in(dir: &Path) -> Progress {
    let student = load_student_progress_in(dir).unwrap_or_default();
    Progress::from(&student)
}

#[cfg(test)]
pub(crate) fn save_progress_in(dir: &Path, progress: &Progress) -> std::io::Result<()> {
    let mut student =
        load_student_progress_in(dir).map_err(|error| io::Error::other(error.to_string()))?;
    merge_legacy_view(&mut student, progress);
    save_student_progress_in(dir, &student).map_err(|error| io::Error::other(error.to_string()))
}

#[cfg(test)]
fn encode_progress(progress: &Progress) -> String {
    StudentProgress::from(progress).to_ron().unwrap_or_default()
}

/// A fresh load starts from zero. A running tab keeps the best results from both sessions.
#[cfg(test)]
fn merge_progress(mut progress: Progress, text: &str) -> Progress {
    let Ok(student) = StudentProgress::parse(text) else {
        return progress;
    };
    let other = Progress::from(&student);
    for (id, stars) in other.stars {
        progress.record_stars(&id, stars);
    }
    for (id, stars) in other.challenges {
        progress.record_challenge(&id, stars);
    }
    progress.record_hunt(other.hunt_best);
    progress
}

fn sibling_with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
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

pub fn save_theme(theme: AppTheme) {
    if let Some(config) = config_dir() {
        save_theme_in(&config, theme);
    }
}

pub fn load_theme() -> Option<AppTheme> {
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

fn save_theme_in(config: &Path, theme: AppTheme) {
    if fs::create_dir_all(config).is_err() {
        return;
    }
    let _ = fs::write(config.join("theme"), theme_tag(theme));
}

pub(crate) fn theme_tag(theme: AppTheme) -> &'static str {
    theme.tag()
}

fn load_theme_in(config: &Path) -> Option<AppTheme> {
    parse_theme(&fs::read_to_string(config.join("theme")).ok()?)
}

pub(crate) fn parse_theme(tag: &str) -> Option<AppTheme> {
    AppTheme::parse(tag)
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
    fn progress_view_records_declarative_lesson_validation()
    -> Result<(), Box<dyn std::error::Error>> {
        let spec = clp_scenario::lesson::find("mini_motor")
            .ok_or("missing mini_motor")?
            .spec()?;
        let solution = spec.solution()?;
        let three = spec.validate_solution(&solution)?;
        assert_eq!(three.stars, 3);
        let mut view = Progress::default();
        assert!(view.record_lesson_validation("mini_motor", &three));
        assert_eq!(view.stars.get("mini_motor"), Some(&3));

        let hinted = spec.validate_solution_with_hints(&solution, 1)?;
        assert_eq!(hinted.stars, 2);
        assert!(!view.record_lesson_validation("mini_motor", &hinted));
        assert_eq!(view.stars.get("mini_motor"), Some(&3));

        let mut broken = solution.clone();
        broken.program = "NO(NAO_EXISTE) COIL(KM)".parse()?;
        let failing = spec.validate_solution(&broken)?;
        assert!(!failing.passed());
        assert!(!view.record_lesson_validation("mini_motor", &failing));
        assert_eq!(view.stars.get("mini_motor"), Some(&3));
        assert!(!view.record_lesson_validation("partida_direta", &failing));
        assert!(!view.stars.contains_key("partida_direta"));
        Ok(())
    }

    #[test]
    fn student_progress_file_migrates_legacy_and_rejects_future_version()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = temp_dir("student-progress");
        fs::write(
            dir.join("progress.txt"),
            "lesson:motor=3\nchallenge:reversao=2\nhunt_best=850\n",
        )?;
        let mut progress = load_student_progress_in(&dir)?;
        assert!(progress.lesson_status("motor").completed);
        assert_eq!(
            progress
                .challenge_status("reversao")
                .best_result
                .map(|r| r.stars),
            Some(2)
        );
        assert_eq!(progress.hunt_best, 850);
        assert!(progress.complete_lesson("tank", 2, 1, 100)?);
        save_student_progress_in(&dir, &progress)?;
        let text = fs::read_to_string(dir.join("progress.txt"))?;
        assert!(text.contains("format_version: 1"), "{text}");
        assert_eq!(load_student_progress_in(&dir)?, progress);

        // The current trail/challenge screens keep working through the same file.
        let mut legacy = load_progress_in(&dir);
        assert_eq!(legacy.stars.get("motor"), Some(&3));
        assert_eq!(legacy.stars.get("tank"), Some(&2));
        assert!(legacy.record_stars("gate", 3));
        save_progress_in(&dir, &legacy)?;
        let merged = load_student_progress_in(&dir)?;
        assert!(merged.lesson_status("gate").completed);
        let tank = merged.lesson_status("tank");
        assert_eq!(tank.attempts, 1);
        assert_eq!(tank.completed_at_ms, Some(100));
        assert_eq!(tank.hints_used, 1);

        // A future version is rejected clearly and must not be overwritten.
        let saved = fs::read_to_string(dir.join("progress.txt"))?;
        let future = saved.replace("format_version: 1", "format_version: 99");
        fs::write(dir.join("progress.txt"), &future)?;
        let error = load_student_progress_in(&dir)
            .err()
            .ok_or("expected future version error")?;
        assert!(error.to_string().contains("mais novo"), "{error}");
        assert!(save_student_progress_in(&dir, &merged).is_err());
        assert_eq!(fs::read_to_string(dir.join("progress.txt"))?, future);
        let _ = fs::remove_dir_all(&dir);
        Ok(())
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

        save_theme_in(&dir, AppTheme::Dark);
        assert_eq!(load_theme_in(&dir), Some(AppTheme::Dark));
        save_theme_in(&dir, AppTheme::HighContrast);
        assert_eq!(load_theme_in(&dir), Some(AppTheme::HighContrast));
        save_theme_in(&dir, AppTheme::System);
        assert_eq!(load_theme_in(&dir), Some(AppTheme::System));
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
