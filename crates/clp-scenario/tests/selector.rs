//! Positions of a selector switch are exclusive for every caller of the simulation.
use clp_core::{Mode, Value};
use clp_ladder::resolve_typed;
use clp_scenario::{ContactForm, Error, IoElement, IoKind, LESSONS, Project, Simulation};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn on(sim: &Simulation, port: &str) -> bool {
    sim.plant.controls().get(port) == Some(&Value::Bool(true))
}

#[test]
fn the_panel_lesson_knows_its_two_positions() -> Result {
    let project = LESSONS
        .iter()
        .find(|l| l.id == "panel")
        .ok_or("aula panel")?
        .project()?;
    let sim = Simulation::new(&project)?;
    assert_eq!(
        sim.selector_positions("sel_auto"),
        ["sel_manual", "sel_auto"]
    );
    assert_eq!(
        sim.selector_positions("sel_manual"),
        ["sel_manual", "sel_auto"]
    );
    assert!(sim.selector_positions("start").is_empty());
    Ok(())
}

#[test]
fn a_free_panel_groups_positions_by_selector_and_ignores_other_devices() -> Result {
    let mut project = Project::free("Livre", "siemens")?;
    project.add_io(IoElement::new("a", IoKind::Selector { positions: 3 }))?;
    project.add_io(IoElement::new("b", IoKind::Selector { positions: 2 }))?;
    // A pushbutton may carry the name of a lesson's selector position: it is no selector.
    project.add_io(IoElement::new(
        "sel_auto",
        IoKind::Button {
            form: ContactForm::NormallyOpen,
            latching: false,
        },
    ))?;
    let sim = Simulation::new(&project)?;
    assert_eq!(sim.selector_positions("a_2"), ["a_1", "a_2", "a_3"]);
    assert_eq!(sim.selector_positions("b_1"), ["b_1", "b_2"]);
    assert!(sim.selector_positions("sel_auto").is_empty());
    Ok(())
}

#[test]
fn closing_a_position_opens_the_others_but_opening_one_leaves_them() -> Result {
    let mut project = Project::free("Livre", "siemens")?;
    project.add_io(IoElement::new("a", IoKind::Selector { positions: 3 }))?;
    project.add_io(IoElement::new("b", IoKind::Selector { positions: 2 }))?;
    let mut sim = Simulation::new(&project)?;
    sim.mode(Mode::Run)?;
    let address = |name: &str| -> std::result::Result<_, Error> {
        Ok(resolve_typed(
            &project.profile,
            &project.tags,
            &project.udts,
            name,
        )?)
    };
    // a_1 powers up closed.
    assert!(on(&sim, "a_1") && on(&sim, "b_1"));
    sim.input(address("A_3")?, Value::Bool(true))?;
    assert!(!on(&sim, "a_1") && !on(&sim, "a_2") && on(&sim, "a_3"));
    // Another selector is a different group.
    assert!(on(&sim, "b_1"));
    // Opening the closed position leaves the switch between positions, and the others alone.
    sim.input(address("A_3")?, Value::Bool(false))?;
    assert!(!on(&sim, "a_1") && !on(&sim, "a_2") && !on(&sim, "a_3"));
    Ok(())
}
