use clp_core::{Address, Area, Mode, ProcessImage, Value};
use clp_plant::Fault;
use clp_profiles::Profile;
use clp_scenario::{
    Assertion, AssertionKind, Error, LESSONS, Project, Report, Scenario, Simulation, run, verify,
};
use std::path::Path;

fn example(id: &str) -> Result<Project, Error> {
    Project::load(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("scenarios")
            .join(format!("{id}.toml")),
    )
}
macro_rules! lesson_tests {
    ($($name:ident),*)=>{$(
        #[test]
        fn $name()->Result<(),Error>{
            let p=example(stringify!($name))?;
            let report=verify(&p)?;
            assert!(!report.checks.is_empty());
            assert!(report.passed(),"{:#?}",report.checks);
            let lesson=LESSONS.iter().find(|e|e.id==stringify!($name)).ok_or_else(||Error::Invalid("Exemplo não empacotado".into()))?;
            assert_eq!(p,lesson.project()?);
            let encoded=p.to_ron()?.replace('\n',"\r\n");
            assert_eq!(p,Project::parse_ron(&encoded)?);
            assert_eq!(*p.scenario()?,Scenario::parse(&lesson.scenario.replace('\n',"\r\n"))?);
            Ok(())
        }
    )*};
}
lesson_tests!(
    motor, star_delta, panel, conveyor, traffic, tank, tank_pid, pneumatic, elevator, mixer, oven,
    gate, parking, pumps, filling, coldroom, diagnostic
);

#[test]
fn replay_trace_has_stable_order_lf_and_seed() -> Result<(), Error> {
    let mut p = example("oven")?;
    let (mut a, mut b) = (vec![], vec![]);
    let r = run(&p, &mut a)?;
    assert_eq!(r, run(&p, &mut b)?);
    assert_eq!(a, b);
    // Same reference bytes are required on the Windows and Arch CI jobs.
    let digest = a.iter().fold(0xcbf29ce484222325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
    });
    assert_eq!(digest, 0x0c8bc04f89b6e4c2);
    assert!(!a.contains(&b'\r'));
    assert_eq!(
        a.iter().filter(|&&c| c == b'\n').count() as u64,
        r.samples + 1
    );
    let header = String::from_utf8_lossy(&a[..a.iter().position(|&c| c == b'\n').unwrap_or(0)]);
    for column in [
        "time_ms",
        "Q0.0",
        "MW0",
        "T0.ET",
        "C0.CV",
        "tag.TEMP",
        "port.heat",
        "state.actual_temp",
        "$FIRST",
    ] {
        assert!(header.split(',').any(|s| s == column), "{column}");
    }
    p.scenarios[0].seed += 1;
    b.clear();
    run(&p, &mut b)?;
    assert_ne!(a, b);
    Ok(())
}

#[test]
fn failure_explains_first_time_values_and_deadline() -> Result<(), Error> {
    let mut p = example("motor")?;
    p.scenarios[0].assertions = vec![
        Assertion {
            kind: AssertionKind::Always,
            at_ms: None,
            expr: "!KM".into(),
            message: "indício".into(),
            hints: vec![],
        },
        Assertion {
            kind: AssertionKind::By,
            at_ms: Some(95),
            expr: "KM".into(),
            message: "prazo".into(),
            hints: vec![],
        },
        Assertion {
            kind: AssertionKind::At,
            at_ms: Some(108),
            expr: "KM && !START".into(),
            message: "pontual".into(),
            hints: vec![],
        },
    ];
    let r = verify(&p)?;
    assert!(!r.passed());
    assert_eq!(
        r.checks.iter().map(|c| c.time_ms).collect::<Vec<_>>(),
        [100, 95, 108]
    );
    assert!(r.checks[0].to_string().contains("KM=true"));
    assert!(r.checks[0].to_string().contains("indício"));
    p.scenarios[0].assertions[0].expr = "START || BAD_ADDRESS".into();
    assert!(verify(&p).is_err());
    Ok(())
}

#[test]
fn exercise_rejects_empty_submission_for_every_lesson() -> Result<(), Error> {
    for lesson in LESSONS {
        let mut p = lesson.project()?;
        p.program.rungs.clear();
        assert!(!verify(&p)?.passed(), "{}", lesson.id);
    }
    Ok(())
}

#[test]
fn one_diagram_can_drive_the_same_plant_on_a_different_profile() -> Result<(), Error> {
    let mut p = example("motor")?;
    let target = Profile::builtin("mitsubishi")?;
    for token in p.wiring.values_mut().chain(p.tags.values_mut()) {
        *token = target.format(p.profile.address(token)?);
    }
    p.profile = target;
    p.scenarios[0].assertions[0].expr = "Y0".into();
    assert!(verify(&p)?.passed());
    p.wiring.insert("thermal".into(), "Y1".into());
    assert!(Simulation::new(&p).is_err());
    Ok(())
}

#[test]
fn plant_ticks_independently_and_freezes_at_breakpoints() -> Result<(), Error> {
    let mut sim = Simulation::new(&example("conveyor")?)?;
    sim.mode(Mode::Run)?;
    sim.tick(false)?;
    sim.plc.breakpoints.insert(0);
    sim.tick(false)?;
    assert_eq!(sim.now_ms, 20);
    assert_eq!(sim.plant.time_ms, 14);
    sim.tick(false)?;
    assert_eq!(sim.plant.time_ms, 14);
    sim.tick(true)?;
    assert_eq!(sim.plc.clock.scans, 2);
    sim.tick(true)?;
    assert_eq!(sim.plant.time_ms, 35);
    Ok(())
}

#[test]
fn interruption_and_recovery_retains_configured_word() -> Result<(), Error> {
    let mut p = example("motor")?;
    p.scenarios[0].retain.push("MW1".into());
    let mut sim = Simulation::new(&p)?;
    sim.mode(Mode::Run)?;
    let a = Address::new(Area::Word, 1);
    let b = Address::new(Area::Word, 2);
    sim.plc.memory.write(a, Value::Int(2))?;
    sim.plc.memory.write(b, Value::Int(3))?;
    sim.inject("power", Some(Fault::PowerLoss))?;
    sim.tick(false)?;
    assert_eq!(sim.plc.mode(), Mode::Stop);
    sim.inject("power", None)?;
    assert_eq!(sim.plc.mode(), Mode::Run);
    assert_eq!(sim.plc.memory.read(a)?, Value::Int(2));
    assert_eq!(sim.plc.memory.read(b)?, Value::Int(0));
    Ok(())
}

#[test]
fn convert_the_whole_lesson_and_replay_in_each_dialect() -> Result<(), Error> {
    let mut project = example("motor")?;
    project.scenarios[0].events[0].target = "I0.0".into();
    project.scenarios[0].retain.push("M0.2".into());
    project.scenarios[0].assertions[0].expr = "Q0.0==true && (I0.0||KM)".into();
    project.program =
        "{ NO(I0.0) | NO(Q0.0) } NC(STOP) NO(PERMIT) NC(THERMAL) COIL(Q0.0)".parse()?;
    for (id, _) in clp_profiles::BUILTINS {
        let converted = project.converted(Profile::builtin(id)?)?;
        assert!(verify(&converted)?.passed(), "{id}");
        assert_eq!(converted, Project::parse_ron(&converted.to_ron()?)?);
        if *id == "mitsubishi" {
            let s = converted.scenario()?;
            assert_eq!(s.events[0].target, "X0");
            assert_eq!(s.assertions[0].expr, "Y0==true && (X0||KM)");
            assert_eq!(s.retain, ["M2"]);
            assert_eq!(converted.tags["KM"], "Y0");
        }
    }
    assert_eq!(project.tags["KM"], "Q0.0");
    assert!(
        example("oven")?
            .converted(Profile::builtin("clic")?)
            .is_err()
    );
    Ok(())
}

#[test]
fn conversion_preserves_labels_and_fb_formals() -> Result<(), Error> {
    let mut project = example("motor")?;
    project.program =
        "LABEL(T0)\nUSE(C0,MyBlock,I1.0,Q0.0)\nFB(MyBlock,T0,result)\nNO(T0) COIL(result)\nEND()"
            .parse()?;
    let converted = project.converted(Profile::builtin("slc")?)?;
    let source = converted.program.to_string();
    assert!(
        source.contains("USE(C0, MyBlock, I:0/8, O:0/0)"),
        "{source}"
    );
    assert!(source.contains("NO(T0) COIL(result)"));
    assert!(source.contains("LABEL(T0)"));
    Ok(())
}

#[test]
fn panel_horn_blinks_only_while_the_emergency_is_latched() -> Result<(), Error> {
    let mut sim = Simulation::new(&example("panel")?)?;
    sim.mode(Mode::Run)?;
    let horn = |sim: &Simulation| sim.plant.signal("horn").is_ok_and(|v| v.as_number() != 0.0);
    let (mut high, mut low) = (false, false);
    for _ in 0..100 {
        sim.tick(false)?;
        assert!(!horn(&sim), "silent while the mushroom is released");
    }
    sim.plant.set_control("estop", Value::Bool(true))?;
    for _ in 0..100 {
        sim.tick(false)?;
        if horn(&sim) {
            high = true;
        } else {
            low = true;
        }
    }
    assert!(high && low, "the horn must blink");
    sim.plant.set_control("estop", Value::Bool(false))?;
    for _ in 0..5 {
        sim.tick(false)?;
    }
    assert!(!horn(&sim));
    Ok(())
}

#[test]
fn failing_checks_give_tiered_hints_from_vague_to_close() -> Result<(), Error> {
    let mut p = example("motor")?;
    p.program = "COIL(KM)".parse()?;
    let report = verify(&p)?;
    let failed: Vec<_> = report.checks.iter().filter(|c| !c.passed).collect();
    assert!(!failed.is_empty());
    for check in failed {
        let levels = check.assertion.hint_levels();
        assert_eq!(levels, 3, "{}", check.assertion.expr);
        let tiers: Vec<_> = (0..levels).filter_map(|n| check.hint(n)).collect();
        assert_eq!(tiers.len(), 3);
        assert_eq!(
            check.hint(9),
            check.hint(2),
            "past the end repeats the closest"
        );
    }
    let passed = report.checks.iter().find(|c| c.passed);
    assert!(passed.is_none_or(|c| c.hint(0).is_none()));
    // A message with no tiers still serves as the single hint.
    let mut plain = p.scenarios[0].assertions[0].clone();
    plain.hints.clear();
    assert_eq!(plain.hint_levels(), 1);
    assert_eq!(plain.hint(5), Some(plain.message.as_str()));
    Ok(())
}

#[test]
fn gate_strains_against_the_stop_when_the_limit_switch_is_dead() -> Result<(), Error> {
    let strain = |fault: Option<Fault>| -> Result<f32, Error> {
        let mut sim = Simulation::new(&example("gate")?)?;
        sim.inject("opened", fault)?;
        sim.mode(Mode::Run)?;
        sim.plant.set_control("remote", Value::Bool(true))?;
        for _ in 0..1000 {
            sim.tick(false)?;
        }
        Ok(sim
            .state
            .get("strain")
            .map_or(0.0, |v| v.as_number() as f32))
    };
    assert!(strain(None)? < 0.3);
    assert!(strain(Some(Fault::StuckLow))? > 1.0);
    Ok(())
}

#[test]
fn gate_that_ignores_the_photocell_is_caught_by_the_reversal_check() -> Result<(), Error> {
    let mut p = example("gate")?;
    p.program = p
        .program
        .to_string()
        .replace("NO(CAR) NO(CLOSING)", "NO($OFF)")
        .replace("NC(CAR) NC(CLOSED)", "NC(CLOSED)")
        .parse()?;
    let report = verify(&p)?;
    assert!(!report.passed());
    assert!(
        report
            .checks
            .iter()
            .any(|c| !c.passed && c.assertion.message.contains("reverta"))
    );
    Ok(())
}

#[test]
fn parking_that_ignores_the_counter_overflows_the_lot() -> Result<(), Error> {
    let mut p = example("parking")?;
    p.program = p
        .program
        .to_string()
        .replace("NO(ENTRY_WAIT) NC(C0)", "NO(ENTRY_WAIT)")
        .parse()?;
    let report = verify(&p)?;
    assert!(!report.passed());
    assert!(
        report
            .checks
            .iter()
            .any(|c| !c.passed && c.assertion.message.contains("Nunca deixe entrar"))
    );
    Ok(())
}

#[test]
fn parking_with_a_dead_entry_loop_never_shows_the_full_sign() -> Result<(), Error> {
    let mut sim = Simulation::new(&example("parking")?)?;
    sim.inject("entry_loop", Some(Fault::StuckLow))?;
    sim.mode(Mode::Run)?;
    for _ in 0..1600 {
        sim.tick(false)?;
    }
    assert!(
        sim.plant
            .signal("full_sign")
            .is_ok_and(|v| v.as_number() == 0.0)
    );
    assert!(sim.state.get("cars").is_some_and(|v| v.as_number() >= 4.0));
    Ok(())
}

fn pumps_without(changes: &[(&str, &str)]) -> Result<Report, Error> {
    let mut p = example("pumps")?;
    let mut text = p.program.to_string();
    for (from, to) in changes {
        assert!(text.contains(from));
        text = text.replace(from, to);
    }
    p.program = text.parse()?;
    verify(&p)
}

#[test]
fn pumps_that_never_alternate_are_caught() -> Result<(), Error> {
    let report = pumps_without(&[("NO(NEXT) SET(LEAD2)", "NO($OFF) SET(LEAD2)")])?;
    assert!(!report.passed());
    assert!(
        report
            .checks
            .iter()
            .any(|c| !c.passed && c.assertion.message.contains("rodízio"))
    );
    Ok(())
}

#[test]
fn pumps_without_a_standby_let_the_sump_overflow() -> Result<(), Error> {
    let report = pumps_without(&[
        ("{ NC(LEAD2) NC(FAIL1) | NO(LEAD2) NO(FAIL2) }", "NC(LEAD2)"),
        ("{ NO(LEAD2) NC(FAIL2) | NC(LEAD2) NO(FAIL1) }", "NO(LEAD2)"),
    ])?;
    assert!(!report.passed());
    assert!(
        report
            .checks
            .iter()
            .any(|c| !c.passed && c.assertion.message.contains("transbordar"))
    );
    Ok(())
}

#[test]
fn filling_with_a_dead_level_sensor_overflows_the_bottle() -> Result<(), Error> {
    let mut sim = Simulation::new(&example("filling")?)?;
    sim.inject("filled", Some(Fault::StuckLow))?;
    sim.mode(Mode::Run)?;
    sim.plant.set_control("start", Value::Bool(true))?;
    for _ in 0..800 {
        sim.tick(false)?;
    }
    assert!(
        sim.state
            .get("overflow")
            .is_some_and(|v| v.as_number() != 0.0)
    );
    Ok(())
}

#[test]
fn filling_that_ignores_the_nozzle_position_leaves_bottles_empty() -> Result<(), Error> {
    let mut p = example("filling")?;
    p.program = p
        .program
        .to_string()
        .replace(
            "NO(PRESENT) NC(FILLED) COIL(VALVE)",
            "NC(FILLED) COIL(VALVE)",
        )
        .parse()?;
    let report = verify(&p)?;
    assert!(!report.passed());
    assert!(
        report
            .checks
            .iter()
            .any(|c| !c.passed && c.assertion.message.contains("válvula só pode abrir"))
    );
    Ok(())
}

#[test]
fn coldroom_without_the_defrost_interlock_runs_compressor_and_heater_together() -> Result<(), Error>
{
    let mut p = example("coldroom")?;
    p.program = p
        .program
        .to_string()
        .replace("NO(COOL) NC(DEFROST) {", "NO(COOL) {")
        .parse()?;
    let report = verify(&p)?;
    assert!(!report.passed());
    assert!(
        report
            .checks
            .iter()
            .any(|c| !c.passed && c.assertion.message.contains("juntos"))
    );
    Ok(())
}

#[test]
fn coldroom_never_defrosts_when_the_ice_sensor_is_dead() -> Result<(), Error> {
    let mut sim = Simulation::new(&example("coldroom")?)?;
    sim.inject("ice", Some(Fault::StuckLow))?;
    sim.mode(Mode::Run)?;
    for _ in 0..2400 {
        sim.tick(false)?;
    }
    assert!(sim.state.get("frost").is_some_and(|v| v.as_number() > 0.5));
    Ok(())
}

fn run_for(sim: &mut Simulation, ms: u64) -> Result<(), Error> {
    let until = sim.now_ms + ms;
    while sim.now_ms < until {
        sim.tick(false)?;
    }
    Ok(())
}

fn on(sim: &Simulation, tag: &str) -> Result<bool, Error> {
    let variable = sim.variable(tag)?;
    Ok(sim.observe(&variable)? == Value::Bool(true))
}

/// Run in 100 ms steps until `done` holds, for at most 60 virtual seconds.
fn wait_until(
    sim: &mut Simulation,
    done: impl Fn(&Simulation) -> Result<bool, Error>,
) -> Result<(), Error> {
    for _ in 0..600 {
        if done(sim)? {
            return Ok(());
        }
        run_for(sim, 100)?;
    }
    Err(Error::Invalid("condição não alcançada em 60 s".into()))
}

/// Stopping in the middle of the filling and starting again must go on filling: the valve
/// only opens after HIGH and stays open until LOW (D-1).
#[test]
fn the_tank_keeps_filling_after_a_stop_and_start_in_the_middle() -> Result<(), Error> {
    let mut sim = Simulation::new(&example("tank")?)?;
    sim.mode(Mode::Run)?;
    sim.plant.set_control("start", Value::Bool(true))?;
    run_for(&mut sim, 200)?;
    sim.plant.set_control("start", Value::Bool(false))?;
    wait_until(&mut sim, |sim| {
        Ok(sim.state.get("volume").map_or(0.0, |v| v.as_number()) >= 50.0)
    })?;
    assert!(on(&sim, "PUMP")? && !on(&sim, "VALVE")?);
    sim.plant.set_control("stop", Value::Bool(true))?;
    run_for(&mut sim, 200)?;
    sim.plant.set_control("stop", Value::Bool(false))?;
    assert!(!on(&sim, "PUMP")? && !on(&sim, "VALVE")?, "stopped");
    sim.plant.set_control("start", Value::Bool(true))?;
    run_for(&mut sim, 200)?;
    sim.plant.set_control("start", Value::Bool(false))?;
    run_for(&mut sim, 200)?;
    assert!(on(&sim, "PUMP")?, "fills again");
    assert!(!on(&sim, "VALVE")?, "the valve stays shut below HIGH");
    // The cycle goes on: it empties after HIGH (pump off) and fills again at LOW.
    wait_until(&mut sim, |sim| on(sim, "VALVE"))?;
    assert!(!on(&sim, "PUMP")?, "empties without the pump");
    wait_until(&mut sim, |sim| Ok(!on(sim, "VALVE")?))?;
    run_for(&mut sim, 100)?;
    assert!(on(&sim, "PUMP")?, "fills again at LOW");
    Ok(())
}

/// The first cycle belongs to pump 1 and the lead then changes at the end of each cycle
/// (D-2): the lesson that forces RUN1 off while PUMP1 tries to start depends on it.
#[test]
fn the_pumps_start_with_pump_1_and_alternate_after_each_cycle() -> Result<(), Error> {
    let mut sim = Simulation::new(&example("pumps")?)?;
    sim.mode(Mode::Run)?;
    for (first, second) in [("PUMP1", "PUMP2"), ("PUMP2", "PUMP1"), ("PUMP1", "PUMP2")] {
        wait_until(&mut sim, |sim| on(sim, "DEMAND"))?;
        run_for(&mut sim, 500)?;
        assert!(on(&sim, first)?, "{first} leads this cycle");
        assert!(!on(&sim, second)?, "{second} waits");
        wait_until(&mut sim, |sim| Ok(!on(sim, "DEMAND")?))?;
    }
    Ok(())
}

/// A packaged lesson must open without warnings (D-10): an unused tag or a value that is
/// written and never read would only confuse the beginner.
#[test]
fn every_lesson_opens_without_diagnostic_warnings() -> Result<(), Error> {
    let mut found = Vec::new();
    for lesson in LESSONS {
        let p = lesson.project()?;
        for d in clp_ladder::diagnose_with_udts(&p.program, &p.profile, &p.tags, &p.udts) {
            found.push(format!("{}: {:?} {}", lesson.id, d.severity, d.message));
        }
    }
    assert!(found.is_empty(), "{found:#?}");
    Ok(())
}
