//! Fase 2 no app: o programa ST roda no mesmo scan do Ladder, na mesma imagem.
use clp_core::{Address, Area, Mode, ProcessImage, Value};
use clp_scenario::{Error, Project, Simulation};
use std::error::Error as StdError;

type Result<T = ()> = std::result::Result<T, Box<dyn StdError>>;

fn bit(value: bool) -> Value {
    Value::Bool(value)
}

fn read_output(sim: &Simulation, index: usize) -> Result<Value> {
    Ok(sim.plc.memory.read(Address::new(Area::Output, index))?)
}

fn read_input(sim: &Simulation, index: usize) -> Result<Value> {
    Ok(sim.plc.memory.read(Address::new(Area::Input, index))?)
}

#[test]
fn ladder_then_st_share_one_scan_and_one_image() -> Result {
    let mut project = Project::free("ST no scan", "siemens")?;
    project.program = "NO(I0.0) COIL(Q0.0)\nNO(Q0.1) COIL(Q0.2)".parse()?;
    project.st = Some(
        "\
        IF Q0.0 THEN
          Q0.1 := TRUE;
        ELSE
          Q0.1 := FALSE;
        END_IF;
        "
        .into(),
    );
    let mut sim = Simulation::new(&project)?;
    sim.mode(Mode::Run)?;
    let input = Address::new(Area::Input, 0);
    sim.input(input, bit(true))?;
    sim.tick(false)?;
    // Ladder runs first: Q0.0 sees the input immediately, Q0.2 still sees the
    // old Q0.1. Then ST sees Q0.0 already written by Ladder and writes Q0.1.
    assert_eq!(read_output(&sim, 0)?, bit(true));
    assert_eq!(read_output(&sim, 1)?, bit(true));
    assert_eq!(read_output(&sim, 2)?, bit(false));
    assert_eq!(read_input(&sim, 0)?, bit(true));
    sim.tick(false)?;
    assert_eq!(
        read_output(&sim, 2)?,
        bit(true),
        "Ladder sees ST output next scan"
    );
    // ST branch the other way also works (JMP targets were rebased).
    sim.input(input, bit(false))?;
    sim.tick(false)?;
    assert_eq!(read_output(&sim, 0)?, bit(false));
    assert_eq!(read_output(&sim, 1)?, bit(false));
    assert_eq!(read_output(&sim, 2)?, bit(true));
    Ok(())
}

#[test]
fn st_networks_are_inserted_before_ladder_subroutines() -> Result {
    let mut project = Project::free("Sub-rotina", "siemens")?;
    project.program = "\
        CALL(Work)
        NO(Q0.1) COIL(Q0.2)
        SUBROUTINE(Work)
        NO(I0.0) COIL(Q0.1)
        END()
        "
    .parse()?;
    project.st = Some("Q0.3 := Q0.2;".into());
    let mut sim = Simulation::new(&project)?;
    sim.mode(Mode::Run)?;
    sim.input(Address::new(Area::Input, 0), bit(true))?;
    sim.tick(false)?;
    assert_eq!(read_output(&sim, 1)?, bit(true), "subroutine ran");
    assert_eq!(
        read_output(&sim, 2)?,
        bit(true),
        "main continued after CALL"
    );
    assert_eq!(read_output(&sim, 3)?, bit(true), "ST ran after Ladder main");
    Ok(())
}

#[test]
fn st_auto_allocation_skips_addresses_used_by_ladder() -> Result {
    let mut project = Project::free("Sem colisão", "siemens")?;
    project.program = "NO(I0.0) COIL(M0.0)".parse()?;
    project.st = Some("VAR X : BOOL; END_VAR X := I0.1;".into());
    let mut sim = Simulation::new(&project)?;
    assert_eq!(
        sim.st_bindings.get("X"),
        Some(&Address::new(Area::Marker, 1)),
        "M0.0 belongs to Ladder"
    );
    sim.mode(Mode::Run)?;
    sim.input(Address::new(Area::Input, 0), bit(true))?;
    sim.input(Address::new(Area::Input, 1), bit(false))?;
    sim.tick(false)?;
    assert_eq!(
        sim.plc.memory.read(Address::new(Area::Marker, 0))?,
        bit(true),
        "ST must not overwrite Ladder's M0.0"
    );
    assert_eq!(
        sim.plc.memory.read(Address::new(Area::Marker, 1))?,
        bit(false)
    );
    Ok(())
}

#[test]
fn st_bindings_are_visible_through_simulation_variables() -> Result {
    let mut project = Project::free("Observação", "siemens")?;
    project.st = Some(
        "\
        VAR Count : INT; END_VAR
        Count := 7;
        "
        .into(),
    );
    let mut sim = Simulation::new(&project)?;
    sim.mode(Mode::Run)?;
    sim.tick(false)?;
    let var = sim.variable("Count")?;
    assert_eq!(sim.observe(&var)?, Value::Int(7));
    Ok(())
}

#[test]
fn invalid_st_is_reported_when_the_simulation_is_built() -> Result {
    let mut project = Project::free("ST inválido", "siemens")?;
    project.st = Some("VAR X : INT; END_VAR\nX := ;".into());
    let error = Simulation::new(&project).err().ok_or("expected error")?;
    match error {
        Error::St(message) => {
            assert!(message.contains("Linha 2"), "{message}");
            assert!(message.contains("coluna"), "{message}");
        }
        other => return Err(format!("expected ST error, got {other}").into()),
    }
    Ok(())
}

#[test]
fn hot_swap_replaces_the_st_program_with_the_ladder_in_run() -> Result {
    let mut project = Project::free("Hot-swap ST", "siemens")?;
    project.program = "NO(I0.0) COIL(Q0.0)".parse()?;
    project.st = Some("Q0.1 := Q0.0;".into());
    let mut sim = Simulation::new(&project)?;
    sim.mode(Mode::Run)?;
    sim.input(Address::new(Area::Input, 0), bit(true))?;
    sim.tick(false)?;
    assert_eq!(read_output(&sim, 1)?, bit(true));
    let scans = sim.plc.clock.scans;

    let mut updated = project.clone();
    updated.st = Some("Q0.1 := FALSE;".into());
    sim.hot_swap(&updated)?;
    assert_eq!(sim.plc.clock.scans, scans);
    sim.tick(false)?;
    assert_eq!(read_output(&sim, 0)?, bit(true));
    assert_eq!(read_output(&sim, 1)?, bit(false));

    let mut broken = updated.clone();
    broken.st = Some("Q0.1 := ;".into());
    assert!(sim.hot_swap(&broken).is_err());
    assert_eq!(read_output(&sim, 1)?, bit(false));
    Ok(())
}
