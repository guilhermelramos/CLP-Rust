//! F6: versioned student progress, migration from legacy text, future-version
//! errors and in-memory/file storage.
use clp_scenario::challenge::{CHALLENGES, Outcome, RequirementResult};
use clp_scenario::progress::{
    AttemptResult, FileProgressStore, MemoryProgressStore, PROGRESS_FORMAT_VERSION, ProgressStore,
    StudentProgress,
};
use clp_scenario::{LESSONS, verify};
use std::error::Error as StdError;

type Result<T = ()> = std::result::Result<T, Box<dyn StdError>>;

fn outcome(passed: bool, stars: u8) -> Outcome {
    Outcome {
        requirements: vec![
            RequirementResult {
                text: "primeiro".into(),
                passed,
                failed_at_ms: (!passed).then_some(120),
            },
            RequirementResult {
                text: "segundo".into(),
                passed,
                failed_at_ms: None,
            },
        ],
        error: None,
        instructions: 6,
        duplicate_coils: 0,
        stars,
        feedback: String::new(),
    }
}

#[test]
fn attempts_best_result_dates_hints_and_roundtrip() -> Result {
    let project = LESSONS
        .iter()
        .find(|lesson| lesson.id == "motor")
        .ok_or("motor lesson missing")?
        .project()?;
    let report = verify(&project)?;
    assert!(report.passed());
    let total_checks = report.checks.len();

    let mut progress = StudentProgress::default();
    let status = progress.lesson_status("motor");
    assert!(!status.completed);
    assert_eq!(status.attempts, 0);
    assert!(status.best_result.is_none());

    // First passing attempt completes the lesson.
    assert!(progress.record_lesson_report("motor", &report, 2, 1, 1_000)?);
    let status = progress.lesson_status("motor");
    assert!(status.completed);
    assert_eq!(status.attempts, 1);
    assert_eq!(status.completed_at_ms, Some(1_000));
    assert_eq!(status.last_attempt_ms, Some(1_000));
    assert_eq!(status.hints_used, 1);
    let best = status.best_result.ok_or("missing best result")?;
    assert!(best.passed);
    assert_eq!(best.stars, 2);
    assert_eq!(best.checks_passed, best.checks_total);
    assert_eq!(best.checks_total, u32::try_from(total_checks)?);

    // A later failed attempt advances attempts/date but keeps the best result.
    let failed = AttemptResult {
        passed: false,
        stars: 0,
        checks_passed: 1,
        checks_total: 3,
    };
    assert!(!progress.record_lesson_attempt("motor", failed, 7, 2_000)?);
    let status = progress.lesson_status("motor");
    assert!(status.completed);
    assert_eq!(status.attempts, 2);
    assert_eq!(status.completed_at_ms, Some(1_000));
    assert_eq!(status.last_attempt_ms, Some(2_000));
    assert_eq!(status.hints_used, 1);
    assert_eq!(status.best_result.map(|result| result.stars), Some(2));

    // A better attempt updates the best result while keeping the first completion date.
    let better = AttemptResult {
        passed: true,
        stars: 3,
        checks_passed: 6,
        checks_total: 6,
    };
    assert!(progress.record_lesson_attempt("motor", better, 2, 3_000)?);
    let status = progress.lesson_status("motor");
    assert_eq!(status.attempts, 3);
    assert_eq!(status.completed_at_ms, Some(1_000));
    assert_eq!(status.last_attempt_ms, Some(3_000));
    assert_eq!(status.best_result.map(|result| result.stars), Some(3));
    assert_eq!(status.hints_used, 2);

    // Same result with fewer hints wins the tie.
    assert!(progress.record_lesson_attempt("motor", better, 0, 4_000)?);
    let status = progress.lesson_status("motor");
    assert_eq!(status.attempts, 4);
    assert_eq!(status.hints_used, 0);
    assert_eq!(status.completed_at_ms, Some(1_000));

    // Challenge outcome conversion and hunt score.
    let challenge = outcome(true, 2);
    assert!(progress.record_challenge_outcome("reversao", &challenge, 1, 5_000)?);
    let status = progress.challenge_status("reversao");
    assert!(status.completed);
    assert_eq!(status.attempts, 1);
    assert_eq!(status.completed_at_ms, Some(5_000));
    assert_eq!(status.hints_used, 1);
    let best = status.best_result.ok_or("missing challenge result")?;
    assert_eq!(best.stars, 2);
    assert_eq!((best.checks_passed, best.checks_total), (2, 2));
    assert!(progress.record_hunt_score(850));
    assert!(!progress.record_hunt_score(400));
    assert_eq!(progress.hunt_best, 850);

    let text = progress.to_ron()?;
    assert!(
        text.contains(&format!("format_version: {PROGRESS_FORMAT_VERSION}")),
        "{text}"
    );
    assert!(text.contains("completed_at_ms: Some(1000)"), "{text}");
    assert_eq!(StudentProgress::parse(&text)?, progress);

    // Memory store keeps the versioned text and loads back the same model.
    let mut store = MemoryProgressStore::new();
    assert_eq!(
        StudentProgress::load_from(&store)?,
        StudentProgress::default()
    );
    progress.save_to(&mut store)?;
    let stored = store.text().ok_or("memory store empty")?;
    assert!(stored.contains("format_version: 1"));
    assert_eq!(StudentProgress::load_from(&store)?, progress);
    Ok(())
}

#[test]
fn trail_lists_bundled_lessons_in_order_and_totals() -> Result {
    let empty = StudentProgress::default();
    let trail = empty.trail_progress();
    assert_eq!(trail.lessons.len(), LESSONS.len());
    assert_eq!(trail.challenges.len(), CHALLENGES.len());
    assert_eq!(trail.lessons[0].id, LESSONS[0].id);
    assert_eq!(trail.total_lessons, LESSONS.len());
    assert_eq!(trail.completed_lessons, 0);
    assert_eq!(trail.completed_challenges, 0);
    assert_eq!(trail.total_stars, 0);

    let mut progress = StudentProgress::default();
    assert!(progress.complete_lesson("tank", 2, 1, 20)?);
    assert!(progress.complete_lesson("motor", 3, 0, 10)?);
    assert!(progress.complete_lesson("extra_lesson", 1, 4, 30)?);
    assert!(progress.complete_challenge("reversao", 3, 0, 40)?);
    assert!(progress.record_hunt_score(500));

    let trail = progress.trail_progress();
    assert_eq!(trail.completed_lessons, 3);
    assert_eq!(trail.total_lessons, LESSONS.len() + 1);
    assert_eq!(trail.lessons[0].id, "motor");
    assert!(trail.lessons[0].completed);
    assert_eq!(trail.lessons[0].completed_at_ms, Some(10));
    assert_eq!(
        trail.lessons.last().map(|s| s.id.as_str()),
        Some("extra_lesson")
    );
    assert_eq!(trail.completed_challenges, 1);
    assert_eq!(trail.total_challenges, CHALLENGES.len());
    assert!(
        trail
            .challenges
            .iter()
            .any(|s| s.id == "reversao" && s.completed)
    );
    assert_eq!(trail.total_stars, 3 + 2 + 1 + 3);
    assert_eq!(trail.hunt_best, 500);
    // Known bundled id absent from storage still appears as not started.
    assert!(
        trail
            .lessons
            .iter()
            .any(|s| s.id == "gate" && !s.completed && s.attempts == 0)
    );
    Ok(())
}

#[test]
fn legacy_progress_text_migrates_without_losing_data() -> Result {
    let legacy = "lesson:motor=3\r\nchallenge:reversao=2\nhunt_best=850\n";
    let progress = StudentProgress::parse(legacy)?;
    let motor = progress.lesson_status("motor");
    assert!(motor.completed);
    assert_eq!(motor.attempts, 1);
    assert_eq!(motor.best_result.map(|result| result.stars), Some(3));
    assert!(motor.completed_at_ms.is_none());
    assert!(motor.last_attempt_ms.is_none());
    assert_eq!(motor.hints_used, 0);
    let challenge = progress.challenge_status("reversao");
    assert!(challenge.completed);
    assert_eq!(challenge.best_result.map(|result| result.stars), Some(2));
    assert_eq!(progress.hunt_best, 850);
    assert_eq!(progress.lessons.len(), 1);
    assert_eq!(progress.challenges.len(), 1);

    let migrated = progress.to_ron()?;
    assert!(migrated.contains("format_version: 1"));
    assert_eq!(StudentProgress::parse(&migrated)?, progress);
    // Duplicate legacy lines keep the better stars and count attempts.
    let duplicates = StudentProgress::parse("lesson:motor=1\nlesson:motor=3\n")?;
    let motor = duplicates.lesson_status("motor");
    assert_eq!(motor.attempts, 2);
    assert_eq!(motor.best_result.map(|result| result.stars), Some(3));
    Ok(())
}

#[test]
fn merge_best_keeps_better_results_and_consistent_dates() -> Result {
    let mut left = StudentProgress::default();
    assert!(left.complete_lesson("motor", 2, 1, 100)?);
    assert!(left.record_lesson_attempt("tank", AttemptResult::new(false, 0), 3, 150)?);
    assert!(left.record_hunt_score(100));
    let mut right = StudentProgress::default();
    assert!(right.complete_lesson("motor", 3, 2, 50)?);
    assert!(right.complete_lesson("tank", 1, 0, 200)?);
    assert!(right.record_hunt_score(200));

    left.merge_best(&right);
    let motor = left.lesson_status("motor");
    assert_eq!(motor.attempts, 1);
    assert_eq!(motor.best_result.map(|result| result.stars), Some(3));
    assert_eq!(motor.hints_used, 2);
    assert_eq!(motor.completed_at_ms, Some(50));
    assert_eq!(motor.last_attempt_ms, Some(100));
    let tank = left.lesson_status("tank");
    assert!(tank.completed);
    assert_eq!(tank.attempts, 1);
    assert_eq!(tank.completed_at_ms, Some(200));
    assert_eq!(tank.last_attempt_ms, Some(200));
    assert_eq!(left.hunt_best, 200);
    // Merging with itself is stable.
    let copy = left.clone();
    left.merge_best(&copy);
    assert_eq!(left, copy);
    Ok(())
}

#[test]
fn corrupt_and_future_progress_files_fail_clearly() -> Result {
    let check = |source: &str, needles: &[&str]| -> Result {
        let error = StudentProgress::parse(source)
            .err()
            .ok_or("expected a progress parse error")?;
        let message = error.to_string();
        assert!(message.starts_with("Progresso inválido: "), "{message}");
        for needle in needles {
            assert!(
                message.contains(needle),
                "expected '{needle}' in: {message}"
            );
        }
        Ok(())
    };

    let valid = StudentProgress::default().to_ron()?;
    check("", &["vazio"])?;
    check("lixo", &["linha 1"])?;
    check("lesson:motor=9", &["estrelas 9", "0..=3"])?;
    check("lesson:motor", &["<id>=<estrelas>"])?;
    let truncated = "(format_version: 1, lessons: {";
    check(truncated, &["Progresso inválido: 1:"])?;
    let future = valid.replace("format_version: 1", "format_version: 99");
    check(
        &future,
        &["format_version 99", "mais novo", "versão atual 1"],
    )?;
    let zero = valid.replace("format_version: 1", "format_version: 0");
    check(&zero, &["format_version 0", "não é suportado"])?;
    let bad_type = valid.replace("format_version: 1", "format_version: \"um\"");
    check(&bad_type, &["format_version", "número inteiro positivo"])?;
    let no_version = valid.replace("format_version: 1,", "");
    check(&no_version, &["format_version"])?;
    let extra = valid.replacen("format_version: 1,", "format_version: 1, extra: 2,", 1);
    check(&extra, &["campo desconhecido 'extra'"])?;
    let bad_stars = valid.replace(
        "lessons: {}",
        "lessons: {\"motor\": (attempts: 1, best_result: Some((passed: true, stars: 7, checks_passed: 0, checks_total: 0)), hints_used: 0)}",
    );
    check(&bad_stars, &["stars 7", "0..=3"])?;

    // A corrupt memory slot reports the same clear error instead of panicking.
    let mut store = MemoryProgressStore::with_text("(format_version: 42,)");
    let error = StudentProgress::load_from(&store)
        .err()
        .ok_or("expected future version error")?;
    assert!(error.to_string().contains("mais novo"), "{error}");
    store.save(&valid)?;
    assert_eq!(
        StudentProgress::load_from(&store)?,
        StudentProgress::default()
    );
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn file_store_round_trips_creates_parent_and_reports_corruption() -> Result {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("nested").join("progress.ron");
    let mut store = FileProgressStore::new(&path);
    assert_eq!(
        StudentProgress::load_from(&store)?,
        StudentProgress::default()
    );

    let mut progress = StudentProgress::default();
    assert!(progress.complete_lesson("motor", 3, 1, 12_345)?);
    assert!(progress.record_hunt_score(700));
    progress.save_to(&mut store)?;
    assert!(path.is_file());
    let stored = std::fs::read_to_string(&path)?;
    assert!(stored.contains("format_version: 1"));
    assert_eq!(StudentProgress::load_from(&store)?, progress);

    std::fs::write(&path, "corrompido")?;
    let error = StudentProgress::load_from(&store)
        .err()
        .ok_or("expected corrupt file error")?;
    assert!(
        error.to_string().contains("Progresso inválido") && error.to_string().contains("linha 1"),
        "{error}"
    );

    std::fs::write(
        &path,
        stored.replace("format_version: 1", "format_version: 2"),
    )?;
    let error = StudentProgress::load_from(&store)
        .err()
        .ok_or("expected future version error")?;
    assert!(error.to_string().contains("mais novo"), "{error}");
    Ok(())
}
