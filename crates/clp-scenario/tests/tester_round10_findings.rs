//! Findings from CLP-Tester round 10, kept ignored until the owners fix them.
//! Run with `cargo test -p clp-scenario --test tester_round10_findings -- --ignored`.
use clp_core::{Mode, Value};
use clp_plant::{IoElement, IoKind};
use clp_scenario::{Project, Simulation};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// T-37: RON is a keyed map for tags, wiring, scenario copies and UDT fields. Hand-edited or
/// merged files with a repeated key are silently accepted by the RON parser and only the last
/// value survives, unlike repeated device names which are rejected with a clear error.
#[test]
#[ignore = "T-37: duplicate RON map keys silently keep the last value"]
fn ron_rejects_duplicate_keys_in_project_maps() -> Result<()> {
    let mut project = Project::free("RON", "siemens")?;
    project.add_io(IoElement::new("lamp", IoKind::Lamp))?;
    project.tags.insert("START".into(), "I0.0".into());
    project.program = "NO(START) COIL(LAMP)".parse()?;
    let ron = project.to_ron()?;

    let mut accepted = Vec::new();
    let dup_tag = ron.replacen(
        "\"START\": \"I0.0\"",
        "\"START\": \"I0.0\",\n        \"START\": \"I0.1\"",
        1,
    );
    assert_ne!(dup_tag, ron, "the duplicate tag fixture did not change");
    if let Ok(parsed) = Project::parse_ron(&dup_tag) {
        accepted.push(format!(
            "tags: chave START repetida foi aceita e ficou com {:?}",
            parsed.tags.get("START")
        ));
    }

    let dup_wiring = ron.replacen(
        "\"lamp\": \"Q0.0\"",
        "\"lamp\": \"Q0.0\",\n        \"lamp\": \"Q0.1\"",
        1,
    );
    assert_ne!(
        dup_wiring, ron,
        "the duplicate wiring fixture did not change"
    );
    if let Ok(parsed) = Project::parse_ron(&dup_wiring) {
        accepted.push(format!(
            "wiring: chave lamp repetida foi aceita e ficou com {:?}",
            parsed.wiring.get("lamp")
        ));
    }

    let dup_scenario = ron.replacen(
        "            tags: {},\n",
        "            tags: {\n                \"START\": \"I0.0\",\n                \"START\": \"I0.1\",\n            },\n",
        1,
    );
    assert_ne!(
        dup_scenario, ron,
        "the duplicate scenario tags fixture did not change"
    );
    if let Ok(parsed) = Project::parse_ron(&dup_scenario) {
        accepted.push(format!(
            "scenario.tags: chave START repetida foi aceita e ficou com {:?}",
            parsed.scenarios[0].tags.get("START")
        ));
    }

    if !accepted.is_empty() {
        return Err(format!(
            "T-37: o RON aceitou chaves repetidas em silêncio (a última definição vence, sem erro nem aviso): {}",
            accepted.join("; ")
        )
        .into());
    }
    Ok(())
}

fn fb_project(program: &str) -> Result<Project> {
    let mut project = Project::free("FB", "siemens")?;
    for (name, address) in [
        ("START", "I0.0"),
        ("STOP", "I0.1"),
        ("LAMP", "Q0.0"),
        ("LAMP2", "Q0.1"),
    ] {
        project.tags.insert(name.into(), address.into());
    }
    project.program = program.parse()?;
    project.scenarios[0].scan_ms = 10;
    project.scenarios[0].duration_ms = 1000;
    Ok(project)
}

fn set_input(sim: &mut Simulation, token: &str, value: bool) -> Result<()> {
    let address = sim.profile.address(token)?;
    sim.input(address, Value::Bool(value))?;
    Ok(())
}

fn ticks(sim: &mut Simulation, count: usize) -> Result<()> {
    for _ in 0..count {
        sim.tick(false)?;
    }
    Ok(())
}

fn lamp(sim: &Simulation, name: &str) -> Result<bool> {
    let var = sim.variable(name)?;
    match sim.observe(&var)? {
        Value::Bool(value) => Ok(value),
        other => Err(format!("{name} não é BOOL: {other:?}").into()),
    }
}

/// T-40: The FB/USE cards promise that each USE instance keeps its own state for internal
/// timers, counters and edges ("Cada chamada usa a mesma lógica sem misturar a memória interna
/// com a de outra instância"). The expansion copies the body but leaves the timer T1 / counter
/// C0 operands unchanged, so compiling a second USE fails with "Instância T1/C0 já usada em
/// outra instrução" instead of giving each instance its own timer/counter.
#[test]
#[ignore = "T-40: FB with internal timer/counter rejects a second USE instance"]
fn fb_with_internal_timer_or_counter_supports_multiple_instances_independently() -> Result<()> {
    let mut failures = Vec::new();

    // Two independent on-delay timers inside the same reusable block.
    let timer_program = "USE(U1, Delay, START, LAMP)\nUSE(U2, Delay, STOP, LAMP2)\nFB(Delay, IN, OUT)\nNO(IN) TON(T1, T#100ms) COIL(OUT)\nEND()";
    let project = fb_project(timer_program)?;
    match Simulation::new(&project) {
        Err(error) => failures.push(format!(
            "FB com TON(T1) interno e dois USE(U1/U2): compilação recusada com '{error}'"
        )),
        Ok(mut sim) => {
            sim.mode(Mode::Run)?;
            set_input(&mut sim, "I0.0", true)?;
            ticks(&mut sim, 15)?;
            if !(lamp(&sim, "LAMP")? && !lamp(&sim, "LAMP2")?) {
                failures.push(format!(
                    "FB TON duas instâncias: U1={} U2={} após 150 ms (esperado U1=true, U2=false)",
                    lamp(&sim, "LAMP")?,
                    lamp(&sim, "LAMP2")?
                ));
            }
            set_input(&mut sim, "I0.1", true)?;
            ticks(&mut sim, 15)?;
            if !(lamp(&sim, "LAMP")? && lamp(&sim, "LAMP2")?) {
                failures.push(format!(
                    "FB TON duas instâncias: U1={} U2={} após mais 150 ms (esperado ambos true)",
                    lamp(&sim, "LAMP")?,
                    lamp(&sim, "LAMP2")?
                ));
            }
        }
    }

    // Two independent up counters inside the same reusable block.
    let counter_program = "USE(U1, Count, START, LAMP)\nUSE(U2, Count, STOP, LAMP2)\nFB(Count, IN, OUT)\nNO(IN) CTU(C0, 2) COIL(OUT)\nEND()";
    let project = fb_project(counter_program)?;
    match Simulation::new(&project) {
        Err(error) => failures.push(format!(
            "FB com CTU(C0) interno e dois USE(U1/U2): compilação recusada com '{error}'"
        )),
        Ok(mut sim) => {
            sim.mode(Mode::Run)?;
            for _ in 0..2 {
                set_input(&mut sim, "I0.0", true)?;
                ticks(&mut sim, 1)?;
                set_input(&mut sim, "I0.0", false)?;
                ticks(&mut sim, 1)?;
            }
            if !(lamp(&sim, "LAMP")? && !lamp(&sim, "LAMP2")?) {
                failures.push(format!(
                    "FB CTU duas instâncias: U1={} U2={} após 2 pulsos em U1 (esperado U1=true, U2=false)",
                    lamp(&sim, "LAMP")?,
                    lamp(&sim, "LAMP2")?
                ));
            }
            for _ in 0..2 {
                set_input(&mut sim, "I0.1", true)?;
                ticks(&mut sim, 1)?;
                set_input(&mut sim, "I0.1", false)?;
                ticks(&mut sim, 1)?;
            }
            if !(lamp(&sim, "LAMP")? && lamp(&sim, "LAMP2")?) {
                failures.push(format!(
                    "FB CTU duas instâncias: U1={} U2={} após 2 pulsos em U2 (esperado ambos true)",
                    lamp(&sim, "LAMP")?,
                    lamp(&sim, "LAMP2")?
                ));
            }
        }
    }

    if !failures.is_empty() {
        return Err(format!("T-40: {}", failures.join("; ")).into());
    }
    Ok(())
}

/// T-41: A project keeps a copy of the tag map and wiring inside every scenario. Renaming a tag
/// and profile conversion keep those copies in sync, but adding or removing a device on a free
/// panel only touches project.tags/wiring: the exported RON keeps scenarios[0].tags/wiring empty
/// or pointing at the removed device.
#[test]
#[ignore = "T-41: add_io/remove_io leave scenario tags/wiring copies stale"]
fn free_panel_add_and_remove_device_keep_scenario_copies_in_sync() -> Result<()> {
    let mut issues = Vec::new();
    let mut project = Project::free("Livre", "siemens")?;
    project.add_io(IoElement::new("lamp", IoKind::Lamp))?;
    if project.scenarios[0].tags != project.tags {
        issues.push(format!(
            "depois de add_io(lamp): scenario.tags={:?} ≠ project.tags={:?}",
            project.scenarios[0].tags, project.tags
        ));
    }
    if project.scenarios[0].wiring != project.wiring {
        issues.push(format!(
            "depois de add_io(lamp): scenario.wiring={:?} ≠ project.wiring={:?}",
            project.scenarios[0].wiring, project.wiring
        ));
    }

    // With synced copies (as a project saved/reopened would have), removing the device must also
    // drop its tag and wiring from the scenario copy.
    project.scenarios[0].tags.clone_from(&project.tags);
    project.scenarios[0].wiring.clone_from(&project.wiring);
    project.remove_io("lamp")?;
    if project.scenarios[0].tags != project.tags {
        issues.push(format!(
            "depois de remove_io(lamp): scenario.tags={:?} ≠ project.tags={:?}",
            project.scenarios[0].tags, project.tags
        ));
    }
    if project.scenarios[0].wiring != project.wiring {
        issues.push(format!(
            "depois de remove_io(lamp): scenario.wiring={:?} ≠ project.wiring={:?}",
            project.scenarios[0].wiring, project.wiring
        ));
    }

    if !issues.is_empty() {
        return Err(format!(
            "T-41: add_io/remove_io não sincronizam as cópias do cenário ativo: {}",
            issues.join("; ")
        )
        .into());
    }
    Ok(())
}
