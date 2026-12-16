//! Regression coverage for T-40 (FB internal instances) and D-26 (TP PT in RUN).
use clp_core::{Address, Area, Mode, ProcessImage, Value};
use clp_profiles::Profile;
use clp_scenario::{Project, Simulation};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn set_tag(sim: &mut Simulation, name: &str, value: bool) -> Result<()> {
    let variable = sim.variable(name)?;
    let clp_scenario::Variable::Address(address) = variable else {
        return Err(format!("{name} is not an address variable").into());
    };
    if address.area.is_input() {
        sim.input(address, Value::Bool(value))?;
    } else {
        sim.plc.memory.write(address, Value::Bool(value))?;
    }
    Ok(())
}

fn observe(sim: &Simulation, name: &str) -> Result<Value> {
    let variable = sim.variable(name)?;
    Ok(sim.observe(&variable)?)
}

fn pulse(sim: &mut Simulation, name: &str) -> Result<()> {
    set_tag(sim, name, true)?;
    sim.tick(false)?;
    set_tag(sim, name, false)?;
    sim.tick(false)?;
    Ok(())
}

#[test]
fn fb_internal_counter_is_labeled_and_retain_targets_only_its_use() -> Result<()> {
    let mut project = Project::free("FB retain", "siemens")?;
    for (name, address) in [
        ("START", "I0.0"),
        ("STOP", "I0.1"),
        ("MAIN_START", "I0.2"),
        ("LAMP", "Q0.0"),
        ("LAMP2", "Q0.1"),
        ("MAIN", "Q0.2"),
    ] {
        project.tags.insert(name.into(), address.into());
    }
    project.program = "NO(MAIN_START) CTU(C0, 2) COIL(MAIN)\n\
        USE(U1, Count, START, LAMP)\n\
        USE(U2, Count, STOP, LAMP2)\n\
        FB(Count, IN, OUT)\n\
        NO(IN) CTU(C0, 2) COIL(OUT)\n\
        END()"
        .parse()?;
    project.scenarios[0].scan_ms = 10;
    project.scenarios[0].duration_ms = 1000;
    project.scenarios[0].retain = vec!["U1.C0".into()];
    let mut sim = Simulation::new(&project)?;
    let hidden: Vec<(Address, String)> = sim
        .internal_instances
        .iter()
        .map(|(address, label)| (address, label.to_owned()))
        .collect();
    assert_eq!(
        hidden
            .iter()
            .map(|(_, label)| label.as_str())
            .collect::<Vec<_>>(),
        ["U1.C0", "U2.C0"]
    );
    let main_counter = sim.profile.address("C0")?;
    assert_ne!(hidden[0].0, main_counter);
    assert_ne!(hidden[1].0, main_counter);
    assert_ne!(hidden[0].0, hidden[1].0);
    let u1_cv = Address::new(Area::CounterCv, hidden[0].0.index);
    let watched = sim.monitored();
    assert!(watched.contains(&hidden[0].0));
    assert!(watched.contains(&u1_cv));
    assert_eq!(sim.label(hidden[0].0), "U1.C0");
    assert_eq!(sim.label(u1_cv), "U1.C0.CV");
    assert_eq!(observe(&sim, "U1.C0.CV")?, Value::Int(0));

    sim.mode(Mode::Run)?;
    pulse(&mut sim, "START")?;
    pulse(&mut sim, "START")?;
    assert_eq!(observe(&sim, "LAMP")?, Value::Bool(true));
    assert_eq!(observe(&sim, "LAMP2")?, Value::Bool(false));
    assert_eq!(observe(&sim, "MAIN")?, Value::Bool(false));
    assert_eq!(observe(&sim, "U1.C0.CV")?, Value::Int(2));
    assert_eq!(observe(&sim, "U2.C0.CV")?, Value::Int(0));
    assert_eq!(observe(&sim, "C0.CV")?, Value::Int(0));

    sim.restart(false)?;
    assert_eq!(observe(&sim, "U1.C0.CV")?, Value::Int(2));
    assert_eq!(observe(&sim, "U2.C0.CV")?, Value::Int(0));
    assert_eq!(observe(&sim, "C0.CV")?, Value::Int(0));
    sim.restart(true)?;
    assert_eq!(observe(&sim, "U1.C0.CV")?, Value::Int(0));

    // Retaining the visible main C0 must not retain the hidden FB instances.
    project.scenarios[0].retain = vec!["C0".into()];
    let mut sim = Simulation::new(&project)?;
    sim.mode(Mode::Run)?;
    pulse(&mut sim, "START")?;
    pulse(&mut sim, "START")?;
    pulse(&mut sim, "MAIN_START")?;
    pulse(&mut sim, "MAIN_START")?;
    assert_eq!(observe(&sim, "C0.CV")?, Value::Int(2));
    assert_eq!(observe(&sim, "U1.C0.CV")?, Value::Int(2));
    sim.restart(false)?;
    assert_eq!(observe(&sim, "C0.CV")?, Value::Int(2));
    assert_eq!(observe(&sim, "U1.C0.CV")?, Value::Int(0));
    assert_eq!(observe(&sim, "U2.C0.CV")?, Value::Int(0));
    Ok(())
}

#[test]
fn fb_internal_retain_label_follows_profile_conversion() -> Result<()> {
    let mut project = Project::free("FB retain convert", "siemens")?;
    for (name, address) in [
        ("START", "I0.0"),
        ("STOP", "I0.1"),
        ("LAMP", "Q0.0"),
        ("LAMP2", "Q0.1"),
    ] {
        project.tags.insert(name.into(), address.into());
    }
    project.program = "USE(U1, Count, START, LAMP)\n\
        USE(U2, Count, STOP, LAMP2)\n\
        FB(Count, IN, OUT)\n\
        NO(IN) CTU(C0, 2) COIL(OUT)\n\
        END()"
        .parse()?;
    project.scenarios[0].retain = vec!["U1.C0".into()];
    let slc = project.converted(Profile::builtin("slc")?)?;
    assert_eq!(slc.scenarios[0].retain, ["U1.C5:0"]);
    let mut sim = Simulation::new(&slc)?;
    sim.mode(Mode::Run)?;
    pulse(&mut sim, "START")?;
    pulse(&mut sim, "START")?;
    assert_eq!(observe(&sim, "U1.C5:0.CV")?, Value::Int(2));
    sim.restart(false)?;
    assert_eq!(observe(&sim, "U1.C5:0.CV")?, Value::Int(2));
    assert_eq!(observe(&sim, "U2.C5:0.CV")?, Value::Int(0));

    let back = slc.converted(Profile::builtin("siemens")?)?;
    assert_eq!(back.scenarios[0].retain, ["U1.C0"]);
    let sim = Simulation::new(&back)?;
    assert_eq!(observe(&sim, "U1.C0.CV")?, Value::Int(0));
    Ok(())
}

#[test]
fn tp_after_expiry_tracks_current_pt_without_reenergizing_q() -> Result<()> {
    let mut project = Project::free("TP PT", "siemens")?;
    for (name, address) in [("IN", "I0.0"), ("OUT", "Q0.0"), ("PT", "MT0")] {
        project.tags.insert(name.into(), address.into());
    }
    project.program = "NO(IN) TP(T1, PT) COIL(OUT)".parse()?;
    project.scenarios[0].scan_ms = 10;
    project.scenarios[0].duration_ms = 1000;
    let mut sim = Simulation::new(&project)?;
    let pt = Address::new(Area::Time, 0);
    let et = Address::new(Area::TimerEt, 1);
    // STOP to RUN is a warm start that zeroes the non-retentive MT0: write PT after entering RUN.
    sim.mode(Mode::Run)?;
    sim.plc.memory.write(pt, Value::Time(100))?;
    set_tag(&mut sim, "IN", true)?;
    assert_eq!(observe(&sim, "OUT")?, Value::Bool(false));
    sim.tick(false)?;
    assert_eq!(observe(&sim, "OUT")?, Value::Bool(true));
    assert_eq!(sim.plc.memory.read(et)?, Value::Time(0));
    let mut expired = false;
    for _ in 0..20 {
        sim.tick(false)?;
        if sim.plc.memory.read(et)? == Value::Time(100) {
            expired = true;
            break;
        }
    }
    assert!(expired, "TP deveria vencer em PT=100 ms");
    assert_eq!(observe(&sim, "OUT")?, Value::Bool(false));

    for (new_pt, want_et) in [(50, 50), (300, 300), (150, 150), (250, 250)] {
        sim.plc.memory.write(pt, Value::Time(new_pt))?;
        sim.tick(false)?;
        assert_eq!(
            sim.plc.memory.read(et)?,
            Value::Time(want_et),
            "ET com PT={new_pt}"
        );
        assert_eq!(
            observe(&sim, "OUT")?,
            Value::Bool(false),
            "Q não pode religar ao trocar PT para {new_pt}"
        );
    }
    set_tag(&mut sim, "IN", false)?;
    sim.tick(false)?;
    assert_eq!(sim.plc.memory.read(et)?, Value::Time(0));
    assert_eq!(observe(&sim, "OUT")?, Value::Bool(false));
    set_tag(&mut sim, "IN", true)?;
    sim.tick(false)?;
    assert_eq!(observe(&sim, "OUT")?, Value::Bool(true));
    assert_eq!(sim.plc.memory.read(et)?, Value::Time(0));
    Ok(())
}
