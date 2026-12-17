use clp_core::DataType;
use clp_ladder::UdtDef;
use clp_profiles::{BUILTINS, Profile};
use clp_scenario::{
    Error,
    challenge::{CHALLENGES, Challenge},
};

fn challenge(id: &str) -> Result<&'static Challenge, Error> {
    Challenge::find(id).ok_or_else(|| Error::Invalid(format!("desafio {id}")))
}

/// Traffic needs seven outputs, more than the four of the CLIC.
fn fits(id: &str, profile: &str) -> bool {
    !(id == "semaforo" && profile == "clic")
}

#[test]
fn every_challenge_parses_with_tiered_hints() -> Result<(), Error> {
    assert_eq!(CHALLENGES.len(), 8);
    for c in CHALLENGES {
        let spec = c.spec()?;
        assert!(!spec.statement.is_empty(), "{}", c.id);
        for (i, r) in spec.requirements.iter().enumerate() {
            assert_eq!(spec.hint_levels(i), 3, "{} requisito {i}", c.id);
            assert_ne!(spec.hint(i, 0), spec.hint(i, 2), "{} requisito {i}", c.id);
            assert_eq!(spec.hint(i, 9), spec.hint(i, 2));
            assert!(!r.assertions.is_empty(), "{} requisito {i}", c.id);
        }
        assert_eq!(spec.hint(99, 0), None);
    }
    Ok(())
}

#[test]
fn hidden_tests_only_read_profile_independent_signals() -> Result<(), Error> {
    for c in CHALLENGES {
        for r in c.spec()?.requirements {
            for a in r.assertions {
                for word in a
                    .expr
                    .split(|ch: char| !(ch.is_alphanumeric() || ch == '.' || ch == '_'))
                    .filter(|w| !w.is_empty())
                {
                    let known = ["true", "false", "powered"].contains(&word)
                        || word.starts_with("port.")
                        || word.starts_with("state.")
                        || word.chars().all(|ch| ch.is_ascii_digit());
                    assert!(known, "{}: '{word}' em '{}'", c.id, a.expr);
                }
            }
        }
    }
    Ok(())
}

#[test]
fn the_reference_solution_earns_three_stars_on_every_profile() -> Result<(), Error> {
    for c in CHALLENGES {
        for (profile, _) in BUILTINS {
            if !fits(c.id, profile) {
                assert!(c.starter(profile).is_err(), "{} em {profile}", c.id);
                continue;
            }
            let outcome = c.grade(&c.solution(profile)?, 0)?;
            assert!(outcome.solved(), "{} em {profile}: {outcome:#?}", c.id);
            assert_eq!(outcome.stars, 3, "{} em {profile}: {outcome:#?}", c.id);
        }
    }
    Ok(())
}

#[test]
fn the_starter_opens_empty_on_every_profile_and_is_not_a_solution() -> Result<(), Error> {
    for c in CHALLENGES {
        for (profile, _) in BUILTINS {
            if !fits(c.id, profile) {
                continue;
            }
            let starter = c.starter(profile)?;
            assert!(starter.program.rungs.is_empty());
            assert!(!starter.tags.is_empty() && !starter.wiring.is_empty());
            assert_eq!(starter, Project::parse_ron(&starter.to_ron()?)?);
            let outcome = c.grade(&starter, 0)?;
            assert!(!outcome.solved(), "{} em {profile}", c.id);
            assert_eq!(outcome.stars, 0);
            assert!(outcome.error.is_none());
        }
    }
    Ok(())
}

use clp_scenario::Project;

fn with_program(c: &Challenge, profile: &str, program: &str) -> Result<Project, Error> {
    let mut project = c.starter(profile)?;
    project.program = program.parse()?;
    Ok(project)
}

#[test]
fn a_missing_seal_or_protection_fails_only_its_requirement() -> Result<(), Error> {
    let c = challenge("partida_direta")?;
    let results = |program: &str| -> Result<Vec<bool>, Error> {
        let outcome = c.grade(&with_program(c, "siemens", program)?, 0)?;
        Ok(outcome.requirements.iter().map(|r| r.passed).collect())
    };
    let ok = "{ NO(START) | NO(KM) } NC(STOP) NO(PERMIT) NC(THERMAL) COIL(KM)";
    assert_eq!(results(ok)?, [true; 5]);
    // No seal.
    assert_eq!(
        results("NO(START) NC(STOP) NO(PERMIT) NC(THERMAL) COIL(KM)")?,
        [true, false, false, false, false]
    );
    // No overload protection.
    let no_thermal = results("{ NO(START) | NO(KM) } NC(STOP) NO(PERMIT) COIL(KM)")?;
    assert_eq!(no_thermal, [true, true, true, true, false]);
    // No permit.
    let no_permit = results("{ NO(START) | NO(KM) } NC(STOP) NC(THERMAL) COIL(KM)")?;
    assert_eq!(no_permit, [true, true, true, false, true]);
    // The stop does not have priority over START.
    let stop_loses = results("{ NO(START) | NO(KM) } NO(PERMIT) NC(THERMAL) COIL(KM)")?;
    assert!(!stop_loses[2]);
    // The failing moment is reported, not the hidden expression.
    let outcome = c.grade(&with_program(c, "siemens", "NO(START) COIL(KM)")?, 0)?;
    assert!(
        outcome
            .requirements
            .iter()
            .any(|r| r.failed_at_ms.is_some())
    );
    Ok(())
}

#[test]
fn stars_depend_on_hints_size_and_duplicate_coils() -> Result<(), Error> {
    let c = challenge("partida_direta")?;
    let solved = c.solution("iec")?;
    assert_eq!(c.grade(&solved, 0)?.stars, 3);
    assert_eq!(c.grade(&solved, 1)?.stars, 2);
    assert_eq!(c.grade(&solved, 2)?.stars, 1);
    // A longer but correct solution is limited to two stars.
    let mut long = solved.clone();
    long.program = format!(
        "{}\nNO(START) NO(START) NO(START) NO(START) NO(START) NO(START) NC(THERMAL) NO(PERMIT) NC(STOP) NO(PERMIT)",
        solved.program
    )
    .parse()?;
    let outcome = c.grade(&long, 0)?;
    assert_eq!((outcome.solved(), outcome.stars), (true, 2), "{outcome:#?}");
    // A duplicated coil that still passes is limited to one star.
    let mut duplicated = solved.clone();
    duplicated.program = format!(
        "{}\nNO(KM) NC(STOP) NO(PERMIT) NC(THERMAL) COIL(KM)",
        solved.program
    )
    .parse()?;
    let outcome = c.grade(&duplicated, 0)?;
    assert!(outcome.solved(), "{outcome:#?}");
    assert_eq!(outcome.stars, 1);
    assert!(outcome.duplicate_coils > 0);
    Ok(())
}

#[test]
fn a_program_that_does_not_compile_reports_an_error_and_zero_stars() -> Result<(), Error> {
    let c = challenge("partida_direta")?;
    let broken = with_program(c, "iec", "NO(NADA_AQUI) COIL(KM)")?;
    let outcome = c.grade(&broken, 0)?;
    assert!(outcome.error.is_some(), "{outcome:#?}");
    assert_eq!((outcome.stars, outcome.passed()), (0, 0));
    assert!(!outcome.solved());
    Ok(())
}

#[test]
fn grading_ignores_tag_names_and_the_students_own_scenario() -> Result<(), Error> {
    let c = challenge("partida_direta")?;
    let mut project = c.starter("mitsubishi")?;
    // Rename every tag: the hidden tests read the plant ports, not the tags.
    project.tags = project
        .tags
        .iter()
        .map(|(k, v)| (format!("X_{k}"), v.clone()))
        .collect();
    project.program =
        "{ NO(X_START) | NO(X_KM) } NC(X_STOP) NO(X_PERMIT) NC(X_THERMAL) COIL(X_KM)".parse()?;
    project.scenarios[0].tags.clone_from(&project.tags);
    project.scenarios[0].duration_ms = 10;
    project.scenarios[0].events.clear();
    let outcome = c.grade(&project, 0)?;
    assert!(outcome.solved(), "{outcome:#?}");
    Ok(())
}

#[test]
fn a_project_from_another_plant_is_refused() -> Result<(), Error> {
    let motor = challenge("partida_direta")?;
    let belt = challenge("esteira_contagem")?;
    assert!(belt.grade(&motor.solution("iec")?, 0).is_err());
    Ok(())
}

#[test]
fn challenge_projects_keep_working_when_converted_between_profiles() -> Result<(), Error> {
    let c = challenge("estrela_triangulo")?;
    let solved = c.solution("iec")?;
    let converted = solved.converted(Profile::builtin("siemens")?)?;
    assert!(c.grade(&converted, 0)?.solved());
    Ok(())
}

#[test]
fn challenge_projects_carry_their_id_across_conversion_and_ron_roundtrip() -> Result<(), Error> {
    let c = challenge("partida_direta")?;
    let starter = c.starter("iec")?;
    assert_eq!(starter.challenge.as_deref(), Some("partida_direta"));
    assert_eq!(
        c.solution("iec")?.challenge.as_deref(),
        Some("partida_direta")
    );
    let converted = starter.converted(Profile::builtin("siemens")?)?;
    assert_eq!(converted.challenge.as_deref(), Some("partida_direta"));

    let ron = starter.to_ron()?;
    assert!(ron.contains("partida_direta"), "{ron}");
    let reloaded = clp_scenario::Project::parse_ron(&ron)?;
    assert_eq!(reloaded.challenge.as_deref(), Some("partida_direta"));

    // Lessons and free projects stay unlinked.
    let lesson = clp_scenario::LESSONS[0].project()?;
    assert_eq!(lesson.challenge, None);
    assert_eq!(clp_scenario::Project::free("Livre", "iec")?.challenge, None);
    Ok(())
}

#[test]
fn unknown_ids_are_not_found() {
    assert!(Challenge::find("nao_existe").is_none());
}

fn failed(c: &Challenge, profile: &str, program: &str) -> Result<Vec<usize>, Error> {
    let outcome = c.grade(&with_program(c, profile, program)?, 0)?;
    assert!(outcome.error.is_none(), "{outcome:#?}");
    Ok(outcome
        .requirements
        .iter()
        .enumerate()
        .filter(|(_, r)| !r.passed)
        .map(|(i, _)| i)
        .collect())
}

#[test]
fn panel_challenges_start_with_the_devices_wired_and_tagged() -> Result<(), Error> {
    for id in [
        "reversao",
        "partida_sequencial",
        "alarme_reconhecimento",
        "dosagem_tempo",
    ] {
        let c = challenge(id)?;
        for (profile, _) in BUILTINS {
            let starter = c.starter(profile)?;
            let panel = starter
                .panel
                .as_ref()
                .ok_or_else(|| Error::Invalid(id.into()))?;
            assert!(!panel.elements.is_empty(), "{id}");
            for port in panel.ports() {
                assert!(
                    starter.wiring.contains_key(&port.name),
                    "{id}: {}",
                    port.name
                );
                assert!(
                    starter.tags.contains_key(&port.name.to_ascii_uppercase()),
                    "{id}: {}",
                    port.name
                );
            }
        }
    }
    Ok(())
}

#[test]
fn reversing_without_interlock_or_stop_fails_the_matching_requirements() -> Result<(), Error> {
    let c = challenge("reversao")?;
    let no_interlock = "{ NO(FWD) | NO(KM_FWD) } NO(STOP) COIL(KM_FWD)\n{ NO(REV) | NO(KM_REV) } NO(STOP) COIL(KM_REV)";
    assert_eq!(failed(c, "siemens", no_interlock)?, [3, 4]);
    let no_stop = "{ NO(FWD) | NO(KM_FWD) } NC(KM_REV) COIL(KM_FWD)\n{ NO(REV) | NO(KM_REV) } NC(KM_FWD) COIL(KM_REV)";
    assert_eq!(failed(c, "mitsubishi", no_stop)?, [2]);
    Ok(())
}

#[test]
fn sequencing_needs_both_delays_and_a_stop_that_resets_them() -> Result<(), Error> {
    let c = challenge("partida_sequencial")?;
    let no_second_delay = "{ NO(START) | NO(MOTOR_A) } NO(STOP) COIL(MOTOR_A)\nNO(MOTOR_A) TON(T0, T#3s)\nNO(T0) COIL(MOTOR_B)\nNO(T0) COIL(MOTOR_C)";
    assert_eq!(failed(c, "iec", no_second_delay)?, [1, 2, 4]);
    let all_at_once = "{ NO(START) | NO(MOTOR_A) } NO(STOP) COIL(MOTOR_A)\nNO(MOTOR_A) COIL(MOTOR_B)\nNO(MOTOR_A) COIL(MOTOR_C)";
    assert!(failed(c, "slc", all_at_once)?.contains(&0));
    Ok(())
}

#[test]
fn an_alarm_without_memory_cannot_hold_the_horn_until_the_acknowledge() -> Result<(), Error> {
    let c = challenge("alarme_reconhecimento")?;
    let no_memory = "NO(ALARM_IN) NC(ACK) COIL(HORN)\nNO(ALARM_IN) COIL(LAMP)";
    let failures = failed(c, "iec", no_memory)?;
    assert!(
        failures.contains(&2) || failures.contains(&4),
        "{failures:?}"
    );
    assert!(failures.contains(&4));
    let no_edge = "NO(ALARM_IN) SET(%MX0.0)\nNO(ACK) RESET(%MX0.0)\nNO(%MX0.0) COIL(HORN)\n{ NO(ALARM_IN) | NO(%MX0.0) } COIL(LAMP)";
    // Level-triggered memory re-arms while the alarm lasts, so the horn returns after the ACK.
    assert!(failed(c, "iec", no_edge)?.contains(&2));
    Ok(())
}

#[test]
fn dosing_needs_one_time_per_selector_position_and_a_working_stop() -> Result<(), Error> {
    let c = challenge("dosagem_tempo")?;
    let only_first = "{ NO(START) | NO(BUSY) } NO(STOP) NC(T0) COIL(BUSY)\nNO(BUSY) NO(DOSE_1) TON(T0, T#2s)\nNO(BUSY) COIL(PUMP)";
    let failures = failed(c, "iec", only_first)?;
    assert!(failures.contains(&1) && failures.contains(&2) && !failures.contains(&0));
    let no_stop = "{ NO(START) | NO(BUSY) } NC(T0) NC(T1) NC(T2) COIL(BUSY)\nNO(BUSY) NO(DOSE_1) TON(T0, T#2s)\nNO(BUSY) NO(DOSE_2) TON(T1, T#4s)\nNO(BUSY) NO(DOSE_3) TON(T2, T#6s)\nNO(BUSY) COIL(PUMP)";
    assert_eq!(failed(c, "iec", no_stop)?, [4]);
    Ok(())
}

#[test]
fn a_panel_challenge_reports_missing_wiring_instead_of_passing() -> Result<(), Error> {
    let c = challenge("reversao")?;
    let mut project = c.solution("iec")?;
    project.wiring.remove("km_rev");
    let outcome = c.grade(&project, 0)?;
    assert!(outcome.error.is_some() && !outcome.solved(), "{outcome:#?}");
    Ok(())
}

#[test]
fn grading_accepts_solutions_with_udt_definitions() -> Result<(), Error> {
    let c = challenge("partida_direta")?;
    let mut project = c.solution("iec")?;
    project.udts.insert(
        "Motor".into(),
        UdtDef {
            fields: [("Run".into(), DataType::Bool)].into(),
        },
    );
    project.tags.insert("Motor1".into(), "Motor".into());
    let outcome = c.grade(&project, 0)?;
    assert!(outcome.error.is_none(), "{outcome:#?}");
    assert!(outcome.solved(), "{outcome:#?}");
    assert_eq!(outcome.stars, 3);
    Ok(())
}
