//! Removing a device of a free panel frees its addresses and every tag that names them.
use clp_scenario::{ContactForm, IoElement, IoKind, Project, TagMeta};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn button(name: &str) -> IoElement {
    IoElement::new(
        name,
        IoKind::Button {
            form: ContactForm::NormallyOpen,
            latching: false,
        },
    )
}

#[test]
fn removing_a_device_drops_every_tag_on_its_addresses_and_keeps_the_others() -> Result {
    let mut project = Project::free("Livre", "siemens")?;
    project.add_io(button("a"))?;
    project.add_io(button("b"))?;
    // A renamed tag, an extra alias of the same address and a comment on the renamed tag.
    let token = project.tags.remove("A").ok_or("tag A")?;
    project.tags.insert("PARTIDA".into(), token.clone());
    project.tags.insert("ALIAS".into(), token);
    project.tag_meta.insert(
        "PARTIDA".into(),
        TagMeta {
            initial: None,
            comment: "start".into(),
        },
    );
    project.remove_io("a")?;
    assert!(!project.tags.contains_key("PARTIDA"));
    assert!(!project.tags.contains_key("ALIAS"));
    assert!(project.tag_meta.is_empty());
    assert_eq!(project.tags.get("B").map(String::as_str), Some("I0.1"));
    assert_eq!(project.wiring.get("b").map(String::as_str), Some("I0.1"));
    Ok(())
}

#[test]
fn panel_edits_keep_the_active_scenario_copies_equal_to_the_project() -> Result {
    let mut project = Project::free("Livre", "siemens")?;
    project.add_io(button("a"))?;
    project.add_io(button("b"))?;
    assert_eq!(project.scenarios[0].tags, project.tags);
    assert_eq!(project.scenarios[0].wiring, project.wiring);
    project.rewire("b", "I0.5")?;
    assert_eq!(
        project.scenarios[0].wiring.get("b"),
        Some(&"I0.5".to_string())
    );
    assert_eq!(project.scenarios[0].tags, project.tags);
    project.remove_io("a")?;
    assert_eq!(project.scenarios[0].tags, project.tags);
    assert_eq!(project.scenarios[0].wiring, project.wiring);
    assert!(!project.scenarios[0].wiring.contains_key("a"));
    Ok(())
}
