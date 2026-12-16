//! Findings from CLP-Tester round 11, kept ignored until the owners fix them.
//! Run with `cargo test -p clp-scenario --test tester_round11_findings -- --ignored`.
use clp_core::{Mode, ProcessImage, Value};
use clp_ladder::Diagram;
use clp_plant::Fault;
use clp_scenario::challenge::CHALLENGES;
use clp_scenario::{LESSONS, Project, Simulation, TagMeta, verify};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn yellow_b_without_time(program: &Diagram, profile: &clp_profiles::Profile) -> Result<Diagram> {
    let text = program.to_string();
    let mutated = text.replace("TON(T4:3, T#1s)", "TON(T4:3, T#0ms)");
    assert_ne!(mutated, text, "the yellow B timer was not found");
    Ok(Diagram::parse_for_profile(&mutated, profile)?)
}

/// T-42: the traffic lesson description and the semaphore challenge statement both require one
/// second of yellow B, but no assertion observes YELLOW_B. A solution that turns yellow B into a
/// zero-time phase (never seen) still passes 6/6 checks in the lesson and earns 3 stars in the
/// challenge. Typical student mistake: forget the YELLOW_B rung or leave its preset at T#0ms.
#[test]
#[ignore = "T-42: traffic lesson and semaphore challenge accept a solution without yellow B"]
fn semaphore_checks_reject_missing_yellow_b() -> Result<()> {
    let mut accepted = Vec::new();

    let lesson = LESSONS
        .iter()
        .find(|lesson| lesson.id == "traffic")
        .ok_or("missing traffic lesson")?;
    let mut project = lesson.project()?;
    project.program = yellow_b_without_time(&project.program, &project.profile)?;
    let report = verify(&project)?;
    if report.passed() {
        accepted.push(format!(
            "aula traffic sem amarelo B passou em {} de {} verificações",
            report.checks.len(),
            report.checks.len()
        ));
    }

    let challenge = CHALLENGES
        .iter()
        .find(|challenge| challenge.id == "semaforo")
        .ok_or("missing semaforo challenge")?;
    let mut solution = challenge.solution("slc")?;
    solution.program = yellow_b_without_time(&solution.program, &solution.profile)?;
    let outcome = challenge.grade(&solution, 0)?;
    if outcome.solved() {
        accepted.push(format!(
            "desafio semaforo sem amarelo B resolveu com {} estrela(s): {}",
            outcome.stars, outcome.feedback
        ));
    }

    if !accepted.is_empty() {
        return Err(format!(
            "T-42: o enunciado exige 1 s de amarelo para A e B, mas o amarelo B não é verificado: {}",
            accepted.join("; ")
        )
        .into());
    }
    Ok(())
}

/// T-43: a simulated power loss (`power_loss` fault) restarts the PLC with only retained memory,
/// but when power returns the initial tag values of non-retentive cells are not applied. A TON
/// preset configured with an initial value becomes zero, so the timer fires on the first scan,
/// unlike STOP->RUN and the Partida a quente command, which both reapply initial values.
#[test]
#[ignore = "T-43: power loss recovery does not reapply initial tag values"]
fn power_loss_recovery_reapplies_initial_tag_values() -> Result<()> {
    let mut project = Project::free("Iniciais", "siemens")?;
    for (name, address) in [
        ("LIGA", "I0.0"),
        ("LAMP", "Q0.0"),
        ("PT", "MT0"),
        ("TMP", "MW0"),
        ("KEEP", "MW1"),
    ] {
        project.tags.insert(name.into(), address.into());
    }
    project.tag_meta.insert(
        "PT".into(),
        TagMeta {
            initial: Some("T#100ms".into()),
            comment: String::new(),
        },
    );
    project.tag_meta.insert(
        "TMP".into(),
        TagMeta {
            initial: Some("5".into()),
            comment: String::new(),
        },
    );
    project.tag_meta.insert(
        "KEEP".into(),
        TagMeta {
            initial: Some("7".into()),
            comment: String::new(),
        },
    );
    project.program = "NO(LIGA) TON(T1, PT) COIL(LAMP)".parse()?;
    project.scenarios[0].scan_ms = 10;
    project.scenarios[0].duration_ms = 1000;
    project.scenarios[0].retain = vec!["KEEP".into()];

    let mut sim = Simulation::new(&project)?;
    sim.mode(Mode::Run)?;
    let pt = sim.profile.address("MT0")?;
    let tmp = sim.profile.address("MW0")?;
    let keep = sim.profile.address("MW1")?;
    let lamp = sim.profile.address("Q0.0")?;
    assert_eq!(sim.plc.memory.read(pt)?, Value::Time(100));
    assert_eq!(sim.plc.memory.read(tmp)?, Value::Int(5));
    assert_eq!(sim.plc.memory.read(keep)?, Value::Int(7));

    sim.inject("power", Some(Fault::PowerLoss))?;
    assert_eq!(sim.plc.mode(), Mode::Stop);
    sim.inject("power", None)?;
    assert_eq!(sim.plc.mode(), Mode::Run);
    sim.tick(false)?;

    let observed = (
        sim.plc.memory.read(pt)?,
        sim.plc.memory.read(tmp)?,
        sim.plc.memory.read(keep)?,
        sim.plc.memory.read(lamp)?,
    );
    if observed
        != (
            Value::Time(100),
            Value::Int(5),
            Value::Int(7),
            Value::Bool(false),
        )
    {
        return Err(format!(
            "T-43: após a queda de energia e o retorno, os valores iniciais não voltaram: PT={:?} (esperado Time(100)), TMP={:?} (esperado Int(5)), KEEP={:?} (esperado Int(7)), LAMP={:?} (esperado false)",
            observed.0, observed.1, observed.2, observed.3
        )
        .into());
    }
    Ok(())
}
