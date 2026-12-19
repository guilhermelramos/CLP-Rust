//! F2 cross-profile check: the same direct-on-line starter with seal-in, TON
//! and CTU written for Siemens and Allen-Bradley SLC, run scan by scan on the
//! virtual clock with a fixed input script and the same expected outputs.
use clp_core::{Address, Area, Mode, ProcessImage, Value};
use clp_ladder::Diagram;
use clp_profiles::Profile;
use clp_scenario::{Project, Simulation};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// Logical inputs in script order: START, STOP, PULSE, RESET.
type Inputs = [bool; 4];

fn project(profile: &str, program: &str) -> Result<Project> {
    let mut project = Project::free("Partida direta Siemens x SLC", profile)?;
    project.program = Diagram::parse_for_profile(program, &project.profile)?;
    project.scenarios[0].scan_ms = 10;
    project.scenarios[0].step_ms = 10;
    project.scenarios[0].duration_ms = 60_000;
    Ok(project)
}

const SIEMENS_PROGRAM: &str = "\
{ NO(I0.0) | NO(Q0.0) } NC(I0.1) COIL(Q0.0)
NO(Q0.0) TON(T0, T#300ms)
NO(T0) COIL(Q0.1)
NO(Q0.0) NO(I0.2) CTU(C0, 3, I0.3)
NO(C0) COIL(Q0.2)";

const SLC_PROGRAM: &str = "\
{ XIC(I:0/0) | XIC(O:0/0) } XIO(I:0/1) OTE(O:0/0)
XIC(O:0/0) TON(T4:0, T#300ms)
XIC(T4:0) OTE(O:0/1)
XIC(O:0/0) XIC(I:0/2) CTU(C5:0, 3, I:0/3)
XIC(C5:0) OTE(O:0/2)";

/// A fixed script that presses START, waits past the TON preset, feeds four
/// PULSE edges, resets the counter, stops the motor and starts it again.
fn script() -> Vec<Inputs> {
    let mut script = Vec::new();
    let mut push = |cycles: usize, inputs: Inputs| {
        for _ in 0..cycles {
            script.push(inputs);
        }
    };
    // [START, STOP, PULSE, RESET]
    push(2, [false, false, false, false]);
    push(3, [true, false, false, false]);
    push(45, [false, false, false, false]);
    for _ in 0..4 {
        push(2, [false, false, true, false]);
        push(2, [false, false, false, false]);
    }
    push(2, [false, false, false, true]);
    push(2, [false, false, false, false]);
    push(2, [false, true, false, false]);
    push(3, [false, false, false, false]);
    push(3, [true, false, false, false]);
    push(2, [false, false, false, false]);
    push(2, [false, true, false, false]);
    push(2, [false, false, false, false]);
    script
}

/// Output coils, timer elapsed time and counter value in a stable order.
fn snapshot(sim: &Simulation) -> Result<Vec<Value>> {
    let mut values = Vec::new();
    for index in 0..3 {
        values.push(sim.plc.memory.field(Address::new(Area::Output, index))?);
    }
    values.push(sim.plc.memory.read(Address::new(Area::TimerEt, 0))?);
    values.push(sim.plc.memory.read(Address::new(Area::CounterCv, 0))?);
    Ok(values)
}

#[test]
fn siemens_and_slc_direct_start_match_cycle_by_cycle() -> Result {
    let siemens = project("siemens", SIEMENS_PROGRAM)?;
    let slc = project("slc", SLC_PROGRAM)?;

    // The two dialect sources are the same logic and addresses after translation.
    assert_eq!(
        siemens.converted(Profile::builtin("slc")?)?,
        slc,
        "Siemens program converted to SLC must equal the SLC source"
    );

    let mut sim_siemens = Simulation::new(&siemens)?;
    let mut sim_slc = Simulation::new(&slc)?;
    sim_siemens.mode(Mode::Run)?;
    sim_slc.mode(Mode::Run)?;

    let mut saw_seal = false;
    let mut saw_timer = false;
    let mut saw_counter = false;
    let mut saw_reset = false;
    let mut saw_stop = false;
    let mut saw_restart = false;
    let mut saw_second_stop = false;

    for (cycle, inputs) in script().into_iter().enumerate() {
        for (index, bit) in inputs.into_iter().enumerate() {
            sim_siemens.input(Address::new(Area::Input, index), Value::Bool(bit))?;
            sim_slc.input(Address::new(Area::Input, index), Value::Bool(bit))?;
        }
        sim_siemens.tick(false)?;
        sim_slc.tick(false)?;

        let a = snapshot(&sim_siemens)?;
        let b = snapshot(&sim_slc)?;
        assert_eq!(
            a, b,
            "scan {cycle} with inputs {inputs:?}: Siemens {a:?} != SLC {b:?}"
        );
        assert_eq!(sim_siemens.plc.clock, sim_slc.plc.clock);
        assert_eq!(sim_siemens.plc.clock.now_ms, (cycle as u64 + 1) * 10);

        let motor = a[0].as_bool()?;
        let timed = a[1].as_bool()?;
        let counted = a[2].as_bool()?;
        let counter = match a[4] {
            Value::Int(cv) => cv,
            ref other => return Err(format!("counter value is not INT: {other:?}").into()),
        };

        if !inputs[0] && !inputs[1] && motor && counter == 0 && cycle > 5 {
            saw_seal = true;
        }
        if motor && timed && counter == 0 {
            saw_timer = true;
        }
        if motor && counted && counter == 3 {
            saw_counter = true;
        }
        if !counted && counter == 0 && inputs[3] {
            saw_reset = true;
        }
        if !inputs[0] && inputs[1] && !motor && !timed {
            saw_stop = true;
        }
        if inputs[0] && motor && !timed {
            saw_restart = true;
        }
        if !inputs[0] && inputs[1] && !motor && !timed && cycle > 70 {
            saw_second_stop = true;
        }
    }

    assert!(
        saw_seal,
        "seal-in must keep the motor on after START is released"
    );
    assert!(saw_timer, "TON must turn Q0.1 on after 300 ms in RUN");
    assert!(
        saw_counter,
        "CTU must count three falling pulses and set Q0.2"
    );
    assert!(saw_reset, "RESET must clear the counter and Q0.2");
    assert!(saw_stop, "STOP must drop the motor and the TON output");
    assert!(saw_restart, "a new START pulse must restart the motor");
    assert!(saw_second_stop, "STOP must also drop the restarted motor");
    Ok(())
}
