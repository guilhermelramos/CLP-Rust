//! Instant of the last change of each address (used by the GUI "pulse").
use clp_core::{Address, Area, Clock, Mode, Plc, Value};
use clp_ladder::{Tags, compile};
use clp_profiles::Profile;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;
const START: Address = Address::new(Area::Input, 0);
const STOP: Address = Address::new(Area::Input, 1);
const MOTOR: Address = Address::new(Area::Output, 0);
const LAMP: Address = Address::new(Area::Output, 1);

fn seal() -> Result<Plc> {
    let p = Profile::builtin("siemens")?;
    let source = "{ NO(I0.0) | NO(Q0.0) } NC(I0.1) COIL(Q0.0)\nNO(I0.0) COIL(Q0.1)";
    let compiled = compile(&source.parse()?, &p, &Tags::new())?;
    let mut plc = Plc::new(&p.memory, compiled.program, p.timing(10))?;
    plc.set_mode(Mode::Run)?;
    Ok(plc)
}

fn at(scans: u64, now_ms: u64) -> Option<Clock> {
    Some(Clock { now_ms, scans })
}

#[test]
fn stamps_the_scan_that_made_the_change_visible() -> Result {
    let mut plc = seal()?;
    plc.scan()?;
    assert_eq!(plc.memory.last_change(MOTOR), None);
    plc.memory.set_input(START, Value::Bool(true))?;
    plc.scan()?;
    assert_eq!(plc.memory.last_change(START), at(2, 20));
    assert_eq!(plc.memory.last_change(MOTOR), at(2, 20));
    assert_eq!(plc.memory.last_change(LAMP), at(2, 20));
    plc.memory.set_input(START, Value::Bool(false))?;
    plc.scan()?;
    // The seal keeps the motor on: only the button and the lamp changed.
    assert_eq!(plc.memory.last_change(MOTOR), at(2, 20));
    assert_eq!(plc.memory.last_change(LAMP), at(3, 30));
    plc.memory.set_input(STOP, Value::Bool(true))?;
    plc.scan()?;
    assert_eq!(plc.memory.last_change(MOTOR), at(4, 40));
    let changed: Vec<_> = plc
        .memory
        .changes_since(4)
        .map(|(a, _)| a)
        .filter(|a| a.area.is_input() || a.area.is_output())
        .collect();
    assert_eq!(changed, [Address::new(Area::Input, 1), MOTOR]);
    Ok(())
}

#[test]
fn field_changes_wait_for_the_input_scan() -> Result {
    let mut plc = seal()?;
    plc.memory.set_input(START, Value::Bool(true))?;
    assert_eq!(plc.memory.last_change(START), None);
    plc.scan()?;
    assert_eq!(plc.memory.last_change(START), at(1, 10));
    Ok(())
}

#[test]
fn forcing_is_stamped_at_once_even_when_paused() -> Result {
    let mut plc = seal()?;
    plc.scan()?;
    plc.pause();
    plc.memory.force(MOTOR, Some(Value::Bool(true)))?;
    assert_eq!(plc.memory.last_change(MOTOR), at(1, 10));
    // Forcing the value the cell already has is not a change.
    plc.memory.force(LAMP, Some(Value::Bool(false)))?;
    assert_eq!(plc.memory.last_change(LAMP), None);
    Ok(())
}

#[test]
fn restart_forgets_the_history() -> Result {
    let mut plc = seal()?;
    plc.memory.set_input(START, Value::Bool(true))?;
    plc.scan()?;
    plc.restart(true);
    assert_eq!(plc.memory.changes_since(0).count(), 0);
    plc.set_mode(Mode::Run)?;
    plc.scan()?;
    // Inputs keep their field value across a restart and are read again.
    assert_eq!(plc.memory.last_change(START), at(1, 10));
    Ok(())
}

#[test]
fn same_inputs_same_stamps() -> Result {
    let run = || -> Result<Vec<(Address, Clock)>> {
        let mut plc = seal()?;
        for i in 0..20_u64 {
            plc.memory.set_input(START, Value::Bool(i % 3 == 0))?;
            plc.memory.set_input(STOP, Value::Bool(i % 7 == 6))?;
            plc.scan()?;
        }
        Ok(plc.memory.changes_since(0).collect())
    };
    assert_eq!(run()?, run()?);
    Ok(())
}
