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
