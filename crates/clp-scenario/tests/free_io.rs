use clp_core::{Mode, Value};
use clp_plant::Fault;
use clp_profiles::BUILTINS;
use clp_scenario::{
    ContactForm, Error, IoElement, IoKind, IoPanel, LESSONS, Project, Simulation, verify,
};

const START: IoKind = IoKind::Button {
    form: ContactForm::NormallyOpen,
    latching: false,
};
const STOP: IoKind = IoKind::Button {
    form: ContactForm::NormallyClosed,
    latching: false,
};

/// Start/stop station (the stop button is wired normally closed, so its contact is read as NO) with a sealed-in motor and a pilot lamp, built only through the public API.
fn station(profile: &str) -> Result<Project, Error> {
    let mut p = Project::free("Estação", profile)?;
    p.add_io(IoElement::new("start", START))?;
    p.add_io(IoElement::new("stop", STOP))?;
    p.add_io(IoElement::new("motor", IoKind::Motor))?;
    p.add_io(IoElement::new("lamp", IoKind::Lamp))?;
    p.program = "{ NO(START) | NO(MOTOR) } NO(STOP) COIL(MOTOR)\nNO(MOTOR) COIL(LAMP)".parse()?;
    Ok(p)
}

fn run_ticks(sim: &mut Simulation, ms: u64) -> Result<(), Error> {
    let until = sim.now_ms + ms;
    while sim.now_ms < until {
        sim.tick(false)?;
    }
    Ok(())
}

fn speed(sim: &Simulation) -> f32 {
    sim.plant
        .state()
        .get("motor_speed")
        .map_or(-1.0, |v| v.as_number() as f32)
}

#[test]
fn start_stop_station_works_on_every_profile() -> Result<(), Error> {
    for (id, _) in BUILTINS {
        let mut sim = Simulation::new(&station(id)?)?;
        sim.mode(Mode::Run)?;
        run_ticks(&mut sim, 100)?;
        assert!(speed(&sim) < 1.0, "{id}: idle");
        sim.plant.set_control("start", Value::Bool(true))?;
        run_ticks(&mut sim, 100)?;
        sim.plant.set_control("start", Value::Bool(false))?;
        run_ticks(&mut sim, 4000)?;
        assert!(speed(&sim) > 95.0, "{id}: seal-in keeps the motor running");
        assert_eq!(sim.plant.signal("lamp")?, Value::Bool(true), "{id}");
        // The NF stop button is actuated with true, which opens its contact.
        sim.plant.set_control("stop", Value::Bool(true))?;
        run_ticks(&mut sim, 6000)?;
        assert!(
            speed(&sim) < 1.0,
            "{id}: normally closed stop breaks the seal"
        );
        assert_eq!(sim.plant.signal("lamp")?, Value::Bool(false), "{id}");
    }
    Ok(())
}

#[test]
fn every_device_kind_gets_free_addresses_on_every_profile() -> Result<(), Error> {
    for (id, _) in BUILTINS {
        let mut p = Project::free("Todos", id)?;
        for (n, kind) in IoKind::CATALOG.into_iter().enumerate() {
            let result = p.add_io(IoElement::new(format!("dev{n}"), kind));
            if kind == IoKind::Display && *id == "clic" {
                assert!(result.is_err(), "the CLIC has no analog outputs");
                continue;
            }
            result.map_err(|e| Error::Invalid(format!("{id} {kind:?}: {e}")))?;
        }
        let mut sim = Simulation::new(&p)?;
        sim.mode(Mode::Run)?;
        run_ticks(&mut sim, 50)?;
        assert_eq!(
            sim.links.len(),
            sim.plant.ports().len(),
            "{id}: every signal is wired"
        );
        let mut addresses: Vec<_> = sim.links.values().collect();
        addresses.sort();
        addresses.dedup();
        assert_eq!(addresses.len(), sim.links.len(), "{id}: no shared address");
    }
    Ok(())
}

#[test]
fn selector_exposes_one_contact_per_position_with_the_first_closed() -> Result<(), Error> {
    let mut p = Project::free("Seletora", "iec")?;
    let wired = p.add_io(IoElement::new("mode", IoKind::Selector { positions: 3 }))?;
    assert_eq!(
        wired.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
        ["mode_1", "mode_2", "mode_3"]
    );
    let sim = Simulation::new(&p)?;
    assert_eq!(sim.plant.signal("mode_1")?, Value::Bool(true));
    assert_eq!(sim.plant.signal("mode_2")?, Value::Bool(false));
    Ok(())
}

#[test]
fn cylinder_end_switches_follow_the_stroke() -> Result<(), Error> {
    let mut p = Project::free("Cilindro", "siemens")?;
    p.add_io(IoElement::new(
        "cyl",
        IoKind::Cylinder {
            limit_switches: true,
        },
    ))?;
    p.program = "NO($ON) COIL(CYL)".parse()?;
    let mut sim = Simulation::new(&p)?;
    assert_eq!(sim.plant.signal("cyl_ret")?, Value::Bool(true));
    assert_eq!(sim.plant.signal("cyl_ext")?, Value::Bool(false));
    sim.mode(Mode::Run)?;
    run_ticks(&mut sim, 1300)?;
    assert_eq!(sim.plant.signal("cyl_ret")?, Value::Bool(false));
    assert_eq!(sim.plant.signal("cyl_ext")?, Value::Bool(true));
    Ok(())
}

#[test]
fn faults_apply_to_free_devices_like_to_plants() -> Result<(), Error> {
    let mut sim = Simulation::new(&station("iec")?)?;
    sim.mode(Mode::Run)?;
    sim.inject("start", Some(Fault::StuckHigh))?;
    run_ticks(&mut sim, 2500)?;
    assert!(speed(&sim) > 80.0);
    sim.inject("motor", Some(Fault::Unresponsive))?;
    run_ticks(&mut sim, 4000)?;
    assert!(
        speed(&sim) < 1.0,
        "the contactor no longer drives the motor"
    );
    assert!(sim.inject("lamp", Some(Fault::StuckHigh)).is_err());
    Ok(())
}

#[test]
fn same_panel_and_seed_give_the_same_run() -> Result<(), Error> {
    let trace = || -> Result<Vec<f32>, Error> {
        let mut sim = Simulation::new(&station("slc")?)?;
        sim.mode(Mode::Run)?;
        sim.plant.set_control("start", Value::Bool(true))?;
        let mut out = vec![];
        for _ in 0..200 {
            sim.tick(false)?;
            out.push(speed(&sim));
        }
        Ok(out)
    };
    assert_eq!(trace()?, trace()?);
    Ok(())
}

#[test]
fn bad_devices_are_refused_and_leave_the_project_untouched() -> Result<(), Error> {
    let mut p = station("iec")?;
    let before = p.clone();
    for element in [
        IoElement::new("start", IoKind::Lamp),
        IoElement::new("START", IoKind::Lamp),
        IoElement::new("1lamp", IoKind::Lamp),
        IoElement::new("a b", IoKind::Lamp),
        IoElement::new("", IoKind::Lamp),
        IoElement::new("power", IoKind::Lamp),
        IoElement::new("sel", IoKind::Selector { positions: 1 }),
        IoElement::new("sel", IoKind::Selector { positions: 9 }),
    ] {
        assert!(p.add_io(element.clone()).is_err(), "{element:?}");
    }
    assert_eq!(p, before);
    let mut lesson = LESSONS[0].project()?;
    assert!(lesson.add_io(IoElement::new("x", IoKind::Lamp)).is_err());
    Ok(())
}

#[test]
fn running_out_of_addresses_is_reported_without_a_partial_wiring() -> Result<(), Error> {
    let mut p = Project::free("Cheio", "clic")?;
    for n in 0..4 {
        p.add_io(IoElement::new(format!("l{n}"), IoKind::Lamp))?;
    }
    let before = p.clone();
    assert!(p.add_io(IoElement::new("one_more", IoKind::Lamp)).is_err());
    assert_eq!(p, before);
    Ok(())
}

#[test]
fn rewire_checks_area_direction_and_use() -> Result<(), Error> {
    let mut p = station("iec")?;
    p.rewire("start", "%IX0.7")?;
    assert_eq!(p.wiring["start"], "%IX0.7");
    assert_eq!(p.tags["START"], "%IX0.7", "the tag follows the wiring");
    assert!(
        p.rewire("start", "%QX0.5").is_err(),
        "an input cannot take an output"
    );
    assert!(
        p.rewire("lamp", "%IX0.2").is_err(),
        "an output cannot take an input"
    );
    assert!(
        p.rewire("lamp", &p.wiring["motor"].clone()).is_err(),
        "already in use"
    );
    assert!(p.rewire("ghost", "%IX0.3").is_err());
    assert!(p.rewire("start", "%IW0").is_err(), "wrong data type");
    Simulation::new(&p)?;
    Ok(())
}

#[test]
fn removing_a_device_frees_its_address_and_tag() -> Result<(), Error> {
    let mut p = station("iec")?;
    let lamp = p.wiring["lamp"].clone();
    p.remove_io("lamp")?;
    assert!(!p.wiring.contains_key("lamp") && !p.tags.contains_key("LAMP"));
    assert!(p.remove_io("lamp").is_err());
    let again = p.add_io(IoElement::new("beacon", IoKind::Lamp))?;
    assert_eq!(again[0].1, lamp, "the freed address is reused");
    Ok(())
}

#[test]
fn projects_without_a_panel_keep_the_old_file_format() -> Result<(), Error> {
    for lesson in LESSONS {
        let project = lesson.project()?;
        let text = project.to_ron()?;
        assert!(!text.contains("panel:"), "{}", lesson.id);
        let back = Project::parse_ron(&text)?;
        assert_eq!(back.panel, None);
        assert_eq!(back, project);
    }
    Ok(())
}

#[test]
fn free_project_round_trips_through_ron_and_runs_headless() -> Result<(), Error> {
    let mut p = station("mitsubishi")?;
    let text = p.to_ron()?;
    assert_eq!(Project::parse_ron(&text)?, p);
    assert_eq!(p.panel.as_ref().map(|panel| panel.elements.len()), Some(4));
    p.scenarios[0].duration_ms = 500;
    let report = verify(&p)?;
    assert!(report.samples > 0);
    let broken = text.replace("\"start\"", "\"1start\"");
    assert!(
        Project::parse_ron(&broken).is_err(),
        "bad names fail to load"
    );
    Ok(())
}

#[test]
fn free_project_without_a_panel_is_rejected() -> Result<(), Error> {
    let mut p = station("iec")?;
    p.panel = None;
    assert!(Simulation::new(&p).is_err());
    assert!(IoPanel::default().validate().is_ok());
    Ok(())
}

#[test]
fn a_rewired_signal_still_drives_the_program_through_its_tag() -> Result<(), Error> {
    for (id, _) in BUILTINS {
        let mut p = station(id)?;
        let address = p.wiring["start"].clone();
        let free = (0..8)
            .map(|n| {
                p.profile
                    .format(clp_core::Address::new(clp_core::Area::Input, n))
            })
            .find(|t| p.wiring.values().all(|w| w != t) && *t != address)
            .ok_or_else(|| Error::Invalid("sem entrada livre".into()))?;
        p.rewire("start", &free)?;
        assert_eq!(p.tags["START"], p.wiring["start"], "{id}");
        let mut sim = Simulation::new(&p)?;
        sim.mode(Mode::Run)?;
        sim.plant.set_control("start", Value::Bool(true))?;
        run_ticks(&mut sim, 200)?;
        sim.plant.set_control("start", Value::Bool(false))?;
        run_ticks(&mut sim, 4000)?;
        assert!(speed(&sim) > 95.0, "{id}: START still starts the motor");
    }
    Ok(())
}

#[test]
fn a_user_tag_with_the_signal_name_keeps_its_address_and_the_wiring_follows_it() -> Result<(), Error>
{
    let mut p = Project::free("Etiqueta", "iec")?;
    p.tags.insert("START".into(), "%IX0.5".into());
    let assigned = p.add_io(IoElement::new("start", START))?;
    assert_eq!(assigned, [("start".to_string(), "%IX0.5".to_string())]);
    assert_eq!(p.wiring["start"], p.tags["START"]);
    // The tag points at an output: it cannot serve a button, and nothing changes.
    let mut p = Project::free("Etiqueta", "iec")?;
    p.tags.insert("STOP".into(), "%QX0.5".into());
    let before = p.clone();
    assert!(p.add_io(IoElement::new("stop", STOP)).is_err());
    assert_eq!(p, before);
    // The tag points at an address already wired to another signal.
    let mut p = Project::free("Etiqueta", "iec")?;
    p.add_io(IoElement::new("one", START))?;
    p.tags.insert("TWO".into(), p.wiring["one"].clone());
    let before = p.clone();
    assert!(p.add_io(IoElement::new("two", START)).is_err());
    assert_eq!(p, before);
    Ok(())
}

#[test]
fn the_clic_explains_that_it_has_no_analog_output() -> Result<(), Error> {
    let mut p = Project::free("CLIC", "clic")?;
    let error = p
        .add_io(IoElement::new("lcd", IoKind::Display))
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default();
    assert!(error.contains("saídas analógicas"), "{error}");
    Ok(())
}

#[test]
fn a_new_device_skips_the_addresses_that_existing_tags_already_name() -> Result<(), Error> {
    let mut p = Project::free("Alias", "siemens")?;
    p.tags.insert("SPARE".into(), "I0.0".into());
    let wired = p.add_io(IoElement::new("start", START))?;
    assert_eq!(wired, vec![("start".to_owned(), "I0.1".to_owned())]);
    assert_eq!(p.tags.get("SPARE").map(String::as_str), Some("I0.0"));
    // The same holds for an output claimed by a tag, and for a tag of the device's own name.
    p.tags.insert("SPARE_Q".into(), "Q0.0".into());
    let wired = p.add_io(IoElement::new("motor", IoKind::Motor))?;
    assert_eq!(wired, vec![("motor".to_owned(), "Q0.1".to_owned())]);
    p.tags.insert("STOP".into(), "I0.5".into());
    let wired = p.add_io(IoElement::new("stop", STOP))?;
    assert_eq!(wired, vec![("stop".to_owned(), "I0.5".to_owned())]);
    Ok(())
}

/// A saved project must agree with its plant: only `free` has a panel (T-15).
#[test]
fn a_project_file_must_agree_with_its_plant_about_the_panel() -> Result<(), Error> {
    let mut motor = LESSONS
        .iter()
        .find(|l| l.id == "motor")
        .ok_or_else(|| Error::Invalid("aula motor ausente".into()))?
        .project()?;
    motor.panel = Some(IoPanel {
        elements: vec![IoElement::new("lamp", IoKind::Lamp)],
    });
    let err = Project::parse_ron(&motor.to_ron()?).err();
    assert!(
        err.is_some_and(|e| e.to_string().contains("não tem painel de E/S livre")),
        "a ready plant with a panel is refused"
    );
    let mut free = Project::free("Bancada", "siemens")?;
    free.panel = None;
    let err = Project::parse_ron(&free.to_ron()?).err();
    assert!(
        err.is_some_and(|e| e.to_string().contains("precisa de um painel")),
        "a free project without a panel is refused"
    );
    // The consistent shapes still load.
    Project::parse_ron(&Project::free("Bancada", "siemens")?.to_ron()?)?;
    motor.panel = None;
    Project::parse_ron(&motor.to_ron()?)?;
    Ok(())
}

/// `rewire` treats an address named by another tag as in use, by address or by tag name (T-17).
#[test]
fn rewire_refuses_addresses_named_by_other_tags_but_keeps_free_ones() -> Result<(), Error> {
    let mut project = Project::free("Bancada", "siemens")?;
    project.tags.insert("SPARE".into(), "I0.1".into());
    project.add_io(IoElement::new(
        "start",
        IoKind::Button {
            form: ContactForm::NormallyOpen,
            latching: false,
        },
    ))?;
    assert!(project.rewire("start", "I0.1").is_err());
    assert!(project.rewire("start", "SPARE").is_err());
    assert_eq!(project.tags.get("START").map(String::as_str), Some("I0.0"));
    project.rewire("start", "I0.5")?;
    assert_eq!(project.tags.get("START").map(String::as_str), Some("I0.5"));
    project.rewire("start", "I0.5")?;
    Ok(())
}
