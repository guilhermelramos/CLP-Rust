use clp_plant::PLANTS;
use clp_scenario::{
    LESSONS,
    tours::{TourTarget, all_mini_lessons, all_tours, find_mini_lesson, find_tour},
};
use std::collections::BTreeSet;

#[test]
fn required_short_tours_are_present_and_valid() -> clp_scenario::Result<()> {
    let tours = all_tours()?;
    assert_eq!(tours.len(), 6, "expected the 6 short U7 tours");
    for required in [
        "conheca_a_tela",
        "primeiro_programa",
        "observar_forcar",
        "passo_e_fases",
        "planta_ampliada",
        "organizar_paineis",
    ] {
        let tour = find_tour(required)?
            .ok_or_else(|| clp_scenario::Error::Invalid(format!("missing tour {required}")))?;
        assert!(
            (2..=6).contains(&tour.steps.len()),
            "tour {required} should stay short (2..=6 steps)"
        );
        for step in &tour.steps {
            assert!(
                !step.target.label().is_empty(),
                "tour {required} step target must have a label"
            );
        }
    }
    Ok(())
}

#[test]
fn every_bundled_plant_has_a_mini_lesson_matching_its_real_signals() -> clp_scenario::Result<()> {
    let items = all_mini_lessons()?;
    assert_eq!(
        items.len(),
        PLANTS.len(),
        "must have exactly one mini-lesson per bundled plant"
    );
    let mut covered = BTreeSet::new();
    for (plant_id, _) in PLANTS {
        let mini = find_mini_lesson(plant_id)?.ok_or_else(|| {
            clp_scenario::Error::Invalid(format!("missing mini-lesson for plant {plant_id}"))
        })?;
        assert!(covered.insert(mini.plant.as_str()));
        let lesson = LESSONS
            .iter()
            .find(|l| l.id == mini.lesson_id)
            .ok_or_else(|| {
                clp_scenario::Error::Invalid(format!("missing lesson {}", mini.lesson_id))
            })?;
        let project = lesson.project()?;
        let scenario = project.scenario()?;
        assert_eq!(scenario.plant, *plant_id);
        // Every wired port in the lesson scenario should be documented in sensors or actuators.
        let listed_addrs: BTreeSet<&str> = mini
            .sensors
            .iter()
            .chain(mini.actuators.iter())
            .map(|s| s.address.as_str())
            .collect();
        for (port, addr) in &project.wiring {
            assert!(
                listed_addrs.contains(addr.as_str()),
                "mini-lesson '{plant_id}' omits wired port '{port}' ({addr})"
            );
        }
    }
    assert_eq!(covered.len(), PLANTS.len());
    Ok(())
}

#[test]
fn every_tour_target_has_a_unique_nonempty_label() {
    let mut labels = BTreeSet::new();
    for target in TourTarget::ALL {
        assert!(!target.label().is_empty());
        assert!(
            labels.insert(target.label()),
            "duplicate TourTarget label: {}",
            target.label()
        );
    }
}

/// Sentences (or signal rows) that call the plant's `stop` or `thermal` normally closed
/// contradict `control_rests_closed`: both send 1 when actuated.
#[test]
fn texts_never_call_the_stop_or_the_thermal_relay_normally_closed() -> std::io::Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut files = Vec::new();
    for folder in ["tours", "cards/features", "cards/equipment"] {
        for entry in std::fs::read_dir(root.join(folder))? {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "toml") {
                files.push(path);
            }
        }
    }
    assert!(files.len() >= 4, "files scanned: {}", files.len());
    for path in files {
        let text = std::fs::read_to_string(&path)?;
        for line in text.lines() {
            // Signal rows: `{ tag = "STOP", ... role = "... NF ..." }`.
            if (line.contains("tag = \"STOP\"") || line.contains("tag = \"THERMAL\""))
                && line.contains("NF")
            {
                panic!("{}: {line}", path.display());
            }
            for sentence in line.split(['.', ';']) {
                let about_stop = sentence.contains("STOP")
                    || sentence.contains("botão de parada")
                    || sentence.contains("Botão de parada")
                    || sentence.contains("relé térmico")
                    || sentence.contains("Relé térmico");
                let generic = sentence.contains("indústria")
                    || sentence.contains("Botoeira NF")
                    || sentence.contains("botoeira NF")
                    || sentence.contains("emergência")
                    || sentence.contains("Emergência");
                // The generic equipment cards describe the NF wiring on purpose.
                let card = path.to_string_lossy().contains("cards/equipment");
                assert!(
                    !(about_stop && sentence.contains("NF") && !generic && !card),
                    "{} calls stop/thermal NF: {sentence}",
                    path.display()
                );
            }
        }
    }
    Ok(())
}

/// DECISIONS.md is read by the team and must follow the same rule as the cards: the stop
/// button and the thermal relay are normally open here, only the emergency stop is NF.
#[test]
fn decisions_never_call_the_stop_or_the_thermal_relay_normally_closed() -> std::io::Result<()> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../DECISIONS.md");
    let text = std::fs::read_to_string(path)?;
    for sentence in text.split(['.', ';', '\n']) {
        // The emergency stop is the one NF stop button, so it is not what this test looks for.
        let sentence = sentence
            .replace("parada de emergência", "emergência")
            .replace("botoeira NA/NF", "botoeira");
        let about_stop = ["`stop`", "Parada", "parada", "térmico", "Térmico"]
            .iter()
            .any(|word| sentence.contains(word));
        let allowed = sentence.contains("indústria") || sentence.contains("`estop`");
        assert!(
            !(about_stop && sentence.contains("NF") && !allowed),
            "DECISIONS.md calls stop/thermal NF: {sentence}"
        );
    }
    Ok(())
}
