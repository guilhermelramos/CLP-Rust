//! U4c acceptance tests: field-device cards are complete, link to real
//! instructions and plants, and every example behaves as its timing says.
use clp_core::{Mode, ProcessImage, Value};
use clp_ladder::resolve_typed;
use clp_plant::PLANTS;
use clp_scenario::Simulation;
use clp_scenario::cards;
use clp_scenario::equipment::{self, EquipmentCategory};
use std::collections::BTreeSet;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const REQUIRED: &[&str] = &[
    "botoeira_na",
    "botoeira_nf",
    "botao_emergencia",
    "chave_seletora",
    "sensor_indutivo",
    "sensor_fotoeletrico",
    "fim_de_curso",
    "boia_nivel",
    "transmissor_analogico",
    "encoder",
    "rele_termico",
    "contator",
    "motor",
    "valvula_solenoide",
    "cilindro_pneumatico",
    "resistencia_aquecimento",
    "lampada_sinaleira",
    "buzina",
];

fn values_match(got: Value, want: Value) -> bool {
    match (got, want) {
        (Value::Real(a), Value::Real(b)) => (a - b).abs() <= 1e-4,
        _ => got == want,
    }
}

#[test]
fn the_requested_devices_all_have_a_card() -> Result {
    let ids: BTreeSet<&str> = equipment::all()?.iter().map(|c| c.id.as_str()).collect();
    for wanted in REQUIRED {
        assert!(ids.contains(wanted), "missing equipment card {wanted}");
    }
    assert_eq!(ids.len(), REQUIRED.len(), "unexpected extra cards: {ids:?}");
    for card in equipment::all()? {
        assert_eq!(
            equipment::find(&card.id.to_uppercase())?.map(|c| c.id.as_str()),
            Some(card.id.as_str())
        );
    }
    Ok(())
}

#[test]
fn every_category_is_used_and_labelled() -> Result {
    let used: BTreeSet<String> = equipment::all()?
        .iter()
        .map(|c| c.category.label().to_string())
        .collect();
    for category in [
        EquipmentCategory::Comando,
        EquipmentCategory::Sensor,
        EquipmentCategory::Protecao,
        EquipmentCategory::Atuador,
        EquipmentCategory::Sinalizacao,
    ] {
        assert!(used.contains(category.label()), "{category:?} has no card");
    }
    Ok(())
}

#[test]
fn links_point_to_real_instruction_cards_and_plants() -> Result {
    let plants: BTreeSet<&str> = PLANTS.iter().map(|(id, _)| *id).collect();
    for card in equipment::all()? {
        for instruction in &card.instructions {
            assert!(
                cards::find(instruction)?.is_some(),
                "{}: unknown instruction {instruction}",
                card.id
            );
        }
        for plant in &card.plants {
            assert!(
                plants.contains(plant.as_str()),
                "{}: plant {plant}",
                card.id
            );
        }
    }
    // Every plant that has a physical process explains at least one device,
    // and the reverse lookup finds the cards that mention an instruction.
    for (plant, _) in PLANTS.iter() {
        assert!(
            !equipment::for_plant(plant)?.is_empty(),
            "plant {plant} has no device card"
        );
    }
    assert!(
        equipment::for_instruction("NO")?
            .iter()
            .any(|c| c.id == "botoeira_na")
    );
    Ok(())
}

#[test]
fn every_example_compiles_and_every_timing_matches_the_simulation() -> Result {
    for card in equipment::all()? {
        let project = card.example_project()?;
        let scan_ms = project.scenarios[0].scan_ms;
        let mut sim = Simulation::new(&project)?;
        sim.mode(Mode::Run)?;
        for step in &card.timing {
            assert_eq!(step.at_ms % scan_ms, 0, "{}: off the scan grid", card.id);
            while sim.next_scan_ms < step.at_ms {
                sim.tick(false)?;
            }
            for (tag, value) in &step.inputs {
                let addr = resolve_typed(&project.profile, &project.tags, &project.udts, tag)?;
                let value = value.to_value(addr.area.kind())?;
                if addr.area.is_input() {
                    sim.input(addr, value)?;
                } else {
                    sim.plc.memory.write(addr, value)?;
                }
            }
            sim.tick(false)?;
            for (tag, expected) in &step.outputs {
                let addr = resolve_typed(&project.profile, &project.tags, &project.udts, tag)?;
                let want = expected.to_value(addr.area.kind())?;
                let got = sim.plc.memory.read(addr)?;
                assert!(
                    values_match(got, want),
                    "{} at {} ms: {tag} expected {want:?}, got {got:?}",
                    card.id,
                    step.at_ms
                );
            }
        }
    }
    Ok(())
}
