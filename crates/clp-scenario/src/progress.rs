//! Versioned student progress: lessons/challenges by stable id, attempts,
//! best result, completion dates and hints used, with legacy migration,
//! F5 report converters and local storage behind a small trait.
use super::challenge::{CHALLENGES, Outcome};
use super::lesson::LessonReport;
use super::runner::Report;
use super::{Error, LESSONS, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

/// Version written to storage and accepted by [`StudentProgress::parse`].
pub const PROGRESS_FORMAT_VERSION: u32 = 1;

/// Compact result of one validation attempt, independent of the compiler's
/// full report. `stars` is clamped to 0..=3 in constructors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttemptResult {
    pub passed: bool,
    pub stars: u8,
    #[serde(default)]
    pub checks_passed: u32,
    #[serde(default)]
    pub checks_total: u32,
}

impl AttemptResult {
    pub fn new(passed: bool, stars: u8) -> Self {
        Self {
            passed,
            stars: stars.min(3),
            checks_passed: 0,
            checks_total: 0,
        }
    }

    /// Summary of a lesson/scenario [`Report`]; `stars` comes from the caller's
    /// grading rule (for the current GUI, the exercise star award).
    pub fn from_report(report: &Report, stars: u8) -> Self {
        let checks_total = report.checks.len();
        let checks_passed = report.checks.iter().filter(|check| check.passed).count();
        Self {
            passed: checks_total > 0 && report.passed(),
            stars: stars.min(3),
            checks_passed: to_u32(checks_passed),
            checks_total: to_u32(checks_total),
        }
    }

    /// Summary of a challenge [`Outcome`].
    pub fn from_challenge(outcome: &Outcome) -> Self {
        let checks_total = outcome.requirements.len();
        let checks_passed = outcome
            .requirements
            .iter()
            .filter(|requirement| requirement.passed)
            .count();
        Self {
            passed: outcome.solved(),
            stars: outcome.stars.min(3),
            checks_passed: to_u32(checks_passed),
            checks_total: to_u32(checks_total),
        }
    }

    /// Summary of a declarative F5 lesson validation [`LessonReport`].
    pub fn from_lesson_report(report: &LessonReport) -> Self {
        Self {
            passed: report.passed(),
            stars: report.stars.min(3),
            checks_passed: report.checks_passed,
            checks_total: report.checks_total,
        }
    }

    pub fn from_legacy_stars(stars: u8) -> Self {
        Self {
            passed: stars > 0,
            stars: stars.min(3),
            checks_passed: 0,
            checks_total: 0,
        }
    }

    fn validate(self, path: &str) -> Result<()> {
        if self.stars > 3 {
            return Err(Error::Progress(format!(
                "{path}: stars {} fora de 0..=3",
                self.stars
            )));
        }
        if self.checks_total == 0 {
            if self.checks_passed != 0 {
                return Err(Error::Progress(format!(
                    "{path}: checks_passed sem checks_total"
                )));
            }
        } else if self.checks_passed > self.checks_total {
            return Err(Error::Progress(format!(
                "{path}: checks_passed {} excede checks_total {}",
                self.checks_passed, self.checks_total
            )));
        }
        Ok(())
    }

    fn rank(self) -> (bool, u8, u32, u32) {
        (
            self.passed,
            self.stars,
            self.checks_passed,
            self.checks_total,
        )
    }

    fn better_than(self, other: Self) -> bool {
        self.rank() > other.rank()
    }
}

fn to_u32(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// Per-lesson or per-challenge progress, keyed by the stable id.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgressEntry {
    #[serde(default)]
    pub attempts: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best_result: Option<AttemptResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_attempt_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at_ms: Option<u64>,
    #[serde(default)]
    pub hints_used: u32,
}

impl ProgressEntry {
    pub fn completed(&self) -> bool {
        self.best_result.is_some_and(|result| result.passed)
    }

    pub fn stars(&self) -> u8 {
        self.best_result.map_or(0, |result| result.stars)
    }

    fn validate(&self, path: &str) -> Result<()> {
        if self.attempts == 0 {
            return Err(Error::Progress(format!(
                "{path}: entrada de progresso sem tentativas"
            )));
        }
        if let Some(result) = self.best_result {
            result.validate(&format!("{path}: best_result"))?;
        }
        if self.completed_at_ms.is_some() && !self.completed() {
            return Err(Error::Progress(format!(
                "{path}: completed_at_ms sem resultado aprovado"
            )));
        }
        if let Some(completed_at) = self.completed_at_ms
            && let Some(last_attempt) = self.last_attempt_ms
            && completed_at > last_attempt
        {
            return Err(Error::Progress(format!(
                "{path}: completed_at_ms posterior à última tentativa"
            )));
        }
        Ok(())
    }

    /// Records one attempt, keeping the best result (and, on ties, fewer hints).
    /// Returns true when the best result/completion changed.
    fn record(&mut self, result: AttemptResult, hints_used: u32, at_ms: u64) -> bool {
        self.attempts = self.attempts.saturating_add(1);
        self.last_attempt_ms = Some(at_ms);
        let improved = match self.best_result {
            Some(best) => {
                result.better_than(best) || (result == best && hints_used < self.hints_used)
            }
            None => true,
        };
        if improved {
            self.best_result = Some(result);
            self.hints_used = hints_used;
        }
        if result.passed && self.completed_at_ms.is_none() {
            self.completed_at_ms = Some(at_ms);
            true
        } else {
            improved
        }
    }

    fn merge(&mut self, other: &Self) {
        if other.attempts == 0 && other.best_result.is_none() {
            return;
        }
        self.attempts = self.attempts.max(other.attempts);
        match (self.best_result, other.best_result) {
            (None, Some(result)) => {
                self.best_result = Some(result);
                self.hints_used = other.hints_used;
            }
            (Some(mine), Some(theirs))
                if theirs.better_than(mine)
                    || (theirs == mine && other.hints_used < self.hints_used) =>
            {
                self.best_result = Some(theirs);
                self.hints_used = other.hints_used;
            }
            _ => {}
        }
        self.last_attempt_ms = match (self.last_attempt_ms, other.last_attempt_ms) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        self.completed_at_ms = match (self.completed_at_ms, other.completed_at_ms) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
    }
}

/// Read-only status for one lesson, challenge or trail item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgressStatus {
    pub id: String,
    pub completed: bool,
    pub attempts: u32,
    pub best_result: Option<AttemptResult>,
    pub last_attempt_ms: Option<u64>,
    pub completed_at_ms: Option<u64>,
    pub hints_used: u32,
}

impl ProgressStatus {
    fn from_entry(id: &str, entry: Option<&ProgressEntry>) -> Self {
        match entry {
            Some(entry) => Self {
                id: id.to_owned(),
                completed: entry.completed(),
                attempts: entry.attempts,
                best_result: entry.best_result,
                last_attempt_ms: entry.last_attempt_ms,
                completed_at_ms: entry.completed_at_ms,
                hints_used: entry.hints_used,
            },
            None => Self {
                id: id.to_owned(),
                completed: false,
                attempts: 0,
                best_result: None,
                last_attempt_ms: None,
                completed_at_ms: None,
                hints_used: 0,
            },
        }
    }
}

/// Complete data view for the lesson trail and challenges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrailProgress {
    /// Bundled lessons in trail order, followed by any extra stored ids.
    pub lessons: Vec<ProgressStatus>,
    /// Bundled challenges in catalog order, followed by any extra stored ids.
    pub challenges: Vec<ProgressStatus>,
    pub completed_lessons: usize,
    pub total_lessons: usize,
    pub completed_challenges: usize,
    pub total_challenges: usize,
    pub total_stars: u32,
    pub hunt_best: u32,
}

/// Versioned student progress model. Lesson and challenge keys are the stable
/// ids (`Lesson.id` / `Challenge.id`; the F5 lesson format will keep the same
/// string key). Dates are Unix milliseconds passed by the caller.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StudentProgress {
    #[serde(default)]
    pub lessons: BTreeMap<String, ProgressEntry>,
    #[serde(default)]
    pub challenges: BTreeMap<String, ProgressEntry>,
    #[serde(default)]
    pub hunt_best: u32,
}

#[derive(Serialize)]
struct VersionedOut<'a> {
    format_version: u32,
    lessons: &'a BTreeMap<String, ProgressEntry>,
    challenges: &'a BTreeMap<String, ProgressEntry>,
    hunt_best: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VersionedIn {
    format_version: u32,
    #[serde(default)]
    lessons: BTreeMap<String, ProgressEntry>,
    #[serde(default)]
    challenges: BTreeMap<String, ProgressEntry>,
    #[serde(default)]
    hunt_best: u32,
}

impl StudentProgress {
    /// Parses the versioned RON storage or the legacy `key=value` text
    /// (`lesson:<id>=<stars>`, `challenge:<id>=<stars>`, `hunt_best=<score>`).
    pub fn parse(source: &str) -> Result<Self> {
        if source.trim().is_empty() {
            return Err(Error::Progress("o arquivo está vazio".into()));
        }
        if source.trim_start().starts_with('(') {
            Self::parse_versioned(source)
        } else {
            Self::parse_legacy(source)
        }
    }

    fn parse_versioned(source: &str) -> Result<Self> {
        let value: ron::Value = ron::from_str(source)
            .map_err(|error| Error::Progress(super::ron_error::describe(source, &error)))?;
        let ron::Value::Map(map) = &value else {
            return Err(Error::Progress(
                "era esperada uma estrutura com 'format_version', 'lessons' e 'challenges'".into(),
            ));
        };
        let key = ron::Value::String("format_version".into());
        let Some(raw_version) = map.get(&key) else {
            return Err(Error::Progress(format!(
                "falta o campo 'format_version' (versão atual {PROGRESS_FORMAT_VERSION})"
            )));
        };
        let version: u32 = raw_version.clone().into_rust().map_err(|_| {
            Error::Progress(format!(
                "campo 'format_version' inválido: esperado um número inteiro positivo (versão atual {PROGRESS_FORMAT_VERSION})"
            ))
        })?;
        if version > PROGRESS_FORMAT_VERSION {
            return Err(Error::Progress(format!(
                "format_version {version} é mais novo que o suportado (versão atual {PROGRESS_FORMAT_VERSION}); atualize o clpsim para abrir este progresso"
            )));
        }
        if version != PROGRESS_FORMAT_VERSION {
            return Err(Error::Progress(format!(
                "format_version {version} não é suportado (versão atual {PROGRESS_FORMAT_VERSION})"
            )));
        }
        let file: VersionedIn = ron::from_str(source)
            .map_err(|error| Error::Progress(super::ron_error::describe(source, &error)))?;
        if file.format_version != version {
            return Err(Error::Progress(format!(
                "format_version {} não confere com a versão lida ({version})",
                file.format_version
            )));
        }
        let progress = Self {
            lessons: file.lessons,
            challenges: file.challenges,
            hunt_best: file.hunt_best,
        };
        progress.validate()?;
        Ok(progress)
    }

    fn parse_legacy(source: &str) -> Result<Self> {
        let mut progress = Self::default();
        for (index, raw) in source.lines().enumerate() {
            let line_number = index + 1;
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(rest) = line.strip_prefix("hunt_best=") {
                let score: u32 = rest.trim().parse().map_err(|_| {
                    Error::Progress(format!(
                        "linha {line_number}: hunt_best inválido '{}'",
                        rest.trim()
                    ))
                })?;
                progress.hunt_best = progress.hunt_best.max(score);
            } else if let Some((map_name, rest)) = line
                .strip_prefix("lesson:")
                .map(|rest| (&mut progress.lessons, rest))
                .or_else(|| {
                    line.strip_prefix("challenge:")
                        .map(|rest| (&mut progress.challenges, rest))
                })
            {
                let (id, value) = rest.rsplit_once('=').ok_or_else(|| {
                    Error::Progress(format!(
                        "linha {line_number}: esperado '<id>=<estrelas>' em {line}"
                    ))
                })?;
                let id = id.trim();
                if id.is_empty() {
                    return Err(Error::Progress(format!(
                        "linha {line_number}: id vazio no progresso antigo"
                    )));
                }
                let stars: u8 = value.trim().parse().map_err(|_| {
                    Error::Progress(format!(
                        "linha {line_number}: estrelas inválidas '{}' para '{id}'",
                        value.trim()
                    ))
                })?;
                if stars > 3 {
                    return Err(Error::Progress(format!(
                        "linha {line_number}: estrelas {stars} fora de 0..=3 para '{id}'"
                    )));
                }
                if stars == 0 {
                    continue;
                }
                let entry = map_name.entry(id.to_owned()).or_default();
                entry.attempts = entry.attempts.saturating_add(1);
                let result = AttemptResult::from_legacy_stars(stars);
                if entry.best_result.is_none_or(|old| result.better_than(old)) {
                    entry.best_result = Some(result);
                }
            } else {
                return Err(Error::Progress(format!(
                    "linha {line_number}: linha desconhecida no progresso antigo: '{line}'"
                )));
            }
        }
        progress.validate()?;
        Ok(progress)
    }

    /// Serializes the versioned RON file with `format_version`.
    pub fn to_ron(&self) -> Result<String> {
        ron::ser::to_string_pretty(
            &VersionedOut {
                format_version: PROGRESS_FORMAT_VERSION,
                lessons: &self.lessons,
                challenges: &self.challenges,
                hunt_best: self.hunt_best,
            },
            ron::ser::PrettyConfig::default().new_line("\n"),
        )
        .map_err(|error| Error::Progress(error.to_string()))
    }

    /// Loads and migrates from a storage slot; missing data starts empty.
    pub fn load_from<S: ProgressStore + ?Sized>(store: &S) -> Result<Self> {
        match store.load()? {
            Some(source) => Self::parse(&source),
            None => Ok(Self::default()),
        }
    }

    /// Saves the versioned model through a storage slot.
    pub fn save_to<S: ProgressStore + ?Sized>(&self, store: &mut S) -> Result<()> {
        store.save(&self.to_ron()?)
    }

    fn validate(&self) -> Result<()> {
        for (id, entry) in &self.lessons {
            validate_key("Aula", id)?;
            entry.validate(&format!("Aula '{id}'"))?;
        }
        for (id, entry) in &self.challenges {
            validate_key("Desafio", id)?;
            entry.validate(&format!("Desafio '{id}'"))?;
        }
        Ok(())
    }

    /// Records one lesson attempt. Returns true when the best result or first
    /// completion changed; attempts and last-attempt date always advance.
    pub fn record_lesson_attempt(
        &mut self,
        lesson_id: &str,
        result: AttemptResult,
        hints_used: u32,
        at_ms: u64,
    ) -> Result<bool> {
        validate_key("Aula", lesson_id)?;
        result.validate("resultado")?;
        let entry = self.lessons.entry(lesson_id.to_owned()).or_default();
        Ok(entry.record(result, hints_used, at_ms))
    }

    /// Convenience for the current lesson validation result (`Report`).
    pub fn record_lesson_report(
        &mut self,
        lesson_id: &str,
        report: &Report,
        stars: u8,
        hints_used: u32,
        at_ms: u64,
    ) -> Result<bool> {
        self.record_lesson_attempt(
            lesson_id,
            AttemptResult::from_report(report, stars),
            hints_used,
            at_ms,
        )
    }

    /// Records one `Validar Solução` attempt from a declarative F5 lesson report.
    pub fn record_lesson_validation(
        &mut self,
        lesson_id: &str,
        report: &LessonReport,
        at_ms: u64,
    ) -> Result<bool> {
        self.record_lesson_attempt(
            lesson_id,
            AttemptResult::from_lesson_report(report),
            report.hints_used,
            at_ms,
        )
    }

    /// Marks a lesson completed with a passing result (GUI shortcut).
    pub fn complete_lesson(
        &mut self,
        lesson_id: &str,
        stars: u8,
        hints_used: u32,
        at_ms: u64,
    ) -> Result<bool> {
        self.record_lesson_attempt(
            lesson_id,
            AttemptResult::new(true, stars),
            hints_used,
            at_ms,
        )
    }

    /// Records one challenge attempt.
    pub fn record_challenge_attempt(
        &mut self,
        challenge_id: &str,
        result: AttemptResult,
        hints_used: u32,
        at_ms: u64,
    ) -> Result<bool> {
        validate_key("Desafio", challenge_id)?;
        result.validate("resultado")?;
        let entry = self.challenges.entry(challenge_id.to_owned()).or_default();
        Ok(entry.record(result, hints_used, at_ms))
    }

    /// Convenience for `Challenge::grade`'s [`Outcome`].
    pub fn record_challenge_outcome(
        &mut self,
        challenge_id: &str,
        outcome: &Outcome,
        hints_used: u32,
        at_ms: u64,
    ) -> Result<bool> {
        self.record_challenge_attempt(
            challenge_id,
            AttemptResult::from_challenge(outcome),
            hints_used,
            at_ms,
        )
    }

    /// Marks a challenge completed with a passing result.
    pub fn complete_challenge(
        &mut self,
        challenge_id: &str,
        stars: u8,
        hints_used: u32,
        at_ms: u64,
    ) -> Result<bool> {
        self.record_challenge_attempt(
            challenge_id,
            AttemptResult::new(true, stars),
            hints_used,
            at_ms,
        )
    }

    /// Keeps the highest fault-hunt score.
    pub fn record_hunt_score(&mut self, score: u32) -> bool {
        if score > self.hunt_best {
            self.hunt_best = score;
            true
        } else {
            false
        }
    }

    pub fn lesson_status(&self, lesson_id: &str) -> ProgressStatus {
        ProgressStatus::from_entry(lesson_id, self.lessons.get(lesson_id))
    }

    pub fn challenge_status(&self, challenge_id: &str) -> ProgressStatus {
        ProgressStatus::from_entry(challenge_id, self.challenges.get(challenge_id))
    }

    /// Lists the trail in bundled lesson order plus any extra stored ids, with
    /// totals and the same view for challenges.
    pub fn trail_progress(&self) -> TrailProgress {
        let lessons = ordered_statuses(LESSONS.iter().map(|lesson| lesson.id), &self.lessons);
        let challenges = ordered_statuses(
            CHALLENGES.iter().map(|challenge| challenge.id),
            &self.challenges,
        );
        let completed_lessons = lessons.iter().filter(|status| status.completed).count();
        let completed_challenges = challenges.iter().filter(|status| status.completed).count();
        let total_stars = lessons
            .iter()
            .chain(challenges.iter())
            .filter(|status| status.completed)
            .map(|status| u32::from(status.best_result.map_or(0, |result| result.stars)))
            .sum();
        TrailProgress {
            completed_lessons,
            total_lessons: lessons.len(),
            completed_challenges,
            total_challenges: challenges.len(),
            total_stars,
            hunt_best: self.hunt_best,
            lessons,
            challenges,
        }
    }

    /// Merges another progress state keeping the best result per entry and the
    /// earliest completion, latest attempt and highest hunt score.
    pub fn merge_best(&mut self, other: &Self) {
        for (id, entry) in &other.lessons {
            self.lessons.entry(id.clone()).or_default().merge(entry);
        }
        for (id, entry) in &other.challenges {
            self.challenges.entry(id.clone()).or_default().merge(entry);
        }
        self.hunt_best = self.hunt_best.max(other.hunt_best);
    }
}

fn validate_key(kind: &str, id: &str) -> Result<()> {
    if id.trim().is_empty() || id != id.trim() {
        return Err(Error::Progress(format!(
            "{kind}: id estável inválido '{}'",
            id
        )));
    }
    Ok(())
}

fn ordered_statuses<'a>(
    known: impl Iterator<Item = &'a str>,
    entries: &BTreeMap<String, ProgressEntry>,
) -> Vec<ProgressStatus> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for id in known {
        seen.insert(id.to_owned());
        out.push(ProgressStatus::from_entry(id, entries.get(id)));
    }
    for (id, entry) in entries {
        if !seen.contains(id) {
            out.push(ProgressStatus::from_entry(id, Some(entry)));
        }
    }
    out
}

/// Simple storage slot for progress text (memory in tests, a file on desktop
/// and `localStorage` in the browser).
pub trait ProgressStore {
    fn load(&self) -> Result<Option<String>>;
    fn save(&mut self, encoded: &str) -> Result<()>;
}

/// In-memory slot for tests and embedders.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryProgressStore {
    text: Option<String>,
}

impl MemoryProgressStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_text(text: impl Into<String>) -> Self {
        Self {
            text: Some(text.into()),
        }
    }

    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }
}

impl ProgressStore for MemoryProgressStore {
    fn load(&self) -> Result<Option<String>> {
        Ok(self.text.clone())
    }

    fn save(&mut self, encoded: &str) -> Result<()> {
        self.text = Some(encoded.to_owned());
        Ok(())
    }
}

/// Desktop file slot. The caller chooses the user data directory file; writes
/// use the same atomic replacement as other app files.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileProgressStore {
    path: PathBuf,
}

#[cfg(not(target_arch = "wasm32"))]
impl FileProgressStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl ProgressStore for FileProgressStore {
    fn load(&self) -> Result<Option<String>> {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => Ok(Some(text)),
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(Error::File {
                path: self.path.clone(),
                source,
            }),
        }
    }

    fn save(&mut self, encoded: &str) -> Result<()> {
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|source| Error::File {
                path: parent.to_owned(),
                source,
            })?;
        }
        super::save_text(&self.path, encoded)
    }
}
