//! F1: compiled program hot-swap only between scans, atomically, in RUN.
use clp_core::{Address, Area, Mode, Outcome, Plc, ProcessImage, ScanPhase, Value};
use clp_ladder::{Tags, compile};
use clp_profiles::Profile;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn program(profile: &Profile, source: &str) -> Result<clp_core::Program> {
    Ok(compile(&source.parse()?, profile, &Tags::new())?.program)
}

#[test]
fn hot_swap_in_run_preserves_state_and_takes_effect_next_scan() -> Result {
    let profile = Profile::builtin("siemens")?;
    let old = program(&profile, "NO(I0.0) COIL(Q0.0)")?;
    let new = program(&profile, "NC(I0.0) COIL(Q0.1)")?;
    let mut plc = Plc::new(&profile.memory, old, profile.timing(10))?;
    let input = Address::new(Area::Input, 0);
    let extra_input = Address::new(Area::Input, 1);
    let marker = Address::new(Area::Marker, 0);
    let q0 = Address::new(Area::Output, 0);
    let q1 = Address::new(Area::Output, 1);
    plc.set_mode(Mode::Run)?;

    plc.memory.set_input(input, Value::Bool(true))?;
    assert!(matches!(plc.scan()?, Outcome::Complete));
    assert_eq!(plc.memory.field(q0)?, Value::Bool(true));
    assert_eq!(plc.memory.field(q1)?, Value::Bool(false));
    plc.memory.write(marker, Value::Bool(true))?;
    plc.memory.force(extra_input, Some(Value::Bool(true)))?;
    let clock = plc.clock;

    plc.hot_swap(new)?;
    assert_eq!(plc.clock, clock);
    assert_eq!(plc.mode(), Mode::Run);
    assert_eq!(plc.memory.read(marker)?, Value::Bool(true));
    assert_eq!(plc.memory.forced(extra_input), Some(Value::Bool(true)));
    assert_eq!(plc.memory.field(q0)?, Value::Bool(true));
    assert_eq!(plc.memory.field(q1)?, Value::Bool(false));

    // With I0.0 still true, the new program's NC contact writes Q0.1 off;
    // the previous program no longer drives Q0.0.
    assert!(matches!(plc.scan()?, Outcome::Complete));
    assert_eq!(plc.clock.scans, 2);
    assert_eq!(plc.clock.now_ms, 20);
    assert_eq!(plc.memory.field(q1)?, Value::Bool(false));
    assert_eq!(plc.memory.image(q1)?, Value::Bool(false));
    assert_eq!(plc.memory.field(q0)?, Value::Bool(true));
    assert_eq!(plc.memory.read(marker)?, Value::Bool(true));
    assert_eq!(plc.memory.forced(extra_input), Some(Value::Bool(true)));

    // Dropping the input now turns the new program's NC contact on.
    plc.memory.set_input(input, Value::Bool(false))?;
    assert!(matches!(plc.scan()?, Outcome::Complete));
    assert_eq!(plc.memory.image(q1)?, Value::Bool(true));
    assert_eq!(plc.memory.field(q1)?, Value::Bool(true));
    Ok(())
}

#[test]
fn hot_swap_refuses_mid_scan_and_non_run_modes() -> Result {
    let profile = Profile::builtin("siemens")?;
    let old = program(&profile, "NO(I0.0) COIL(Q0.0)\nNO(I0.0) COIL(Q0.1)")?;
    let new = program(&profile, "NO(I0.0) COIL(Q0.2)")?;
    let mut plc = Plc::new(&profile.memory, old, profile.timing(10))?;
    plc.memory
        .set_input(Address::new(Area::Input, 0), Value::Bool(true))?;

    let err = plc
        .hot_swap(program(&profile, "NO(I0.0) COIL(Q0.2)")?)
        .err()
        .ok_or("hot swap accepted outside RUN")?;
    assert!(err.to_string().contains("RUN"), "{err}");

    plc.set_mode(Mode::Run)?;
    assert!(matches!(
        plc.step_phase()?,
        clp_core::PhaseOutcome::Phase(ScanPhase::ReadInputs)
    ));
    let err = plc
        .hot_swap(program(&profile, "NO(I0.0) COIL(Q0.2)")?)
        .err()
        .ok_or("hot swap accepted during a scan")?;
    assert!(err.to_string().contains("entre dois scans"), "{err}");

    // Finish the phase-stepped scan; now the boundary is safe.
    loop {
        match plc.step_phase()? {
            clp_core::PhaseOutcome::Phase(ScanPhase::WriteOutputs) => break,
            clp_core::PhaseOutcome::Phase(_) => {}
            other => return Err(format!("unexpected phase outcome: {other:?}").into()),
        }
    }
    plc.set_mode(Mode::Run)?;
    plc.hot_swap(new)?;
    assert!(matches!(plc.scan()?, Outcome::Complete));
    assert_eq!(
        plc.memory.image(Address::new(Area::Output, 2))?,
        Value::Bool(true)
    );
    Ok(())
}

#[test]
fn hot_swap_refuses_suspended_breakpoint_and_oversized_program() -> Result {
    let profile = Profile::builtin("siemens")?;
    let two_rungs = program(&profile, "NO(I0.0) COIL(Q0.0)\nNO(I0.0) COIL(Q0.1)")?;
    let mut plc = Plc::new(&profile.memory, two_rungs, profile.timing(10))?;
    plc.set_mode(Mode::Run)?;
    plc.breakpoints.insert(1);
    match plc.scan()? {
        Outcome::Breakpoint(1) => {}
        other => return Err(format!("expected breakpoint, got {other:?}").into()),
    }
    let replacement = program(&profile, "NO(I0.0) COIL(Q0.2)")?;
    assert!(plc.hot_swap(replacement).is_err());
    plc.breakpoints.clear();
    plc.set_mode(Mode::Run)?;
    assert!(matches!(plc.scan()?, Outcome::Complete));
    plc.hot_swap(program(&profile, "NO(I0.0) COIL(Q0.2)")?)?;
    assert!(matches!(plc.scan()?, Outcome::Complete));

    // A new program whose hidden/visible timer index exceeds the allocated
    // memory bank is rejected without replacing the running program.
    let mut small = profile.memory.clone();
    small.timers = 1;
    let base = program(&profile, "NO(I0.0) COIL(Q0.0)")?;
    let mut small_plc = Plc::new(&small, base, profile.timing(10))?;
    let with_timer = program(&profile, "NO(I0.0) TON(T1, T#1s)")?;
    small_plc.set_mode(Mode::Run)?;
    small_plc
        .memory
        .set_input(Address::new(Area::Input, 0), Value::Bool(true))?;
    let err = small_plc
        .hot_swap(with_timer)
        .err()
        .ok_or("hot swap accepted an oversized timer bank")?;
    assert!(err.to_string().contains("não cabe"), "{err}");
    assert!(matches!(small_plc.scan()?, Outcome::Complete));
    assert_eq!(
        small_plc.memory.field(Address::new(Area::Output, 0))?,
        Value::Bool(true)
    );
    Ok(())
}
