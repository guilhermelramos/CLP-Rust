use clp_ladder::{Tags, export_xml};
use clp_profiles::Profile;
use roxmltree::Document;
use std::collections::BTreeSet;

#[test]
fn nested_connectivity_modifiers_and_escaped_comments() -> Result<(), Box<dyn std::error::Error>> {
    let diagram =
        "{ P(X0) | NO(Y0) { N(X1) | NC(X10) } } SET(Y0) // A & B < C\nNO(X2) RESET(Y0)".parse()?;
    let xml = export_xml(&diagram, &Profile::builtin("mitsubishi")?, &Tags::new())?;
    let doc = Document::parse(&xml)?;
    assert_eq!(
        doc.root_element().tag_name().namespace(),
        Some("http://www.plcopen.org/xml/tc6_0201")
    );
    let mut ids = BTreeSet::new();
    for node in doc.descendants() {
        if let Some(id) = node.attribute("localId") {
            assert!(ids.insert(id));
        }
        if let Some(id) = node.attribute("refLocalId") {
            assert!(ids.contains(id));
        }
    }
    let nodes = doc.descendants();
    assert!(
        nodes
            .clone()
            .any(|e| e.attribute("address") == Some("%IX1.0"))
    );
    assert!(nodes.clone().any(|e| e.text() == Some("A & B < C")));
    for (key, value) in [
        ("edge", "rising"),
        ("edge", "falling"),
        ("storage", "set"),
        ("storage", "reset"),
        ("negated", "true"),
    ] {
        assert!(nodes.clone().any(|e| e.attribute(key) == Some(value)));
    }
    assert!(nodes.clone().any(|e| {
        e.has_tag_name("connectionPointIn")
            && e.children()
                .filter(|n| n.has_tag_name("connection"))
                .count()
                == 3
    }));
    Ok(())
}

#[test]
fn typed_blocks_link_to_instances_and_write_results() -> Result<(), Box<dyn std::error::Error>> {
    let program =
        "NO(I0.0) TON(T0, T#2s)\nNO(T0) CTU(C0, 3, I0.1)\nGE(C0.CV, 2) MOVE(8, MW0)".parse()?;
    let xml = export_xml(&program, &Profile::builtin("siemens")?, &Tags::new())?;
    let doc = Document::parse(&xml)?;
    for kind in ["TON", "CTU"] {
        let block = doc
            .descendants()
            .find(|e| e.attribute("typeName") == Some(kind))
            .ok_or("block")?;
        assert!(doc.descendants().any(|v| {
            v.has_tag_name("variable")
                && v.attribute("name") == block.attribute("instanceName")
                && v.descendants()
                    .any(|d| d.has_tag_name("derived") && d.attribute("name") == Some(kind))
        }));
    }
    assert!(doc.descendants().any(|e| e.has_tag_name("outVariable")));
    assert!(xml.contains("T#2000ms"));
    assert!(xml.contains("PlcCounterQ0.CV"));
    Ok(())
}

#[test]
fn deterministic_header_and_neg_block_export() -> Result<(), Box<dyn std::error::Error>> {
    let profile = Profile::builtin("siemens")?;
    let program = "NO(I0.0) NEG(MW0, MW1)".parse()?;
    let first = export_xml(&program, &profile, &Tags::new())?;
    std::thread::sleep(std::time::Duration::from_millis(2));
    let second = export_xml(&program, &profile, &Tags::new())?;
    assert_eq!(first, second, "export must not depend on the wall clock");
    assert!(first.contains(r#"creationDateTime="1970-01-01T00:00:00Z""#));

    let doc = Document::parse(&first)?;
    let block = doc
        .descendants()
        .find(|e| e.attribute("typeName") == Some("NEG"))
        .ok_or("NEG block missing")?;
    let input = block
        .descendants()
        .find(|e| e.has_tag_name("variable") && e.attribute("formalParameter") == Some("IN"))
        .ok_or("NEG IN pin missing")?;
    assert!(
        input
            .descendants()
            .any(|e| { e.has_tag_name("expression") && e.text() == Some("PlcWord0") })
    );
    let out = doc
        .descendants()
        .find(|e| e.has_tag_name("outVariable"))
        .ok_or("NEG outVariable missing")?;
    assert!(
        out.descendants()
            .any(|e| { e.has_tag_name("expression") && e.text() == Some("PlcWord1") })
    );
    Ok(())
}

#[test]
fn unsupported_or_invalid_elements_never_disappear() -> Result<(), Box<dyn std::error::Error>> {
    let profile = Profile::builtin("siemens")?;
    for text in [
        "NO(I0.0) RTO(T0, T#1s)",
        "COIL(I0.0)",
        "NO(I0.0) TON(T0,T#1s,I0.1)",
        "NO(T0) COIL(Q0.0)",
    ] {
        assert!(
            export_xml(&text.parse()?, &profile, &Tags::new()).is_err(),
            "{text}"
        );
    }
    Ok(())
}
