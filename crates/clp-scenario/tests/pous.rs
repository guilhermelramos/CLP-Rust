//! F6: user POUs, instance DBs, retention, profile addressing and .clpsim v2.
use clp_core::{Address, Area, Mode, Outcome, ProcessImage, Value};
use clp_ladder::Diagram;
use clp_profiles::Profile;
use clp_scenario::{
    CLPSIM_FORMAT_VERSION, CLPSIM_FORMAT_VERSION_V1, Pou, PouBody, PouInterface, PouType, PouVar,
    Project, Simulation,
};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn fb(name: &str, initial: &str) -> Result<Pou> {
    let interface = PouInterface {
        inputs: vec![PouVar::new("IN", PouType::Bool)],
        outputs: vec![PouVar::new("OUT", PouType::Bool)],
        inouts: vec![],
        locals: vec![PouVar::new("Count", PouType::Int).with_initial(initial)],
        temps: vec![],
    };
    let body: clp_scenario::PouBody =
        PouBody::Ladder("NO(IN) ADD(Count, 1, Count)\nNO(IN) EQ(Count, 8) COIL(OUT)".parse()?);
    Ok(Pou::function_block(name, interface, body))
}

fn project(initial: &str, retain: &[&str]) -> Result<Project> {
    let mut project = Project::free("POUs", "siemens")?;
    project.program = "USE(U1, Counter, I0.0, Q0.0)\nUSE(U2, Counter, I0.1, Q0.1)".parse()?;
    project.pous = vec![fb("Counter", initial)?];
    project.scenarios[0].retain = retain.iter().map(|s| (*s).to_owned()).collect();
    Ok(project)
}

#[test]
fn ladder_fb_pous_have_independent_instance_dbs_and_initial_values() -> Result {
    let project = project("5", &[])?;
    let mut sim = Simulation::new(&project)?;
    let u1_count = sim
        .instance_dbs
        .resolve("U1.Count")
        .ok_or("missing U1.Count")?;
    let u2_count = sim
        .instance_dbs
        .resolve("U2.Count")
        .ok_or("missing U2.Count")?;
    assert_ne!(u1_count, u2_count);
    assert_eq!(sim.plc.memory.read(u1_count)?, Value::Int(5));
    assert_eq!(sim.plc.memory.read(u2_count)?, Value::Int(5));
    assert_eq!(sim.label(u1_count), "DB1.DBW2");
    assert_eq!(
        sim.label(
            sim.instance_dbs
                .resolve("DB1.DBX0.0")
                .ok_or("missing DB1.DBX0.0")?
        ),
        "DB1.DBX0.0"
    );
    let var = sim.variable("DB1.DBW2")?;
    assert_eq!(sim.observe(&var)?, Value::Int(5));
    let db_probe = sim.variable("U1.Count")?;
    assert_eq!(sim.observe(&db_probe)?, Value::Int(5));

    sim.mode(Mode::Run)?;
    let input1 = Address::new(Area::Input, 0);
    let input2 = Address::new(Area::Input, 1);
    for _ in 0..3 {
        sim.plc.memory.set_input(input1, Value::Bool(true))?;
        sim.plc.memory.set_input(input2, Value::Bool(false))?;
        assert_eq!(sim.tick(false)?, Outcome::Complete);
    }
    assert_eq!(sim.plc.memory.read(u1_count)?, Value::Int(8));
    assert_eq!(sim.plc.memory.read(u2_count)?, Value::Int(5));
    assert_eq!(
        sim.plc.memory.read(Address::new(Area::Output, 0))?,
        Value::Bool(true)
    );
    assert_eq!(
        sim.plc.memory.read(Address::new(Area::Output, 1))?,
        Value::Bool(false)
    );
    Ok(())
}

#[test]
fn retention_is_per_instance_and_restart_reapplies_initial_values() -> Result {
    let project = project("5", &["U1.Count"])?;
    let mut sim = Simulation::new(&project)?;
    let u1_count = sim
        .instance_dbs
        .resolve("U1.Count")
        .ok_or("missing U1.Count")?;
    let u2_count = sim
        .instance_dbs
        .resolve("U2.Count")
        .ok_or("missing U2.Count")?;
    sim.mode(Mode::Run)?;
    for _ in 0..2 {
        sim.input(Address::new(Area::Input, 0), Value::Bool(true))?;
        sim.input(Address::new(Area::Input, 1), Value::Bool(true))?;
        sim.tick(false)?;
    }
    assert_eq!(sim.plc.memory.read(u1_count)?, Value::Int(7));
    assert_eq!(sim.plc.memory.read(u2_count)?, Value::Int(7));

    // Warm restart keeps the retained instance and resets the other to its initial value.
    sim.input(Address::new(Area::Input, 0), Value::Bool(false))?;
    sim.input(Address::new(Area::Input, 1), Value::Bool(false))?;
    sim.restart(false)?;
    sim.mode(Mode::Run)?;
    assert_eq!(sim.plc.memory.read(u1_count)?, Value::Int(7));
    assert_eq!(sim.plc.memory.read(u2_count)?, Value::Int(5));
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.read(u1_count)?, Value::Int(7));
    assert_eq!(sim.plc.memory.read(u2_count)?, Value::Int(5));

    // Cold restart clears even the retained cell.
    sim.restart(true)?;
    assert_eq!(sim.plc.memory.read(u1_count)?, Value::Int(5));
    assert_eq!(sim.plc.memory.read(u2_count)?, Value::Int(5));
    Ok(())
}

#[test]
fn same_pou_compiles_on_siemens_and_slc_with_same_behaviour() -> Result {
    for (profile, start, lamp) in [("siemens", "I0.0", "Q0.0"), ("slc", "I:0/0", "O:0/0")] {
        let mut project = Project::free("Cross", profile)?;
        project.tags.insert("START".into(), start.into());
        project.tags.insert("LAMP".into(), lamp.into());
        project.program = "USE(U1, Counter, START, LAMP)".parse()?;
        project.pous = vec![fb("Counter", "5")?];
        let mut sim = Simulation::new(&project)?;
        let count = sim
            .instance_dbs
            .resolve("U1.Count")
            .ok_or("missing U1.Count")?;
        let expected_label = if profile == "siemens" {
            "DB1.DBW2"
        } else {
            "U1.Count"
        };
        assert_eq!(sim.label(count), expected_label, "{profile}");
        sim.mode(Mode::Run)?;
        let input = sim.profile.address(start)?;
        for _ in 0..3 {
            sim.plc.memory.set_input(input, Value::Bool(true))?;
            sim.tick(false)?;
        }
        assert_eq!(sim.plc.memory.read(count)?, Value::Int(8), "{profile}");
        assert_eq!(
            sim.plc.memory.read(sim.profile.address(lamp)?)?,
            Value::Bool(true),
            "{profile}"
        );
    }
    Ok(())
}

#[test]
fn clpsim_v1_migrates_and_v2_roundtrips_pous() -> Result {
    let project = project("5", &["U1.Count"])?;
    let text = project.to_clpsim()?;
    assert!(text.contains(&format!("format_version: {CLPSIM_FORMAT_VERSION}")));
    assert!(text.contains("pous:"));
    assert_eq!(Project::parse_clpsim(&text)?, project);

    // A v1 file (without `pous`) opens and migrates to the v2 model.
    let mut v1 = project.clone();
    v1.pous.clear();
    let v1_text = v1.to_clpsim()?.replacen(
        &format!("format_version: {CLPSIM_FORMAT_VERSION}"),
        &format!("format_version: {CLPSIM_FORMAT_VERSION_V1}"),
        1,
    );
    assert!(v1_text.contains("format_version: 1"));
    let migrated = Project::parse_clpsim(&v1_text)?;
    assert_eq!(migrated.pous, Vec::<Pou>::new());
    assert_eq!(migrated.program, v1.program);
    assert!(
        migrated
            .to_clpsim()?
            .contains(&format!("format_version: {CLPSIM_FORMAT_VERSION}"))
    );

    // Future version is rejected with a clear message.
    let future = text.replace(
        &format!("format_version: {CLPSIM_FORMAT_VERSION}"),
        &format!("format_version: {}", CLPSIM_FORMAT_VERSION + 1),
    );
    let error = Project::parse_clpsim(&future)
        .err()
        .ok_or("future version must fail")?;
    assert!(error.to_string().contains("mais novo"));
    Ok(())
}

mod property {
    use super::*;
    use proptest::prelude::*;
    use proptest::test_runner::TestCaseError;

    fn failure(error: impl std::fmt::Display) -> TestCaseError {
        TestCaseError::fail(error.to_string())
    }

    proptest! {
        #[test]
        fn fb_instances_are_independent_for_any_input_pattern(
            count in 2usize..=6,
            pattern in prop::collection::vec(prop::collection::vec(any::<bool>(), 2..=6), 0..=24),
        ) {
            let mut project = Project::free("Prop POUs", "siemens").map_err(failure)?;
            let interface = PouInterface {
                inputs: vec![PouVar::new("IN", PouType::Bool)],
                outputs: vec![],
                inouts: vec![],
                locals: vec![PouVar::new("Count", PouType::Int)],
                temps: vec![],
            };
            let body: clp_scenario::PouBody = PouBody::Ladder(
                "NO(IN) ADD(Count, 1, Count)".parse().map_err(failure)?,
            );
            project.pous = vec![Pou::function_block("Counter", interface, body)];
            let mut main = String::new();
            for index in 0..count {
                if index > 0 {
                    main.push('\n');
                }
                main.push_str(&format!("USE(U{index}, Counter, I0.{index})"));
            }
            project.program = main.parse().map_err(failure)?;
            let mut sim = Simulation::new(&project).map_err(failure)?;
            let addresses: Vec<Address> = (0..count)
                .map(|index| {
                    sim.instance_dbs
                        .resolve(&format!("U{index}.Count"))
                        .ok_or_else(|| failure(format!("missing U{index}.Count")))
                })
                .collect::<std::result::Result<_, _>>()?;
            sim.mode(Mode::Run).map_err(failure)?;
            let mut expected = vec![0i16; count];
            for step in &pattern {
                for (index, expected_count) in expected.iter_mut().enumerate() {
                    let on = step.get(index).copied().unwrap_or(false);
                    sim.plc
                        .memory
                        .set_input(Address::new(Area::Input, index), Value::Bool(on))
                        .map_err(failure)?;
                    if on {
                        *expected_count += 1;
                    }
                }
                sim.tick(false).map_err(failure)?;
                for (index, address) in addresses.iter().enumerate() {
                    prop_assert_eq!(
                        sim.plc.memory.read(*address).map_err(failure)?,
                        Value::Int(expected[index]),
                        "instance {} after {:?}",
                        index,
                        step
                    );
                }
            }
        }
    }
}

#[test]
fn ladder_call_with_condition_and_inout_copies_only_when_called() -> Result {
    let profile = Profile::builtin("siemens")?;
    let interface = PouInterface {
        inputs: vec![
            PouVar::new("Inc", PouType::Int),
            PouVar::new("En", PouType::Bool),
        ],
        outputs: vec![PouVar::new("Out", PouType::Int)],
        inouts: vec![PouVar::new("Total", PouType::Int)],
        locals: vec![],
        temps: vec![],
    };
    let body: Diagram = "NO(En) ADD(Total, Inc, Total)\nNO(En) MOVE(Total, Out)".parse()?;
    let mut project = Project::free("InOut", "siemens")?;
    project.program = "NO(I0.0) USE(U1, Acc, MW0, TRUE, MW1, MW2)".parse()?;
    project.pous = vec![Pou::function_block("Acc", interface, PouBody::Ladder(body))];
    let mut sim = Simulation::new(&project)?;
    let inc = profile.address("MW0")?;
    let out = profile.address("MW1")?;
    let total = profile.address("MW2")?;
    let start = profile.address("I0.0")?;
    sim.mode(Mode::Run)?;
    sim.plc.memory.write(inc, Value::Int(3))?;
    sim.plc.memory.write(total, Value::Int(10))?;
    // Rung false: wrapper is not called, neither Out nor InOut changes.
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.read(out)?, Value::Int(0));
    assert_eq!(sim.plc.memory.read(total)?, Value::Int(10));
    // Rung true: Total accumulates, Out receives the updated value.
    sim.plc.memory.set_input(start, Value::Bool(true))?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.read(total)?, Value::Int(13));
    assert_eq!(sim.plc.memory.read(out)?, Value::Int(13));
    sim.plc.memory.set_input(start, Value::Bool(false))?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.read(total)?, Value::Int(13));
    assert_eq!(sim.plc.memory.read(out)?, Value::Int(13));
    Ok(())
}

#[test]
fn internal_timers_and_counters_are_per_fb_instance() -> Result {
    let profile = Profile::builtin("siemens")?;
    let timer_interface = PouInterface {
        inputs: vec![PouVar::new("IN", PouType::Bool)],
        outputs: vec![PouVar::new("OUT", PouType::Bool)],
        inouts: vec![],
        locals: vec![PouVar::new("Timer", PouType::Ton)],
        temps: vec![],
    };
    let timer_body: Diagram = "NO(IN) TON(Timer, T#40ms)\nNO(Timer) COIL(OUT)".parse()?;
    let counter_interface = PouInterface {
        inputs: vec![PouVar::new("IN", PouType::Bool)],
        outputs: vec![PouVar::new("OUT", PouType::Bool)],
        inouts: vec![],
        locals: vec![PouVar::new("Counter", PouType::Ctu)],
        temps: vec![],
    };
    let counter_body: Diagram = "NO(IN) CTU(Counter, 2)\nNO(Counter) COIL(OUT)".parse()?;
    let mut project = Project::free("PerInstance", "siemens")?;
    project.program = "USE(U1, Delay, I0.0, Q0.0)\nUSE(U2, Delay, I0.1, Q0.1)".parse()?;
    project.pous = vec![
        Pou::function_block("Delay", timer_interface, PouBody::Ladder(timer_body)),
        Pou::function_block(
            "Count",
            counter_interface.clone(),
            PouBody::Ladder(counter_body.clone()),
        ),
    ];
    let mut sim = Simulation::new(&project)?;
    assert!(
        sim.instance_dbs
            .instance("U1")
            .is_some_and(|db| db.timers.iter().any(|label| label == "U1.Timer"))
    );
    let u1 = sim
        .internal_instances
        .resolve("U1.Timer")
        .ok_or("missing U1.Timer")?;
    let u2 = sim
        .internal_instances
        .resolve("U2.Timer")
        .ok_or("missing U2.Timer")?;
    assert_ne!(u1, u2);
    assert!(u1.index >= profile.memory.timers);
    assert!(u2.index >= profile.memory.timers);
    assert_eq!(
        sim.label(Address::new(Area::TimerEt, u1.index)),
        "U1.Timer.ET"
    );
    let var = sim.variable("U2.Timer.ET")?;
    assert_eq!(sim.observe(&var)?, Value::Time(0));

    sim.mode(Mode::Run)?;
    let in1 = Address::new(Area::Input, 0);
    for _ in 0..5 {
        sim.plc.memory.set_input(in1, Value::Bool(true))?;
        sim.tick(false)?;
    }
    assert_eq!(
        sim.plc.memory.read(Address::new(Area::Output, 0))?,
        Value::Bool(true)
    );
    assert_eq!(
        sim.plc.memory.read(Address::new(Area::Output, 1))?,
        Value::Bool(false)
    );

    let mut counter_project = Project::free("Counters", "siemens")?;
    counter_project.program = "USE(C1, Count, I0.0, Q0.0)\nUSE(C2, Count, I0.1, Q0.1)".parse()?;
    counter_project.pous = vec![Pou::function_block(
        "Count",
        counter_interface,
        PouBody::Ladder(counter_body),
    )];
    let mut counters = Simulation::new(&counter_project)?;
    assert!(counters.internal_instances.resolve("C1.Counter").is_some());
    counters.mode(Mode::Run)?;
    let c_in1 = Address::new(Area::Input, 0);
    for _ in 0..2 {
        counters.plc.memory.set_input(c_in1, Value::Bool(true))?;
        counters.tick(false)?;
        counters.plc.memory.set_input(c_in1, Value::Bool(false))?;
        counters.tick(false)?;
    }
    assert_eq!(
        counters.plc.memory.read(Address::new(Area::Output, 0))?,
        Value::Bool(true)
    );
    assert_eq!(
        counters.plc.memory.read(Address::new(Area::Output, 1))?,
        Value::Bool(false)
    );
    Ok(())
}

#[test]
fn legacy_fb_use_rungs_still_work_without_conversion_loss() -> Result {
    // Projects without POUs keep the legacy path byte-for-byte.
    let mut project = Project::free("Legacy", "siemens")?;
    project.program =
        "USE(U1, Delay, I0.0, Q0.0)\nFB(Delay, IN, OUT)\nNO(IN) TON(T1, T#20ms) COIL(OUT)\nEND()"
            .parse()?;
    let mut sim = Simulation::new(&project)?;
    assert!(sim.instance_dbs.is_empty());
    assert!(sim.internal_instances.resolve("U1.T1").is_some());
    sim.mode(Mode::Run)?;
    sim.plc
        .memory
        .set_input(Address::new(Area::Input, 0), Value::Bool(true))?;
    sim.tick(false)?;
    sim.tick(false)?;
    sim.tick(false)?;
    assert_eq!(
        sim.plc.memory.read(Address::new(Area::Output, 0))?,
        Value::Bool(true)
    );
    Ok(())
}

#[test]
fn nested_fb_instances_get_their_own_scoped_db() -> Result {
    let profile = Profile::builtin("siemens")?;
    let inner_interface = PouInterface {
        inputs: vec![PouVar::new("IN", PouType::Bool)],
        outputs: vec![PouVar::new("OUT", PouType::Bool)],
        inouts: vec![],
        locals: vec![PouVar::new("Count", PouType::Int)],
        temps: vec![],
    };
    let inner = Pou::function_block(
        "Inner",
        inner_interface,
        PouBody::Ladder("NO(IN) ADD(Count, 1, Count)\nNO(IN) EQ(Count, 2) COIL(OUT)".parse()?),
    );
    let outer_interface = PouInterface {
        inputs: vec![PouVar::new("IN", PouType::Bool)],
        outputs: vec![PouVar::new("OUT", PouType::Bool)],
        inouts: vec![],
        locals: vec![PouVar::new("Child", PouType::Named("Inner".into()))],
        temps: vec![],
    };
    let outer = Pou::function_block(
        "Outer",
        outer_interface,
        PouBody::Ladder("USE(Child, Inner, IN, OUT)".parse()?),
    );
    let mut project = Project::free("Nested", "siemens")?;
    project.program = "USE(U1, Outer, I0.0, Q0.0)\nUSE(U2, Outer, I0.1, Q0.1)".parse()?;
    project.pous = vec![inner, outer];
    let mut sim = Simulation::new(&project)?;
    let inner_count = sim
        .instance_dbs
        .resolve("U1.Child.Count")
        .ok_or("missing U1.Child.Count")?;
    assert!(sim.instance_dbs.resolve("U2.Child.Count").is_some());
    assert_eq!(sim.instance_dbs.len(), 4);
    assert_eq!(sim.label(inner_count), "DB2.DBW2");
    sim.mode(Mode::Run)?;
    for _ in 0..2 {
        sim.plc
            .memory
            .set_input(Address::new(Area::Input, 0), Value::Bool(true))?;
        sim.tick(false)?;
    }
    assert_eq!(sim.plc.memory.read(inner_count)?, Value::Int(2));
    assert_eq!(
        sim.plc.memory.read(Address::new(Area::Output, 0))?,
        Value::Bool(true)
    );
    assert_eq!(
        sim.plc.memory.read(Address::new(Area::Output, 1))?,
        Value::Bool(false)
    );
    assert_eq!(profile.format(Address::new(Area::Input, 0)), "I0.0");
    Ok(())
}

#[test]
fn retaining_whole_instance_keeps_all_fields_and_resets_other_instance() -> Result {
    let project = project("5", &["U1"])?;
    let mut sim = Simulation::new(&project)?;
    let u1_count = sim
        .instance_dbs
        .resolve("U1.Count")
        .ok_or("missing U1.Count")?;
    let u2_count = sim
        .instance_dbs
        .resolve("U2.Count")
        .ok_or("missing U2.Count")?;
    sim.mode(Mode::Run)?;
    for _ in 0..2 {
        sim.input(Address::new(Area::Input, 0), Value::Bool(true))?;
        sim.input(Address::new(Area::Input, 1), Value::Bool(true))?;
        sim.tick(false)?;
    }
    assert_eq!(sim.plc.memory.read(u1_count)?, Value::Int(7));
    assert_eq!(sim.plc.memory.read(u2_count)?, Value::Int(7));
    sim.input(Address::new(Area::Input, 0), Value::Bool(false))?;
    sim.input(Address::new(Area::Input, 1), Value::Bool(false))?;
    sim.restart(false)?;
    assert_eq!(sim.plc.memory.read(u1_count)?, Value::Int(7));
    assert_eq!(sim.plc.memory.read(u2_count)?, Value::Int(5));
    // Siemens DB number selector retains the same whole instance.
    let mut by_db = project.clone();
    by_db.scenarios[0].retain = vec!["DB1".into()];
    let mut sim_db = Simulation::new(&by_db)?;
    let a = sim_db
        .instance_dbs
        .resolve("U1.Count")
        .ok_or("missing U1.Count")?;
    sim_db.mode(Mode::Run)?;
    for _ in 0..2 {
        sim_db.input(Address::new(Area::Input, 0), Value::Bool(true))?;
        sim_db.input(Address::new(Area::Input, 1), Value::Bool(true))?;
        sim_db.tick(false)?;
    }
    sim_db.input(Address::new(Area::Input, 0), Value::Bool(false))?;
    sim_db.input(Address::new(Area::Input, 1), Value::Bool(false))?;
    sim_db.restart(false)?;
    assert_eq!(sim_db.plc.memory.read(a)?, Value::Int(7));
    Ok(())
}

#[test]
fn project_converts_pou_ladder_body_and_renames_tags() -> Result {
    let mut project = Project::free("Convert", "siemens")?;
    project.tags.insert("OLD".into(), "I0.0".into());
    project.tags.insert("LAMP".into(), "Q0.0".into());
    let interface = PouInterface {
        inputs: vec![PouVar::new("IN", PouType::Bool)],
        outputs: vec![PouVar::new("OUT", PouType::Bool)],
        inouts: vec![],
        locals: vec![PouVar::new("Count", PouType::Int)],
        temps: vec![],
    };
    project.pous = vec![Pou::function_block(
        "Relay",
        interface,
        PouBody::Ladder("NO(OLD) ADD(Count, 1, Count)\nNO(OLD) COIL(OUT)".parse()?),
    )];
    project.program = "USE(U1, Relay, OLD, LAMP)".parse()?;
    let converted = project.converted(Profile::builtin("slc")?)?;
    let slc = Profile::builtin("slc")?;
    let mut sim = Simulation::new(&converted)?;
    let count = sim
        .instance_dbs
        .resolve("U1.Count")
        .ok_or("missing U1.Count")?;
    assert_eq!(sim.label(count), "U1.Count");
    sim.mode(Mode::Run)?;
    let input = slc.address("I:0/0")?;
    sim.plc.memory.set_input(input, Value::Bool(true))?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.read(count)?, Value::Int(1));
    assert_eq!(
        sim.plc.memory.read(slc.address("O:0/0")?)?,
        Value::Bool(true)
    );

    let mut renamed = project.clone();
    renamed.rename_tag("OLD", "NEW")?;
    assert!(renamed.tags.contains_key("NEW"));
    assert!(!renamed.tags.contains_key("OLD"));
    let mut sim = Simulation::new(&renamed)?;
    let count = sim
        .instance_dbs
        .resolve("U1.Count")
        .ok_or("missing U1.Count")?;
    sim.mode(Mode::Run)?;
    sim.plc
        .memory
        .set_input(Address::new(Area::Input, 0), Value::Bool(true))?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.read(count)?, Value::Int(1));
    Ok(())
}

#[test]
fn hot_swap_recompiles_pou_body_and_keeps_instance_db_state() -> Result {
    let project = project("5", &[])?;
    let mut sim = Simulation::new(&project)?;
    let count = sim
        .instance_dbs
        .resolve("U1.Count")
        .ok_or("missing U1.Count")?;
    sim.mode(Mode::Run)?;
    sim.plc
        .memory
        .set_input(Address::new(Area::Input, 0), Value::Bool(true))?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.read(count)?, Value::Int(6));

    let mut updated = project.clone();
    updated.pous = vec![Pou::function_block(
        "Counter",
        updated.pous[0].interface.clone(),
        PouBody::Ladder("NO(IN) ADD(Count, 2, Count)\nNO(IN) EQ(Count, 12) COIL(OUT)".parse()?),
    )];
    sim.hot_swap(&updated)?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.read(count)?, Value::Int(8));
    Ok(())
}

#[test]
fn fc_outputs_reset_to_declared_initial_between_conditional_calls() -> Result {
    let profile = Profile::builtin("siemens")?;
    let interface = |initial: Option<&str>| {
        let output = match initial {
            Some(value) => PouVar::new("Out", PouType::Int).with_initial(value),
            None => PouVar::new("Out", PouType::Int),
        };
        PouInterface {
            inputs: vec![PouVar::new("In", PouType::Bool)],
            outputs: vec![output],
            inouts: vec![],
            locals: vec![],
            temps: vec![],
        }
    };
    let body: clp_scenario::PouBody = PouBody::Ladder("NO(In) MOVE(5, Out)".parse()?);
    let mut project = Project::free("FC state", "siemens")?;
    project.program = "FC(Gate, I0.0, MW0)\nFC(Plain, I0.1, MW2)".parse()?;
    project.pous = vec![
        Pou::function("Gate", interface(Some("7")), body.clone()),
        Pou::function("Plain", interface(None), body),
    ];
    let mut sim = Simulation::new(&project)?;
    let gate = profile.address("MW0")?;
    let plain = profile.address("MW2")?;
    let in0 = Address::new(Area::Input, 0);
    let in1 = Address::new(Area::Input, 1);
    sim.mode(Mode::Run)?;
    sim.plc.memory.set_input(in0, Value::Bool(true))?;
    sim.plc.memory.set_input(in1, Value::Bool(true))?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.read(gate)?, Value::Int(5));
    assert_eq!(sim.plc.memory.read(plain)?, Value::Int(5));

    // Next calls take the false branch: outputs must not keep the old 5.
    sim.plc.memory.set_input(in0, Value::Bool(false))?;
    sim.plc.memory.set_input(in1, Value::Bool(false))?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.read(gate)?, Value::Int(7));
    assert_eq!(sim.plc.memory.read(plain)?, Value::Int(0));
    Ok(())
}

#[test]
fn legacy_subroutines_keep_targets_with_pou_and_st() -> Result {
    let mut project = Project::free("Legacy targets", "siemens")?;
    project.program = "\
        CALL(Work)\n\
        NO(I0.1) COIL(Q0.4)\n\
        SUBROUTINE(Work)\n\
        JMP(skip)\n\
        COIL(Q0.0)\n\
        LABEL(skip)\n\
        NO(I0.0) COIL(Q0.1)\n\
        END()\n"
        .parse()?;
    let interface = PouInterface {
        inputs: vec![PouVar::new("X", PouType::Bool)],
        outputs: vec![PouVar::new("Y", PouType::Bool)],
        inouts: vec![],
        locals: vec![],
        temps: vec![],
    };
    project.pous = vec![Pou::function(
        "Pass",
        interface,
        PouBody::Ladder("NO(X) COIL(Y)".parse()?),
    )];
    project.st = Some("Q0.3 := Q0.4;".into());
    let mut sim = Simulation::new(&project)?;
    sim.mode(Mode::Run)?;
    sim.plc
        .memory
        .set_input(Address::new(Area::Input, 0), Value::Bool(true))?;
    sim.plc
        .memory
        .set_input(Address::new(Area::Input, 1), Value::Bool(true))?;
    sim.tick(false)?;
    let output = |index: usize| -> Result<Value> {
        Ok(sim.plc.memory.read(Address::new(Area::Output, index))?)
    };
    assert_eq!(output(0)?, Value::Bool(false), "JMP(skip) skips Q0.0");
    assert_eq!(output(1)?, Value::Bool(true), "subroutine after LABEL runs");
    assert_eq!(output(3)?, Value::Bool(true), "ST main runs");
    assert_eq!(output(4)?, Value::Bool(true), "Ladder main runs");
    Ok(())
}

#[test]
fn ladder_and_st_pou_bodies_share_ctud_sr_rs_behaviour() -> Result {
    let interface = || PouInterface {
        inputs: vec![
            PouVar::new("Up", PouType::Bool),
            PouVar::new("Down", PouType::Bool),
            PouVar::new("Rst", PouType::Bool),
            PouVar::new("SetIn", PouType::Bool),
        ],
        outputs: vec![
            PouVar::new("Qu", PouType::Bool),
            PouVar::new("Qd", PouType::Bool),
            PouVar::new("SrOut", PouType::Bool),
            PouVar::new("RsOut", PouType::Bool),
        ],
        inouts: vec![],
        locals: vec![
            PouVar::new("Counter", PouType::Ctud),
            PouVar::new("LatchSr", PouType::Sr),
            PouVar::new("LatchRs", PouType::Rs),
        ],
        temps: vec![],
    };
    let ladder_body: PouBody = PouBody::Ladder(
        "\
        NO(Up) CTUD(Counter, 3, Down, Rst)\n\
        NO(Counter.QU) COIL(Qu)\n\
        NO(Counter.QD) COIL(Qd)\n\
        NO(SetIn) SR(LatchSr, Rst)\n\
        NO(SetIn) RS(LatchRs, Rst)\n\
        NO(LatchSr.Q1) COIL(SrOut)\n\
        NO(LatchRs.Q1) COIL(RsOut)"
            .parse()?,
    );
    let st_body = PouBody::St(
        "\
        Counter(CU := Up, CD := Down, PV := 3, R := Rst);\n\
        Qu := Counter.QU;\n\
        Qd := Counter.QD;\n\
        LatchSr(S1 := SetIn, R := Rst);\n\
        LatchRs(S := SetIn, R1 := Rst);\n\
        SrOut := LatchSr.Q1;\n\
        RsOut := LatchRs.Q1;"
            .into(),
    );
    let sequence: [[bool; 4]; 16] = [
        [true, false, false, false],
        [true, false, false, true],
        [false, false, false, false],
        [false, true, false, false],
        [false, false, true, false],
        [true, false, true, true],
        [false, false, false, false],
        [true, true, false, false],
        [false, false, false, true],
        [true, false, false, false],
        [false, false, false, false],
        [true, false, false, true],
        [false, false, false, false],
        [true, false, false, false],
        [false, true, false, false],
        [false, false, true, true],
    ];
    let expected_cv = [1, 1, 1, 0, 0, 0, 0, 0, 0, 1, 1, 2, 2, 3, 2, 0];
    let run = |body: PouBody| -> Result<(Vec<Vec<Value>>, Vec<Value>)> {
        let mut project = Project::free("POU FBs", "siemens")?;
        project.program =
            "USE(U1, Bundle, I0.0, I0.1, I0.2, I0.3, Q0.0, Q0.1, Q0.2, Q0.3)".parse()?;
        project.pous = vec![Pou::function_block("Bundle", interface(), body)];
        let mut sim = Simulation::new(&project)?;
        sim.mode(Mode::Run)?;
        let cv = sim.variable("U1.Counter.CV")?;
        let mut outputs = Vec::new();
        let mut cvs = Vec::new();
        for [up, down, reset, set] in sequence {
            for (index, value) in [up, down, reset, set].into_iter().enumerate() {
                sim.plc
                    .memory
                    .set_input(Address::new(Area::Input, index), Value::Bool(value))?;
            }
            sim.tick(false)?;
            let row = (0..4)
                .map(|index| sim.plc.memory.read(Address::new(Area::Output, index)))
                .collect::<std::result::Result<Vec<_>, _>>()?;
            outputs.push(row);
            cvs.push(sim.observe(&cv)?);
        }
        Ok((outputs, cvs))
    };
    let (ladder_outputs, ladder_cvs) = run(ladder_body)?;
    let (st_outputs, st_cvs) = run(st_body)?;
    assert_eq!(ladder_outputs, st_outputs);
    assert_eq!(ladder_cvs, st_cvs);
    for (scan, &cv) in expected_cv.iter().enumerate() {
        assert_eq!(st_cvs[scan], Value::Int(cv), "CV divergiu no scan {scan}");
    }
    for index in 0..4 {
        assert!(
            st_outputs.iter().any(|row| row[index] == Value::Bool(true)),
            "saída {index} nunca ligou"
        );
    }
    Ok(())
}

#[test]
fn st_pou_body_runs_with_instance_db_initial_and_reset_temps() -> Result {
    let interface = PouInterface {
        inputs: vec![PouVar::new("IN", PouType::Bool)],
        outputs: vec![PouVar::new("OUT", PouType::Bool)],
        inouts: vec![],
        locals: vec![PouVar::new("Count", PouType::Int).with_initial("2")],
        temps: vec![PouVar::new("Scratch", PouType::Int)],
    };
    let body = "IF IN THEN Count := Count + 1; END_IF;\nScratch := Count;\nOUT := Scratch >= 5;";
    let fb = Pou::function_block("StCounter", interface, PouBody::St(body.into()));
    let mut project = Project::free("ST POU", "siemens")?;
    project.program = "USE(U1, StCounter, I0.0, Q0.0)\nUSE(U2, StCounter, I0.1, Q0.1)".parse()?;
    project.pous = vec![fb];
    let mut sim = Simulation::new(&project)?;
    let u1 = sim
        .instance_dbs
        .resolve("U1.Count")
        .ok_or("missing U1.Count")?;
    let u2 = sim
        .instance_dbs
        .resolve("U2.Count")
        .ok_or("missing U2.Count")?;
    assert_eq!(sim.plc.memory.read(u1)?, Value::Int(2));
    sim.mode(Mode::Run)?;
    let input = Address::new(Area::Input, 0);
    for _ in 0..3 {
        sim.plc.memory.set_input(input, Value::Bool(true))?;
        sim.tick(false)?;
    }
    assert_eq!(sim.plc.memory.read(u1)?, Value::Int(5));
    assert_eq!(sim.plc.memory.read(u2)?, Value::Int(2));
    assert_eq!(
        sim.plc.memory.read(Address::new(Area::Output, 0))?,
        Value::Bool(true)
    );
    assert_eq!(
        sim.plc.memory.read(Address::new(Area::Output, 1))?,
        Value::Bool(false)
    );
    Ok(())
}

#[test]
fn st_main_calls_user_fb_and_fc_through_host() -> Result {
    let fb_interface = PouInterface {
        inputs: vec![PouVar::new("IN", PouType::Bool)],
        outputs: vec![PouVar::new("OUT", PouType::Bool)],
        inouts: vec![],
        locals: vec![PouVar::new("Count", PouType::Int)],
        temps: vec![],
    };
    let latch = Pou::function_block(
        "Latch",
        fb_interface,
        PouBody::Ladder("NO(IN) ADD(Count, 1, Count)\nGT(Count, 0) COIL(OUT)".parse()?),
    );
    let fc_interface = PouInterface {
        inputs: vec![
            PouVar::new("A", PouType::Int),
            PouVar::new("B", PouType::Int),
        ],
        outputs: vec![PouVar::new("Y", PouType::Int)],
        inouts: vec![],
        locals: vec![],
        temps: vec![],
    };
    let soma = Pou::function(
        "Soma",
        fc_interface,
        PouBody::Ladder("ADD(A, B, Y)".parse()?),
    );
    let mut project = Project::free("ST Main", "siemens")?;
    project.program = Diagram::default();
    project.st = Some(
        "\
        VAR Inst : Latch; END_VAR
        Inst(IN := I0.0, OUT => Q0.0);
        Soma(A := MW0, B := 2, Y => MW1);
        "
        .into(),
    );
    project.pous = vec![latch, soma];
    let mut sim = Simulation::new(&project)?;
    let count = sim
        .instance_dbs
        .resolve("Inst.Count")
        .ok_or("missing Inst.Count")?;
    let mw0 = sim.profile.address("MW0")?;
    let mw1 = sim.profile.address("MW1")?;
    sim.mode(Mode::Run)?;
    sim.plc.memory.write(mw0, Value::Int(10))?;
    sim.plc
        .memory
        .set_input(Address::new(Area::Input, 0), Value::Bool(true))?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.read(count)?, Value::Int(1));
    assert_eq!(
        sim.plc.memory.read(Address::new(Area::Output, 0))?,
        Value::Bool(true)
    );
    assert_eq!(sim.plc.memory.read(mw1)?, Value::Int(12));
    Ok(())
}

#[test]
fn st_fc_call_uses_declared_initial_for_omitted_input() -> Result {
    let interface = PouInterface {
        inputs: vec![
            PouVar::new("A", PouType::Int).with_initial("5"),
            PouVar::new("B", PouType::Int),
        ],
        outputs: vec![PouVar::new("Y", PouType::Int)],
        inouts: vec![],
        locals: vec![],
        temps: vec![],
    };
    let default_add = Pou::function(
        "DefaultAdd",
        interface,
        PouBody::Ladder("ADD(A, B, Y)".parse()?),
    );
    let mut project = Project::free("FC defaults", "siemens")?;
    project.program = Diagram::default();
    project.st = Some("DefaultAdd(B := 2, Y => MW0);".into());
    project.pous = vec![default_add];
    let mut sim = Simulation::new(&project)?;
    let mw0 = sim.profile.address("MW0")?;
    sim.mode(Mode::Run)?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.read(mw0)?, Value::Int(7));
    Ok(())
}

#[test]
fn st_pou_body_can_call_nested_fb_instance() -> Result {
    let inner_interface = PouInterface {
        inputs: vec![PouVar::new("IN", PouType::Bool)],
        outputs: vec![PouVar::new("OUT", PouType::Bool)],
        inouts: vec![],
        locals: vec![PouVar::new("Count", PouType::Int)],
        temps: vec![],
    };
    let inner = Pou::function_block(
        "Inner",
        inner_interface,
        PouBody::St("IF IN THEN Count := Count + 1; END_IF;\nOUT := Count >= 2;".into()),
    );
    let outer_interface = PouInterface {
        inputs: vec![PouVar::new("IN", PouType::Bool)],
        outputs: vec![PouVar::new("OUT", PouType::Bool)],
        inouts: vec![],
        locals: vec![PouVar::new("Child", PouType::Named("Inner".into()))],
        temps: vec![],
    };
    let outer = Pou::function_block(
        "Outer",
        outer_interface,
        PouBody::St("Child(IN := IN, OUT => OUT);".into()),
    );
    let mut project = Project::free("Nested ST", "siemens")?;
    project.program = "USE(U1, Outer, I0.0, Q0.0)".parse()?;
    project.pous = vec![inner, outer];
    let mut sim = Simulation::new(&project)?;
    let count = sim
        .instance_dbs
        .resolve("U1.Child.Count")
        .ok_or("missing U1.Child.Count")?;
    sim.mode(Mode::Run)?;
    let input = Address::new(Area::Input, 0);
    sim.plc.memory.set_input(input, Value::Bool(true))?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.read(count)?, Value::Int(1));
    assert_eq!(
        sim.plc.memory.read(Address::new(Area::Output, 0))?,
        Value::Bool(false)
    );
    sim.plc.memory.set_input(input, Value::Bool(true))?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.read(count)?, Value::Int(2));
    assert_eq!(
        sim.plc.memory.read(Address::new(Area::Output, 0))?,
        Value::Bool(true)
    );
    Ok(())
}
