//! Observable scan phases: read inputs, execute one rung, write outputs.
use clp_core::{
    Address, Area, Clock, Mode, Node, Operation, PhaseOutcome, Plc, ProcessImage, ScanPhase,
    Timing, Value,
};
use clp_ladder::{Tags, compile};
use clp_profiles::Profile;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const PROGRAM: &str = "\
NO(I0.0) COIL(Q0.0)
NO(I0.0) ADD(MW0, 1, MW0)
NO(I0.0) TON(T0, T#50ms)
NO(T0) COIL(Q0.1)";

fn at(area: Area, index: usize) -> Address {
    Address::new(area, index)
}

fn loaded(source: &str) -> Result<(Profile, Plc)> {
    let p = Profile::builtin("siemens")?;
    let compiled = compile(&source.parse()?, &p, &Tags::new())?;
    let plc = Plc::new(&p.memory, compiled.program, p.timing(10))?;
    Ok((p, plc))
}

fn same_nodes(a: &[Node], b: &[Node]) {
    assert_eq!(a.len(), b.len());
    for (na, nb) in a.iter().zip(b) {
        assert_eq!(na.powered, nb.powered);
        match (&na.operation, &nb.operation) {
            (Operation::Block(_), Operation::Block(_)) => {}
            (Operation::Parallel(pa), Operation::Parallel(pb)) => {
                assert_eq!(pa.len(), pb.len());
                for (path_a, path_b) in pa.iter().zip(pb) {
                    same_nodes(path_a, path_b);
                }
            }
            _ => panic!("operação diferente"),
        }
    }
}

fn same_state(profile: &Profile, a: &Plc, b: &Plc) -> Result {
    assert_eq!(a.clock, b.clock);
    assert_eq!(a.mode(), b.mode());
    assert_eq!(a.paused(), b.paused());
    assert_eq!(a.fault(), b.fault());
    assert_eq!(a.last_cost_us, b.last_cost_us);
    for address in profile.memory.addresses() {
        assert_eq!(
            a.memory.read(address)?,
            b.memory.read(address)?,
            "{address:?}"
        );
        assert_eq!(
            a.memory.forced(address),
            b.memory.forced(address),
            "{address:?}"
        );
        assert_eq!(
            a.memory.last_change(address),
            b.memory.last_change(address),
            "{address:?}"
        );
        if address.area.is_input() || address.area.is_output() {
            assert_eq!(
                a.memory.field(address)?,
                b.memory.field(address)?,
                "{address:?}"
            );
        }
    }
    assert_eq!(a.program.networks.len(), b.program.networks.len());
    for (na, nb) in a.program.networks.iter().zip(&b.program.networks) {
        assert_eq!(na.powered, nb.powered);
        assert_eq!(na.visited, nb.visited);
        same_nodes(&na.nodes, &nb.nodes);
    }
    Ok(())
}

#[test]
fn phases_expose_image_field_divergence_and_clock_advances_last() -> Result {
    let (_profile, mut plc) = loaded(PROGRAM)?;
    plc.set_mode(Mode::Run)?;
    plc.memory
        .set_input(at(Area::Input, 0), Value::Bool(true))?;

    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ReadInputs)
    );
    assert_eq!(plc.phase(), Some(ScanPhase::ReadInputs));
    assert!(plc.phase_active());
    assert!(plc.paused());
    assert_eq!(plc.clock, Clock::default());
    assert_eq!(plc.memory.read(at(Area::Input, 0))?, Value::Bool(true));

    // Rung 0 writes the output image; the field still holds the old value.
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(0))
    );
    assert_eq!(plc.phase(), Some(ScanPhase::ExecuteRung(0)));
    assert_eq!(plc.memory.read(at(Area::Output, 0))?, Value::Bool(true));
    assert_eq!(plc.memory.field(at(Area::Output, 0))?, Value::Bool(false));
    assert_eq!(plc.clock, Clock::default());
    assert_eq!(plc.memory.last_change(at(Area::Output, 0)), None);

    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(1))
    );
    assert_eq!(plc.memory.read(at(Area::Word, 0))?, Value::Int(1));
    assert_eq!(plc.clock, Clock::default());
    for rung in 2..=3 {
        assert_eq!(
            plc.step_phase()?,
            PhaseOutcome::Phase(ScanPhase::ExecuteRung(rung))
        );
    }
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::WriteOutputs)
    );
    assert_eq!(plc.phase(), Some(ScanPhase::WriteOutputs));
    assert!(!plc.phase_active());
    assert_eq!(
        plc.clock,
        Clock {
            now_ms: 10,
            scans: 1
        }
    );
    assert_eq!(plc.memory.field(at(Area::Output, 0))?, Value::Bool(true));
    assert_eq!(
        plc.memory.last_change(at(Area::Output, 0)),
        Some(Clock {
            now_ms: 10,
            scans: 1
        })
    );
    // Between phase-stepped scans the PLC stays paused.
    assert_eq!(plc.scan()?, clp_core::Outcome::Idle);
    assert_eq!(plc.clock.scans, 1);

    // Second scan: input off, but the old output stays in the field until
    // the write-outputs phase.
    plc.memory
        .set_input(at(Area::Input, 0), Value::Bool(false))?;
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ReadInputs)
    );
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(0))
    );
    assert_eq!(plc.memory.read(at(Area::Output, 0))?, Value::Bool(false));
    assert_eq!(plc.memory.field(at(Area::Output, 0))?, Value::Bool(true));
    assert_eq!(plc.clock.scans, 1);
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(1))
    );
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(2))
    );
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(3))
    );
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::WriteOutputs)
    );
    assert_eq!(plc.memory.field(at(Area::Output, 0))?, Value::Bool(false));
    assert_eq!(
        plc.clock,
        Clock {
            now_ms: 20,
            scans: 2
        }
    );
    Ok(())
}

#[test]
fn normal_scan_resumes_a_phase_scan_without_rereading_inputs() -> Result {
    let (_profile, mut plc) = loaded("NO(I0.0) ADD(MW0, 1, MW0)\nNO(I0.0) ADD(MW0, 1, MW0)")?;
    plc.set_mode(Mode::Run)?;
    plc.memory
        .set_input(at(Area::Input, 0), Value::Bool(true))?;
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ReadInputs)
    );
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(0))
    );
    assert_eq!(plc.memory.read(at(Area::Word, 0))?, Value::Int(1));

    plc.memory
        .set_input(at(Area::Input, 0), Value::Bool(false))?;
    plc.set_mode(Mode::Run)?;
    assert_eq!(plc.scan()?, clp_core::Outcome::Complete);
    // The scan kept the latched input image and executed only rung 1.
    assert_eq!(plc.memory.read(at(Area::Word, 0))?, Value::Int(2));
    assert_eq!(plc.memory.read(at(Area::Input, 0))?, Value::Bool(true));
    assert_eq!(plc.memory.field(at(Area::Input, 0))?, Value::Bool(false));
    assert_eq!(
        plc.clock,
        Clock {
            now_ms: 10,
            scans: 1
        }
    );
    assert!(!plc.phase_active());
    assert_eq!(plc.phase(), None);
    Ok(())
}

#[test]
fn phase_scan_follows_jumps_and_breakpoints() -> Result {
    let (_profile, mut plc) =
        loaded("NO(I0.0) JMP(skip)\nNO(I0.0) COIL(Q0.0)\nLABEL(skip)\nNO(I0.0) COIL(Q0.1)")?;
    plc.set_mode(Mode::Run)?;
    plc.memory
        .set_input(at(Area::Input, 0), Value::Bool(true))?;
    let mut phases = Vec::new();
    loop {
        match plc.step_phase()? {
            PhaseOutcome::Phase(phase) => {
                phases.push(phase);
                if phase == ScanPhase::WriteOutputs {
                    break;
                }
            }
            other => return Err(format!("fase inesperada: {other:?}").into()),
        }
    }
    assert_eq!(
        phases,
        [
            ScanPhase::ReadInputs,
            ScanPhase::ExecuteRung(0),
            ScanPhase::ExecuteRung(2),
            ScanPhase::ExecuteRung(3),
            ScanPhase::WriteOutputs,
        ]
    );
    assert_eq!(plc.memory.read(at(Area::Output, 0))?, Value::Bool(false));
    assert_eq!(plc.memory.field(at(Area::Output, 1))?, Value::Bool(true));

    let (_profile, mut plc) = loaded("NO(I0.0) COIL(Q0.0)\nNO(I0.0) COIL(Q0.1)")?;
    plc.set_mode(Mode::Run)?;
    plc.memory
        .set_input(at(Area::Input, 0), Value::Bool(true))?;
    plc.breakpoints.insert(1);
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ReadInputs)
    );
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(0))
    );
    assert_eq!(plc.step_phase()?, PhaseOutcome::Breakpoint(1));
    assert_eq!(plc.breakpoint(), Some(1));
    assert_eq!(plc.phase(), Some(ScanPhase::ExecuteRung(0)));
    assert!(plc.phase_active());
    assert_eq!(plc.memory.read(at(Area::Output, 1))?, Value::Bool(false));
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(1))
    );
    assert_eq!(plc.breakpoint(), None);
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::WriteOutputs)
    );
    assert_eq!(plc.memory.field(at(Area::Output, 1))?, Value::Bool(true));
    assert_eq!(
        plc.clock,
        Clock {
            now_ms: 10,
            scans: 1
        }
    );
    Ok(())
}

#[test]
fn phase_step_is_idle_outside_run_and_faults_like_scan() -> Result {
    let (_profile, mut plc) = loaded("NO(I0.0) COIL(Q0.0)")?;
    assert_eq!(plc.step_phase()?, PhaseOutcome::Idle);
    assert_eq!(plc.phase(), None);
    assert!(!plc.phase_active());
    plc.set_mode(Mode::Program)?;
    assert_eq!(plc.step_phase()?, PhaseOutcome::Idle);

    let p = Profile::builtin("siemens")?;
    let compiled = compile(&"NO(I0.0) COIL(Q0.0)".parse()?, &p, &Tags::new())?;
    let timing = Timing {
        period_ms: 10,
        resolution_ms: 1,
        watchdog_us: 1,
    };
    let mut plc = Plc::new(&p.memory, compiled.program, timing)?;
    plc.set_mode(Mode::Run)?;
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ReadInputs)
    );
    assert!(plc.step_phase().is_err());
    assert_eq!(plc.mode(), Mode::Stop);
    assert!(plc.fault().is_some());
    assert!(!plc.phase_active());
    assert_eq!(plc.phase(), None);
    assert_eq!(plc.step_phase()?, PhaseOutcome::Idle);
    plc.restart(true);
    assert_eq!(plc.phase(), None);
    assert!(!plc.phase_active());
    Ok(())
}

#[test]
fn snapshot_restores_phase_progress() -> Result {
    let (_profile, mut plc) = loaded("NO(I0.0) COIL(Q0.0)\nNO(I0.0) COIL(Q0.1)")?;
    plc.set_mode(Mode::Run)?;
    plc.memory
        .set_input(at(Area::Input, 0), Value::Bool(true))?;
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ReadInputs)
    );
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(0))
    );
    let mid = plc.snapshot();
    assert_eq!(mid.phase(), Some(ScanPhase::ExecuteRung(0)));
    assert!(mid.phase_active());

    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(1))
    );
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::WriteOutputs)
    );
    let done = plc.snapshot();
    assert_eq!(done.phase(), Some(ScanPhase::WriteOutputs));
    assert!(!done.phase_active());
    assert_eq!(
        plc.clock,
        Clock {
            now_ms: 10,
            scans: 1
        }
    );

    plc.restore(&mid)?;
    assert_eq!(plc.snapshot(), mid);
    assert_eq!(plc.phase(), Some(ScanPhase::ExecuteRung(0)));
    assert!(plc.phase_active());
    assert_eq!(plc.clock, Clock::default());
    assert_eq!(plc.memory.field(at(Area::Output, 1))?, Value::Bool(false));
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(1))
    );
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::WriteOutputs)
    );
    assert_eq!(
        plc.clock,
        Clock {
            now_ms: 10,
            scans: 1
        }
    );
    assert_eq!(plc.memory.field(at(Area::Output, 1))?, Value::Bool(true));

    plc.restart(true);
    assert_eq!(plc.phase(), None);
    plc.restore(&done)?;
    assert_eq!(plc.phase(), Some(ScanPhase::WriteOutputs));
    assert!(!plc.phase_active());
    assert_eq!(
        plc.clock,
        Clock {
            now_ms: 10,
            scans: 1
        }
    );
    Ok(())
}

#[test]
fn stepped_scans_match_normal_scans_exactly() -> Result {
    const TIMED: &str = "\
NO(I0.0) TON(T0, T#50ms)
NO(T0) COIL(Q0.0)
P(I0.1) COIL(Q0.1)
NO(I0.2) CTU(C0, 2)
NO(C0) COIL(Q0.2)
NO(I0.0) ADD(MW0, 1, MW0)";
    let profile = Profile::builtin("siemens")?;
    let build = || -> Result<Plc> {
        let compiled = compile(&TIMED.parse()?, &profile, &Tags::new())?;
        let mut plc = Plc::new(&profile.memory, compiled.program, profile.timing(10))?;
        plc.set_mode(Mode::Run)?;
        Ok(plc)
    };
    let mut normal = build()?;
    let mut stepped = build()?;
    for i in 0..15_usize {
        let inputs = [
            (at(Area::Input, 0), Value::Bool(!i.is_multiple_of(3))),
            (at(Area::Input, 1), Value::Bool(i.is_multiple_of(2))),
            (at(Area::Input, 2), Value::Bool(i % 5 < 2)),
        ];
        for (address, value) in inputs {
            normal.memory.set_input(address, value)?;
            stepped.memory.set_input(address, value)?;
        }
        assert_eq!(normal.scan()?, clp_core::Outcome::Complete);
        let mut phases = Vec::new();
        loop {
            match stepped.step_phase()? {
                PhaseOutcome::Phase(phase) => {
                    phases.push(phase);
                    if phase == ScanPhase::WriteOutputs {
                        break;
                    }
                }
                other => return Err(format!("fase inesperada: {other:?}").into()),
            }
        }
        assert_eq!(phases.first(), Some(&ScanPhase::ReadInputs));
        assert_eq!(phases.last(), Some(&ScanPhase::WriteOutputs));
        assert_eq!(phases.len(), stepped.program.main_len + 2);
        assert!(!stepped.phase_active());
        assert_eq!(stepped.phase(), Some(ScanPhase::WriteOutputs));
        stepped.set_mode(Mode::Run)?;
        same_state(&profile, &normal, &stepped)?;
    }
    Ok(())
}
