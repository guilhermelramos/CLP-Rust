//! Findings from CLP-Tester round 9, kept ignored until the owners fix them.
//! Run with `cargo test -p clp-scenario --test tester_round9_findings -- --ignored`.
use clp_plant::{ContactForm, IoElement, IoKind};
use clp_scenario::Project;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// T-33: Removing a free-panel device after its homonymous tag was renamed leaves the renamed
/// tag behind and does not free the address, despite the Remover tooltip ("libera os endereços")
/// and Project::remove_io's promise to remove the tags that still point at the device addresses.
#[test]
#[ignore = "T-33: remover dispositivo depois de Renomear tag deixa a tag órfã e não libera o endereço"]
fn removing_a_device_after_renaming_its_tag_frees_the_address_and_tag() -> Result<()> {
    let mut project = Project::free("Livre", "siemens")?;
    project.add_io(IoElement::new(
        "botao1",
        IoKind::Button {
            form: ContactForm::NormallyOpen,
            latching: false,
        },
    ))?;
    project.add_io(IoElement::new("lamp1", IoKind::Lamp))?;
    // State of project.tags after Renomear tag BOTAO1 -> PARTIDA (same address token).
    let token = project
        .tags
        .remove("BOTAO1")
        .ok_or("a tag BOTAO1 deveria existir")?;
    project.tags.insert("PARTIDA".into(), token);

    project.remove_io("botao1")?;
    let orphan = project.tags.get("PARTIDA").cloned();
    assert!(
        orphan.is_none(),
        "T-33: após remover botao1, a tag renomeada PARTIDA continua em {:?} e o endereço I0.0 não foi liberado",
        orphan.as_deref().unwrap_or("")
    );
    let assigned = project.add_io(IoElement::new(
        "botao2",
        IoKind::Button {
            form: ContactForm::NormallyOpen,
            latching: false,
        },
    ))?;
    assert_eq!(
        assigned.first().map(|(_, addr)| addr.as_str()),
        Some("I0.0"),
        "T-33: depois de remover botao1 (I0.0), o próximo botão deveria reutilizar I0.0; recebeu {assigned:?} com tags {:?}",
        project.tags
    );
    Ok(())
}
