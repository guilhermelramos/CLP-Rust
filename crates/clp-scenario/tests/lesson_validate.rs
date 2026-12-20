//! F5 `Validar Solução` evaluator: per-scenario results, stars and the link
//! with the versioned student progress model.
use clp_scenario::LESSONS;
use clp_scenario::lesson::{self, LessonSpec};
use clp_scenario::progress::{AttemptResult, StudentProgress};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn bundled(id: &str) -> Result<LessonSpec> {
    Ok(lesson::find(id)
        .ok_or_else(|| format!("aula {id} ausente"))?
        .spec()?)
}

#[test]
fn every_catalog_solution_passes_every_scenario_with_three_stars() -> Result {
    for item in lesson::all() {
        let spec = item.spec()?;
        let solution = spec.solution()?;
        let report = spec.validate_solution(&solution)?;
        assert!(report.passed(), "{}: {:?}", item.id, report.scenarios);
        assert_eq!(report.error, None, "{}", item.id);
        assert_eq!(report.stars, 3, "{}", item.id);
        assert_eq!(report.hints_used, 0, "{}", item.id);
        assert_eq!(
            report.scenarios.len(),
            spec.cenarios_teste.len(),
            "{}",
            item.id
        );
        assert_eq!(report.completed(), report.scenarios.len(), "{}", item.id);
        assert!(report.checks_total > 0, "{}", item.id);
        assert_eq!(report.checks_passed, report.checks_total, "{}", item.id);
        assert_eq!(report.lesson_id, item.id);
        assert!(!report.feedback.is_empty());
        for scenario in &report.scenarios {
            assert!(scenario.passed, "{}: {}", item.id, scenario.nome);
            assert_eq!(scenario.nota, 100, "{}: {}", item.id, scenario.nome);
            assert_eq!(scenario.falha_msg, None, "{}: {}", item.id, scenario.nome);
            assert_eq!(scenario.failed_at_ms, None, "{}", item.id);
            assert_eq!(scenario.checks_passed, scenario.checks_total);
            assert!(scenario.checks_total > 0);
        }
    }
    Ok(())
}

#[test]
fn hints_cost_stars_only_after_passing_all_scenarios() -> Result {
    let spec = bundled("motor")?;
    let solution = spec.solution()?;
    assert_eq!(spec.validate_solution(&solution)?.stars, 3);
    let two = spec.validate_solution_with_hints(&solution, 1)?;
    assert_eq!(two.stars, 2);
    assert_eq!(two.hints_used, 1);
    assert!(two.passed());
    let one = spec.validate_solution_with_hints(&solution, 2)?;
    assert_eq!(one.stars, 1);
    assert_eq!(one.hints_used, 2);
    assert!(one.passed());

    let mut failing = solution.clone();
    failing.program = "NO(NAO_EXISTE) COIL(KM)".parse()?;
    let report = spec.validate_solution_with_hints(&failing, 0)?;
    assert!(!report.passed());
    assert_eq!(report.stars, 0);
    Ok(())
}

#[test]
fn blank_starters_fail_challenges_and_mini_lessons_with_falha_msg() -> Result {
    for item in lesson::all() {
        if !matches!(
            item.category,
            lesson::LessonCategory::Challenge | lesson::LessonCategory::Mini
        ) {
            continue;
        }
        let spec = item.spec()?;
        let starter = spec.starter()?;
        let report = spec.validate_solution(&starter)?;
        assert!(!report.passed(), "{}", item.id);
        assert_eq!(report.stars, 0, "{}", item.id);
        assert_eq!(report.error, None, "{}: {:?}", item.id, report.error);
        assert_eq!(report.scenarios.len(), spec.cenarios_teste.len());
        let mut failed = 0;
        for (result, test) in report.scenarios.iter().zip(&spec.cenarios_teste) {
            if !result.passed {
                failed += 1;
                assert_eq!(result.falha_msg.as_deref(), Some(test.falha_msg.as_str()));
                assert!(result.nota < 100);
                assert!(
                    result.failed_at_ms.is_some(),
                    "{}: {}",
                    item.id,
                    result.nome
                );
                assert!(result.checks_total > 0, "{}: {}", item.id, result.nome);
            }
        }
        assert!(failed > 0, "{}", item.id);
        assert_eq!(report.completed(), report.scenarios.len() - failed);
        assert!(!report.feedback.is_empty());
    }
    Ok(())
}

#[test]
fn partial_scenario_reports_nota_failure_time_and_observed_values() -> Result {
    let spec = LessonSpec::parse(
        r#"
[meta]
id = "parcial"
titulo = "Cenário parcial"
objetivo = "Uma asserção passa e outra falha."
marca_padrao = "iec"
planta = "free"
linguagem = "ladder"

[[bornes]]
porta = "lampada"
simbolo = "LAMPADA"
tipo = "lampada"

[[cenarios_teste]]
nome = "Duas asserções"
falha_msg = "A lâmpada deveria acender."
duracao_ms = 200
passos = [
  { assercao = "expressao", expr = "!port.lampada", tipo = "always" },
  { assercao = "expressao", expr = "port.lampada", tipo = "at", em_ms = 100 },
]
"#,
    )?;
    let report = spec.validate_solution(&spec.starter()?)?;
    assert!(!report.passed());
    assert_eq!(report.stars, 0);
    assert_eq!(report.error, None);
    assert_eq!(report.scenarios.len(), 1);
    let scenario = &report.scenarios[0];
    assert_eq!(scenario.nome, "Duas asserções");
    assert!(!scenario.passed);
    assert_eq!(scenario.checks_passed, 1);
    assert_eq!(scenario.checks_total, 2);
    assert_eq!(scenario.nota, 50);
    assert_eq!(scenario.failed_at_ms, Some(100));
    assert_eq!(
        scenario.falha_msg.as_deref(),
        Some("A lâmpada deveria acender.")
    );
    assert!(
        !scenario.observed.is_empty(),
        "expected observed values on failure"
    );
    assert!(report.feedback.contains("A lâmpada deveria acender."));
    assert_eq!(report.checks_passed, 1);
    assert_eq!(report.checks_total, 2);
    Ok(())
}

#[test]
fn compile_errors_are_reported_for_every_scenario_without_panicking() -> Result {
    let spec = bundled("motor")?;
    let mut broken = spec.solution()?;
    broken.program = "NO(NAO_EXISTE) COIL(KM)".parse()?;
    let report = spec.validate_solution(&broken)?;
    assert!(!report.passed());
    assert_eq!(report.stars, 0);
    let error = report.error.as_deref().ok_or("expected compile error")?;
    assert!(!error.is_empty());
    assert!(report.feedback.contains("Não foi possível validar"));
    for (scenario, test) in report.scenarios.iter().zip(&spec.cenarios_teste) {
        assert!(!scenario.passed);
        assert_eq!(scenario.nota, 0);
        assert_eq!(scenario.checks_passed, 0);
        assert_eq!(scenario.checks_total, 0);
        assert_eq!(scenario.falha_msg.as_deref(), Some(test.falha_msg.as_str()));
        assert_eq!(scenario.observed.len(), 1);
    }
    Ok(())
}

#[test]
fn converted_profile_lesson_validates_with_converted_test_scenarios() -> Result {
    use clp_profiles::Profile;
    let spec = bundled("motor")?;
    let solution = spec.solution_in(Profile::builtin("mitsubishi")?)?;
    let report = spec.validate_solution(&solution)?;
    assert!(report.passed(), "{:?}", report.scenarios);
    assert_eq!(report.stars, 3);
    let challenge = bundled("partida_direta")?;
    let solution = challenge.solution_in(Profile::builtin("mitsubishi")?)?;
    assert!(challenge.validate_solution(&solution)?.passed());
    let free = bundled("reversao")?;
    let solution = free.solution_in(Profile::builtin("siemens")?)?;
    assert!(free.validate_solution(&solution)?.passed());
    let alarms = bundled("alarmes")?;
    let solution = alarms.solution_in(Profile::builtin("mitsubishi")?)?;
    let report = alarms.validate_solution(&solution)?;
    assert!(report.passed(), "{:?}", report.scenarios);
    assert_eq!(report.stars, 3);
    Ok(())
}

#[test]
fn project_from_another_plant_is_refused() -> Result {
    let spec = bundled("motor")?;
    let conveyor = LESSONS
        .iter()
        .find(|lesson| lesson.id == "conveyor")
        .ok_or("conveyor lesson missing")?
        .project()?;
    let error = spec
        .validate_solution(&conveyor)
        .err()
        .ok_or("wrong plant accepted")?;
    assert!(error.to_string().contains("planta"), "{error}");
    Ok(())
}

#[test]
fn lesson_report_converts_to_progress_and_records_best_attempt() -> Result {
    let spec = bundled("motor")?;
    let solution = spec.solution()?;
    let passing = spec.validate_solution(&solution)?;
    let converted = AttemptResult::from_lesson_report(&passing);
    assert!(converted.passed);
    assert_eq!(converted.stars, 3);
    assert_eq!(converted.checks_passed, passing.checks_passed);
    assert_eq!(converted.checks_total, passing.checks_total);
    assert!(converted.checks_total > 0);

    let mut progress = StudentProgress::default();
    assert!(progress.record_lesson_validation("motor", &passing, 1_000)?);
    let status = progress.lesson_status("motor");
    assert!(status.completed);
    assert_eq!(status.attempts, 1);
    assert_eq!(status.hints_used, 0);
    assert_eq!(status.completed_at_ms, Some(1_000));
    assert_eq!(status.last_attempt_ms, Some(1_000));
    assert_eq!(status.best_result, Some(converted));

    let mut failing_project = solution.clone();
    failing_project.program = "NO(NAO_EXISTE) COIL(KM)".parse()?;
    let failing = spec.validate_solution_with_hints(&failing_project, 2)?;
    assert!(!failing.passed());
    assert!(!progress.record_lesson_validation("motor", &failing, 2_000)?);
    let status = progress.lesson_status("motor");
    assert_eq!(status.attempts, 2);
    assert!(status.completed);
    assert_eq!(status.best_result, Some(converted));
    assert_eq!(status.hints_used, 0);
    assert_eq!(status.completed_at_ms, Some(1_000));
    assert_eq!(status.last_attempt_ms, Some(2_000));

    let hinted = spec.validate_solution_with_hints(&solution, 1)?;
    assert_eq!(hinted.stars, 2);
    assert!(!progress.record_lesson_validation("motor", &hinted, 3_000)?);
    let status = progress.lesson_status("motor");
    assert_eq!(status.attempts, 3);
    assert_eq!(status.best_result.map(|r| r.stars), Some(3));
    assert_eq!(status.completed_at_ms, Some(1_000));
    assert_eq!(status.last_attempt_ms, Some(3_000));
    Ok(())
}

#[test]
fn practice_starter_is_blank_but_keeps_plant_panel_wiring_tags_and_profile() -> Result {
    use clp_profiles::Profile;

    let ladder = bundled("01_partida_direta_selo")?;
    let starter = ladder.starter()?;
    let practice = ladder.practice_starter()?;
    assert_ne!(practice.program, starter.program);
    assert_eq!(practice.program, Default::default());
    assert_eq!(practice.st, starter.st);
    assert_eq!(practice.profile, starter.profile);
    assert_eq!(practice.tags, starter.tags);
    assert_eq!(practice.wiring, starter.wiring);
    assert_eq!(practice.panel, starter.panel);
    assert_eq!(practice.scenarios[0].plant, starter.scenarios[0].plant);
    assert_eq!(practice.scenarios[0].seed, starter.scenarios[0].seed);
    assert_eq!(practice.scenarios[0].wiring, starter.scenarios[0].wiring);
    assert_eq!(practice.scenarios[0].tags, starter.scenarios[0].tags);
    assert!(!ladder.validate_solution(&practice)?.passed());

    let st = bundled("08_texto_estruturado")?;
    let st_starter = st.starter()?;
    let st_practice = st.practice_starter()?;
    assert!(
        st_starter
            .st
            .as_deref()
            .is_some_and(|source| !source.trim().is_empty())
    );
    assert!(
        st_practice
            .st
            .as_deref()
            .is_none_or(|source| source.trim().is_empty())
    );
    assert_eq!(st_practice.tags, st_starter.tags);
    assert_eq!(st_practice.wiring, st_starter.wiring);
    assert!(!st.validate_solution(&st_practice)?.passed());

    let free = bundled("reversao")?;
    let free_starter = free.starter()?;
    let free_practice = free.practice_starter()?;
    assert!(free_starter.panel.is_some());
    assert_eq!(free_practice.panel, free_starter.panel);
    assert_eq!(free_practice.tags, free_starter.tags);
    assert_eq!(free_practice.wiring, free_starter.wiring);
    assert_eq!(free_starter.program, Default::default());
    assert_eq!(free_practice.program, free_starter.program);
    assert!(!free.validate_solution(&free_practice)?.passed());

    let converted = ladder.practice_starter_in(Profile::builtin("mitsubishi")?)?;
    let converted_starter = ladder.starter_in(Profile::builtin("mitsubishi")?)?;
    assert_eq!(converted.profile, converted_starter.profile);
    assert_eq!(converted.wiring, converted_starter.wiring);
    assert_eq!(converted.tags, converted_starter.tags);
    assert_eq!(converted.program, Default::default());
    assert!(!ladder.validate_solution(&converted)?.passed());
    Ok(())
}

#[test]
fn scenario_results_carry_structured_failures_and_scenario_hints() -> Result {
    let spec = LessonSpec::parse(
        r#"
[meta]
id = "falhas_estruturadas"
titulo = "Falhas estruturadas"
objetivo = "Expor mensagem, esperado, observado e tempo por asserção."
marca_padrao = "iec"
planta = "free"
linguagem = "ladder"

[[bornes]]
porta = "lampada"
simbolo = "LAMPADA"
tipo = "lampada"

[[cenarios_teste]]
nome = "Duas asserções"
falha_msg = "A lâmpada deveria acender."
duracao_ms = 200
dicas = ["Confira se a lâmpada está ligada.", "Use a expressão port.lampada."]
passos = [
  { assercao = "expressao", expr = "!port.lampada", tipo = "always" },
  { assercao = "expressao", expr = "port.lampada", tipo = "at", em_ms = 100, mensagem = "Lâmpada acesa em 100 ms" },
]
"#,
    )?;
    let report = spec.validate_solution(&spec.starter()?)?;
    let scenario = &report.scenarios[0];
    assert_eq!(
        scenario.dicas,
        vec![
            "Confira se a lâmpada está ligada.",
            "Use a expressão port.lampada."
        ]
    );
    assert_eq!(scenario.failures.len(), 1);
    let failure = &scenario.failures[0];
    assert_eq!(failure.mensagem, "Lâmpada acesa em 100 ms");
    assert_eq!(failure.esperado, "port.lampada");
    assert!(
        failure
            .observado
            .iter()
            .any(|value| value.contains("lampada")),
        "observado inesperado: {:?}",
        failure.observado
    );
    assert_eq!(failure.em_ms, 100);
    assert_eq!(failure.observado, scenario.observed);
    assert_eq!(scenario.failed_at_ms, Some(100));
    assert!(!scenario.passed);

    let spec_pass = LessonSpec::parse(
        r#"
[meta]
id = "passa_com_dicas"
titulo = "Passa com dicas"
objetivo = "Cenário aprovado ainda traz as dicas do cenário."
marca_padrao = "iec"
planta = "free"
linguagem = "ladder"

[[bornes]]
porta = "lampada"
simbolo = "LAMPADA"
tipo = "lampada"

[[cenarios_teste]]
nome = "Apagada"
falha_msg = "A lâmpada deveria ficar apagada."
duracao_ms = 100
dicas = ["Mantenha a saída desligada."]
passos = [
  { assercao = "expressao", expr = "!port.lampada", tipo = "at", em_ms = 100 },
]
"#,
    )?;
    let passed = spec_pass.validate_solution(&spec_pass.starter()?)?;
    let passed_scenario = &passed.scenarios[0];
    assert!(passed_scenario.passed);
    assert!(passed_scenario.failures.is_empty());
    assert_eq!(passed_scenario.dicas, vec!["Mantenha a saída desligada."]);

    let mut broken = spec.starter()?;
    broken.program = "NO(NAO_EXISTE) COIL(KM)".parse()?;
    let failed = spec.validate_solution(&broken)?;
    let failed_scenario = &failed.scenarios[0];
    assert!(!failed_scenario.passed);
    assert!(failed_scenario.failures.is_empty());
    assert_eq!(failed_scenario.dicas.len(), 2);
    assert_eq!(failed_scenario.observed.len(), 1);
    Ok(())
}
