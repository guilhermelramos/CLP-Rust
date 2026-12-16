//! Findings from CLP-Tester round 8, kept ignored until the owners fix them.
//! Run with `cargo test -p clp-scenario --test tester_round8_findings -- --ignored`.
use clp_core::{Mode, Value};
use clp_ladder::resolve_typed;
use clp_plant::{ContactForm, IoElement, IoKind};
use clp_scenario::{Action, DeviceSymbol, Event, LESSONS, Project, Scalar, Simulation, electrical};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// T-28: `clp_scenario::electrical` (and the SVG/schematic built from it) derives the input
/// symbol from the port name and power-up value only, not from the free-panel device kind.
/// A free-panel normally closed pushbutton rests at 1, so the T-24 rule draws it as a held
/// selector instead of PushNc (and drops the normally-closed mark), and a free-panel selector
/// only has its first position at 1: positions 2 and 3 are drawn as momentary pushbuttons.
#[test]
#[ignore = "T-28: painel livre desenha botão NF como Selector e posições 2+ da seletora como Push"]
fn free_panel_nc_button_and_selector_positions_use_their_device_symbols() -> Result<()> {
    let mut project = Project::free("Livre", "siemens")?;
    project.add_io(IoElement::new(
        "stop",
        IoKind::Button {
            form: ContactForm::NormallyClosed,
            latching: false,
        },
    ))?;
    project.add_io(IoElement::new(
        "seletora",
        IoKind::Selector { positions: 3 },
    ))?;
    project.add_io(IoElement::new("lamp", IoKind::Lamp))?;
    let model = electrical(&project)?;
    let mut failures = Vec::new();
    let stop = model
        .inputs
        .iter()
        .find(|d| d.port == "stop")
        .ok_or("o modelo elétrico não tem o botão NF stop")?;
    if stop.symbol != DeviceSymbol::PushNc || !stop.normally_closed {
        failures.push(format!(
            "botão NF livre 'stop' desenhado como {:?} (normally_closed={}) em vez de PushNc com marca NF",
            stop.symbol, stop.normally_closed
        ));
    }
    for pos in 1..=3 {
        let port = format!("seletora_{pos}");
        let device = model
            .inputs
            .iter()
            .find(|d| d.port == port)
            .ok_or_else(|| format!("o modelo elétrico não tem {port}"))?;
        if device.symbol != DeviceSymbol::Selector {
            failures.push(format!(
                "seletora livre '{port}' desenhada como {:?} em vez de Selector",
                device.symbol
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "T-28: símbolos elétricos do painel livre ignoram o tipo do dispositivo: {}",
        failures.join("; ")
    );
    Ok(())
}

/// T-31: The Manual/Auto (and the free-panel selector) exclusivity is enforced only in the GUI
/// click paths. Writing the control inputs through `Simulation::input` (the path used by Modbus
/// coil writes) or through a scenario `Set` event leaves both positions at 1, although the
/// selector card says only one position is 1 at a time.
#[test]
#[ignore = "T-31: seletora aceita duas posições em 1 via Simulation::input/eventos (Modbus)"]
fn selector_positions_stay_exclusive_through_inputs_and_events() -> Result<()> {
    let mut failures = Vec::new();

    // Panel lesson: sel_manual and sel_auto through Simulation::input (Modbus input writes).
    let panel = LESSONS
        .iter()
        .find(|l| l.id == "panel")
        .ok_or("aula panel ausente")?
        .project()?;
    let mut sim = Simulation::new(&panel)?;
    sim.mode(Mode::Run)?;
    let manual = resolve_typed(&panel.profile, &panel.tags, &panel.udts, "SEL_MANUAL")?;
    let auto = resolve_typed(&panel.profile, &panel.tags, &panel.udts, "SEL_AUTO")?;
    sim.input(manual, Value::Bool(true))?;
    sim.input(auto, Value::Bool(true))?;
    let controls = sim.plant.controls();
    if controls.get("sel_manual") != Some(&Value::Bool(false))
        || controls.get("sel_auto") != Some(&Value::Bool(true))
    {
        failures.push(format!(
            "Simulation::input deixou a seletora com Manual={:?} e Auto={:?} (esperado Manual=false, Auto=true)",
            controls.get("sel_manual"),
            controls.get("sel_auto")
        ));
    }

    // Panel lesson: scenario Set events on both positions.
    let mut sim = Simulation::new(&panel)?;
    for target in ["sel_manual", "sel_auto"] {
        sim.event(&Event {
            at_ms: 0,
            action: Action::Set,
            target: target.into(),
            value: Some(Scalar::Boolean(true)),
            fault: None,
        })?;
    }
    let controls = sim.plant.controls();
    if controls.get("sel_manual") == Some(&Value::Bool(true))
        && controls.get("sel_auto") == Some(&Value::Bool(true))
    {
        failures
            .push("evento Set deixou sel_manual=true e sel_auto=true ao mesmo tempo".to_owned());
    }

    // Free-panel selector: each position is its own control port.
    let mut free = Project::free("Seletora", "siemens")?;
    free.add_io(IoElement::new("dose", IoKind::Selector { positions: 3 }))?;
    let mut sim = Simulation::new(&free)?;
    sim.mode(Mode::Run)?;
    let p1 = resolve_typed(&free.profile, &free.tags, &free.udts, "DOSE_1")?;
    let p2 = resolve_typed(&free.profile, &free.tags, &free.udts, "DOSE_2")?;
    sim.input(p1, Value::Bool(true))?;
    sim.input(p2, Value::Bool(true))?;
    let controls = sim.plant.controls();
    if controls.get("dose_1") == Some(&Value::Bool(true))
        && controls.get("dose_2") == Some(&Value::Bool(true))
    {
        failures
            .push("seletora livre ficou com dose_1=true e dose_2=true ao mesmo tempo".to_owned());
    }

    assert!(
        failures.is_empty(),
        "T-31: exclusividade das posições da seletora não vale para Simulation::input/eventos (Modbus): {}",
        failures.join("; ")
    );
    Ok(())
}
