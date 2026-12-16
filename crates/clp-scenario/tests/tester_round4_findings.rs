//! Findings from CLP-Tester round 4, kept ignored until the owners fix them.
//! Run with `cargo test -p clp-scenario --test tester_round4_findings -- --ignored`.
use clp_scenario::{ContactForm, IoElement, IoKind, Project};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

#[test]
#[ignore = "T-17: rewire aceita endereço já usado por tag existente sem fiação e cria alias silencioso"]
fn rewire_avoids_addresses_used_by_existing_unwired_tags() -> Result<()> {
    let mut project = Project::free("Alias rewire", "siemens")?;
    project.tags.insert("SPARE".into(), "I0.1".into());
    project.add_io(IoElement::new(
        "start",
        IoKind::Button {
            form: ContactForm::NormallyOpen,
            latching: false,
        },
    ))?;
    assert_eq!(project.tags.get("START").map(String::as_str), Some("I0.0"));
    let result = project.rewire("start", "I0.1");
    assert!(
        result.is_err() || project.tags.get("START") != project.tags.get("SPARE"),
        "T-17: I0.1 já era usado pela tag SPARE (sem fiação); religar start para lá cria duas tags no mesmo endereço"
    );
    Ok(())
}
