//! Findings from the CLP-Tester round 1, kept ignored until the owners fix them.
//! Run a specific test with `cargo test -p clp-scenario --test tester_findings -- --ignored <name>`.
use clp_core::{Mode, Value};
use clp_scenario::{
    ContactForm, DeviceSymbol, IoElement, IoKind, LESSONS, Project, Simulation, electrical,
};
use std::error::Error;
use std::path::Path;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn repo_text(relative: &str) -> Result<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    Ok(std::fs::read_to_string(root.join(relative))?)
}

fn lesson(id: &str) -> Result<Project> {
    let lesson = LESSONS
        .iter()
        .find(|item| item.id == id)
        .ok_or("aula ausente")?;
    Ok(lesson.project()?)
}

#[test]
#[ignore = "T-4: DECISIONS.md ainda chama parada e térmico de NF"]
fn decisions_do_not_call_stop_or_thermal_normally_closed() -> Result<()> {
    let text = repo_text("DECISIONS.md")?;
    for stale in [
        "vermelho com contato NF (só `stop`)",
        "Convenção didática adotada: parada e emergência são NF",
    ] {
        assert!(
            !text.contains(stale),
            "T-4: texto antigo contradiz a regra NA/NF: {stale}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "T-5: README.md está com a contagem antiga de testes"]
fn readme_test_count_is_current() -> Result<()> {
    let text = repo_text("README.md")?;
    assert!(
        !text.contains("**372 testes locais passaram**"),
        "T-5: a suíte atual tem 482 testes passando e 1 ignorado"
    );
    Ok(())
}

#[test]
#[ignore = "T-6: esquema elétrico desenha lâmpadas como contatores e entradas analógicas como botoeiras"]
fn schematic_symbols_match_lamps_and_analog_controls() -> Result<()> {
    let output_symbol = |lesson_id: &str, port: &str| -> Result<Option<DeviceSymbol>> {
        let model = electrical(&lesson(lesson_id)?)?;
        Ok(model
            .outputs
            .iter()
            .find(|device| device.port == port)
            .map(|device| device.symbol))
    };
    for (lesson_id, port) in [
        ("filling", "batch"),
        ("pumps", "alarm"),
        ("parking", "full_sign"),
        ("coldroom", "warning"),
    ] {
        assert_eq!(
            output_symbol(lesson_id, port)?,
            Some(DeviceSymbol::Lamp),
            "T-6: {lesson_id}:{port} é sinaleiro/lâmpada, não contator"
        );
    }
    let oven = electrical(&lesson("oven")?)?;
    for port in ["manual", "setpoint"] {
        let symbol = oven
            .inputs
            .iter()
            .find(|device| device.port == port)
            .map(|device| device.symbol);
        assert_eq!(
            symbol,
            Some(DeviceSymbol::Analog),
            "T-6: oven:{port} é entrada analógica (AI), não botoeira"
        );
    }
    Ok(())
}

#[test]
#[ignore = "T-7: DECISIONS diz que scan sozinho retoma o scan em fases, mas ele retorna Idle"]
fn decisions_match_phase_scan_resume_behavior() -> Result<()> {
    let text = repo_text("DECISIONS.md")?;
    assert!(
        !text.contains("um `scan`, `step` ou `set_mode(Run)` retoma a mesma execução"),
        "T-7: scan() sozinho retorna Idle quando paused; só set_mode(Run) ou step() retomam"
    );
    Ok(())
}

#[test]
#[ignore = "T-9: Partida a frio/quente não zera relógio virtual nem planta"]
fn restart_resets_virtual_clock_and_plant() -> Result<()> {
    let project = lesson("tank")?;
    let mut sim = Simulation::new(&project)?;
    sim.mode(Mode::Run)?;
    sim.plant.set_control("start", Value::Bool(true))?;
    for _ in 0..100 {
        sim.tick(false)?;
    }
    assert!(sim.now_ms > 0);
    let volume_before = sim
        .state
        .get("volume")
        .map(|v| v.as_number())
        .unwrap_or(0.0);
    assert!(volume_before > 15.0);
    sim.restart(true)?;
    assert_eq!(
        sim.now_ms, 0,
        "T-9: o relógio virtual deve voltar ao início"
    );
    assert_eq!(
        sim.state.get("volume").map(|v| v.as_number()),
        Some(15.0),
        "T-9: a partida a frio deve zerar o estado da planta"
    );
    Ok(())
}

#[test]
#[ignore = "T-10: add_io escolhe endereço já usado por tag existente sem fiação"]
fn add_io_avoids_addresses_used_by_existing_unwired_tags() -> Result<()> {
    let mut project = Project::free("Alias", "siemens")?;
    project.tags.insert("SPARE".into(), "I0.0".into());
    let assigned = project.add_io(IoElement::new(
        "start",
        IoKind::Button {
            form: ContactForm::NormallyOpen,
            latching: false,
        },
    ))?;
    assert_ne!(
        assigned.first().map(|(_, address)| address.as_str()),
        Some("I0.0"),
        "T-10: I0.0 já era usado pela tag SPARE"
    );
    assert_ne!(project.tags.get("START"), project.tags.get("SPARE"));
    Ok(())
}
