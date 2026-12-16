//! Findings from CLP-Tester round 7, kept ignored until the owners fix them.
//! Run with `cargo test -p clp-scenario --test tester_round7_findings -- --ignored`.
use clp_scenario::{DeviceSymbol, LESSONS, electrical};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// T-24: The oven's `automatic` control is a maintained AUTO/MANUAL switch: the plant panel draws
/// a toggle, the I/O tab a checkbox, the card map sends `automatic` to "chave_seletora" and the
/// electrical view toggles it on click. The schematic/electrical model still classifies it as
/// `Push` (momentary pushbutton symbol), unlike `sel_*` and `permit`, which are `Selector`.
#[test]
#[ignore = "T-24: chave AUTO/MANUAL do forno aparece como botoeira Push no esquema elétrico e na Visão elétrica"]
fn oven_automatic_switch_is_drawn_as_a_selector_symbol() -> Result<()> {
    let lesson = LESSONS
        .iter()
        .find(|lesson| lesson.id == "oven")
        .ok_or("aula oven ausente")?;
    let project = lesson.project()?;
    let model = electrical(&project)?;
    let automatic = model
        .inputs
        .iter()
        .find(|device| device.port == "automatic")
        .ok_or("o forno não tem a chave automatic no modelo elétrico")?;
    assert_eq!(
        automatic.symbol,
        DeviceSymbol::Selector,
        "T-24: a chave AUTO/MANUAL do forno foi desenhada como {:?} (símbolo de botão momentâneo), mas é um comando mantido de duas posições",
        automatic.symbol
    );
    Ok(())
}
