//! Findings from CLP-Tester round 12, kept ignored until the owners fix them.
//! Run with `cargo test -p clp-scenario --test tester_round12_findings -- --ignored`.
use clp_core::{Mode, ProcessImage, Value};
use clp_plant::Fault;
use clp_scenario::{Project, Simulation, TagMeta, Variable};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn initial_project() -> Result<Project> {
    let mut project = Project::free("Iniciais", "siemens")?;
    for (name, address) in [
        ("LIGA", "I0.0"),
        ("LAMP", "Q0.0"),
        ("PT", "MT0"),
        ("TMP", "MW0"),
        ("KEEP", "MW1"),
    ] {
        project.tags.insert(name.into(), address.into());
    }
    for (name, initial) in [("PT", "T#100ms"), ("TMP", "5"), ("KEEP", "7")] {
        project.tag_meta.insert(
            name.into(),
            TagMeta {
                initial: Some(initial.into()),
                comment: String::new(),
            },
        );
    }
    project.program = "NO(LIGA) TON(T1, PT) COIL(LAMP)".parse()?;
    project.scenarios[0].scan_ms = 10;
    project.scenarios[0].duration_ms = 2_000;
    project.scenarios[0].retain = vec!["KEEP".into()];
    Ok(project)
}

fn read(sim: &Simulation, name: &str) -> Result<Value> {
    let variable = sim.variable(name)?;
    Ok(sim.observe(&variable)?)
}

fn write(sim: &mut Simulation, name: &str, value: Value) -> Result<()> {
    let Variable::Address(address) = sim.variable(name)? else {
        return Err(format!("endereço esperado para {name}").into());
    };
    sim.plc.memory.write(address, value)?;
    Ok(())
}

/// T-46: the T-43 fix made power return a warm start only when the restored mode is RUN. If
/// energy fails while the PLC is in STOP or PROGRAM, returning calls `mode(restore_mode)` without
/// starting a scan, so `apply_initial_values` never runs: `PT` (MT0, initial T#100ms) stays at
/// Time(0) and `TMP` (MW0, initial 5) stays at Int(0), while retained `KEEP` keeps its value.
/// Partida a quente (`Simulation::restart(false)`) reapplies initials and leaves the PLC stopped,
/// and the T-43 expectation is the same for every power return.
#[test]
#[ignore = "T-46: power return in STOP/PROGRAM does not reapply initial tag values"]
fn power_loss_in_stop_and_program_reapplies_initial_values() -> Result<()> {
    let project = initial_project()?;
    let mut failures = Vec::new();
    for mode in [Mode::Stop, Mode::Program] {
        let mut sim = Simulation::new(&project)?;
        sim.mode(Mode::Run)?;
        write(&mut sim, "PT", Value::Time(900))?;
        write(&mut sim, "TMP", Value::Int(88))?;
        write(&mut sim, "KEEP", Value::Int(77))?;
        sim.mode(mode)?;
        sim.inject("power", Some(Fault::PowerLoss))?;
        sim.inject("power", None)?;
        let (pt, tmp, keep) = (read(&sim, "PT")?, read(&sim, "TMP")?, read(&sim, "KEEP")?);
        if pt != Value::Time(100) || tmp != Value::Int(5) || keep != Value::Int(77) {
            failures.push(format!(
                "em {mode:?}, PT={pt:?} (esperado Time(100)), TMP={tmp:?} (esperado Int(5)), KEEP={keep:?} (esperado Int(77))"
            ));
        }
        if sim.plc.mode() != mode {
            failures.push(format!(
                "em {mode:?}, o modo voltou como {:?}",
                sim.plc.mode()
            ));
        }
    }
    if !failures.is_empty() {
        return Err(format!(
            "T-46: após a queda de energia e o retorno, os valores iniciais não foram reaplicados nos modos STOP/PROGRAM: {}",
            failures.join("; ")
        )
        .into());
    }
    Ok(())
}

/// T-47: Pause (and Step, which leaves the PLC paused) is stored in `Plc::paused`. A power loss
/// restarts the PLC and power return calls `Simulation::mode(restore_mode)`, whose `set_mode`
/// clears `paused`; the simulation resumes unpaused instead of staying frozen. In the GUI the
/// status then shows RUN with the Pausar button while the clock stays frozen (app.playing is
/// still false), and the paused state is lost.
#[test]
#[ignore = "T-47: power loss/return during Pause or Step loses the paused state"]
fn power_loss_during_pause_or_step_keeps_plc_paused() -> Result<()> {
    let project = initial_project()?;
    let mut failures = Vec::new();

    let mut sim = Simulation::new(&project)?;
    sim.mode(Mode::Run)?;
    sim.tick(false)?;
    sim.plc.pause();
    sim.inject("power", Some(Fault::PowerLoss))?;
    sim.inject("power", None)?;
    let scans = sim.plc.clock.scans;
    sim.tick(false)?;
    if sim.plc.mode() != Mode::Run || !sim.plc.paused() || sim.plc.clock.scans != scans {
        failures.push(format!(
            "após Pausa + queda de energia: mode={:?}, paused={}, scans {scans}->{} (esperado Run, pausado, scans parados)",
            sim.plc.mode(),
            sim.plc.paused(),
            sim.plc.clock.scans
        ));
    }

    let mut sim = Simulation::new(&project)?;
    sim.mode(Mode::Run)?;
    sim.tick(true)?;
    if !sim.plc.paused() {
        return Err("o Passo deveria deixar o CLP pausado antes da falha".into());
    }
    sim.inject("power", Some(Fault::PowerLoss))?;
    sim.inject("power", None)?;
    let scans = sim.plc.clock.scans;
    sim.tick(false)?;
    if sim.plc.mode() != Mode::Run || !sim.plc.paused() || sim.plc.clock.scans != scans {
        failures.push(format!(
            "após Passo + queda de energia: mode={:?}, paused={}, scans {scans}->{} (esperado Run, pausado, scans parados)",
            sim.plc.mode(),
            sim.plc.paused(),
            sim.plc.clock.scans
        ));
    }

    if !failures.is_empty() {
        return Err(format!(
            "T-47: a queda de energia e o retorno perdem o estado de Pausa/Passo: {}",
            failures.join("; ")
        )
        .into());
    }
    Ok(())
}
