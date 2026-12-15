//! U4a acceptance tests: every instruction has a complete card, examples compile
//! in their profiles and every timing step matches the real Simulation.
use clp_core::{Mode, ProcessImage, Value};
use clp_ladder::{Diagram, Element, Tags, compile, compile_with_udts, op_mnemonic, resolve_typed};
use clp_profiles::{BUILTINS, Profile};
use clp_scenario::cards::{self, CardCategory, PROFILE_IDS};
use clp_scenario::{Project, Simulation};
use std::collections::BTreeSet;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn sentence_count(text: &str) -> usize {
    text.split(['.', '!', '?'])
        .filter(|part| !part.trim().is_empty())
        .count()
}

fn collect_ops<'a>(elements: &'a [Element], out: &mut Vec<&'a str>) {
    for element in elements {
        match element {
            Element::Block { op, .. } => out.push(op.as_str()),
            Element::Parallel(paths) => {
                for path in paths {
                    collect_ops(path, out);
                }
            }
        }
    }
}

fn values_match(got: Value, want: Value) -> bool {
    match (got, want) {
        (Value::Real(a), Value::Real(b)) => (a - b).abs() <= 1e-4,
        _ => got == want,
    }
}

#[test]
fn every_instruction_has_a_card_and_matches_profile_mnemonics() -> Result {
    let cards = cards::all()?;
    let iec = Profile::builtin("iec")?;
    let expected: BTreeSet<String> = iec.instructions.iter().map(|s| s.to_string()).collect();
    let actual: BTreeSet<String> = cards.iter().map(|c| c.instruction.clone()).collect();
    assert_eq!(actual, expected, "cards must cover every IEC instruction");
    assert_eq!(cards.len(), 64, "unexpected number of cards");

    let mut union = BTreeSet::new();
    for &(id, _) in BUILTINS {
        let profile = Profile::builtin(id)?;
        union.extend(profile.instructions.iter().cloned());
    }
    assert_eq!(actual, union, "union of all profiles exceeds IEC list");

    for card in cards {
        assert_eq!(
            cards::find(&card.instruction)?.map(|c| c.instruction.as_str()),
            Some(card.instruction.as_str())
        );
        for &(id, _) in BUILTINS {
            let profile = Profile::builtin(id)?;
            let form = card
                .profiles
                .get(id)
                .ok_or_else(|| format!("{} missing profile {id}", card.instruction))?;
            let available = profile
                .instructions
                .iter()
                .any(|op| op == &card.instruction);
            assert_eq!(
                form.available, available,
                "{} availability in {id}",
                card.instruction
            );
            if available {
                assert_eq!(
                    form.name,
                    op_mnemonic(&profile, &card.instruction),
                    "{} mnemonic in {id}",
                    card.instruction
                );
                assert!(
                    !form.form.trim().is_empty(),
                    "{} empty form in {id}",
                    card.instruction
                );
            } else {
                assert_eq!(
                    form.name, "—",
                    "{} unavailable name in {id}",
                    card.instruction
                );
                assert!(
                    form.form.contains("Não disponível"),
                    "{} unavailable form in {id}",
                    card.instruction
                );
            }
        }
        for (index, (id, _)) in card.profiles.iter().into_iter().enumerate() {
            assert_eq!(id, PROFILE_IDS[index]);
        }
    }
    Ok(())
}

#[test]
fn cards_have_complete_beginner_content_in_portuguese() -> Result {
    for card in cards::all()? {
        let id = &card.instruction;
        assert!(!card.name.trim().is_empty(), "{id}: empty name");
        assert!(!card.summary.trim().is_empty(), "{id}: empty summary");
        assert!(
            !card.summary.contains('\n'),
            "{id}: summary must be one line"
        );
        assert!(
            !card.category.label().is_empty(),
            "{id}: empty category label"
        );
        let sentences = sentence_count(&card.description);
        assert!(
            (3..=5).contains(&sentences),
            "{id}: description has {sentences} sentences, expected 3..=5: {}",
            card.description
        );
        assert!(!card.inputs.is_empty(), "{id}: no inputs");
        assert!(!card.outputs.is_empty(), "{id}: no outputs");
        for field in card
            .inputs
            .iter()
            .chain(&card.outputs)
            .chain(&card.parameters)
        {
            assert!(!field.name.trim().is_empty(), "{id}: field without name");
            assert!(!field.kind.trim().is_empty(), "{id}: field without kind");
            assert!(
                !field.description.trim().is_empty(),
                "{id}: field without description"
            );
        }
        assert!(
            (2..=3).contains(&card.common_errors.len()),
            "{id}: {} common errors, expected 2..=3",
            card.common_errors.len()
        );
        for error in &card.common_errors {
            assert!(!error.trim().is_empty(), "{id}: empty common error");
        }
        assert!(
            !card.example.program.trim().is_empty(),
            "{id}: empty example"
        );
        assert!(!card.example.tags.is_empty(), "{id}: example without tags");
        for tag in card.example.initials.keys() {
            assert!(
                card.example.tags.contains_key(tag),
                "{id}: initial value for unknown tag '{tag}'"
            );
        }
        assert!(
            card.timing.len() >= 2,
            "{id}: timing needs at least 2 points"
        );
        for step in &card.timing {
            assert!(!step.inputs.is_empty(), "{id}: timing step without inputs");
            assert!(
                !step.outputs.is_empty(),
                "{id}: timing step without outputs"
            );
            assert_eq!(step.at_ms % 10, 0, "{id}: timing step not on a 10 ms scan");
            for tag in step.inputs.keys().chain(step.outputs.keys()) {
                assert!(
                    card.example.tags.contains_key(tag),
                    "{id}: timing tag '{tag}' is not declared in the example"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn every_example_compiles_and_opens_in_every_available_profile() -> Result {
    for card in cards::all()? {
        let project = card.example_project_for("iec")?;
        let mut ops = Vec::new();
        for rung in &project.program.rungs {
            collect_ops(&rung.elements, &mut ops);
        }
        assert!(
            ops.iter().any(|op| *op == card.instruction),
            "{} example does not use the instruction: {:?}",
            card.instruction,
            ops
        );
        let _sim = Simulation::new(&project)?;
        for &(id, _) in BUILTINS {
            let available = card
                .profiles
                .get(id)
                .map(|form| form.available)
                .unwrap_or(false);
            let result = card.example_project_for(id);
            if available {
                let converted = result?;
                compile_with_udts(
                    &converted.program,
                    &converted.profile,
                    &converted.tags,
                    &converted.udts,
                )?;
                let _sim = Simulation::new(&converted)?;
            } else {
                assert!(
                    result.is_err(),
                    "{} example must be refused in {id}",
                    card.instruction
                );
            }
        }
    }
    Ok(())
}

#[test]
fn every_timing_diagram_matches_the_real_simulation() -> Result {
    for card in cards::all()? {
        for &(profile_id, _) in BUILTINS {
            let available = card
                .profiles
                .get(profile_id)
                .map(|form| form.available)
                .unwrap_or(false);
            if !available {
                continue;
            }
            let project = card.example_project_for(profile_id)?;
            let scan_ms = project.scenarios[0].scan_ms;
            assert_eq!(scan_ms, 10, "{}: example scan period", card.instruction);
            let mut sim = Simulation::new(&project)?;
            sim.mode(Mode::Run)?;
            for step in &card.timing {
                assert_eq!(
                    step.at_ms % scan_ms,
                    0,
                    "{} ({profile_id}): timing step {} ms is off the scan grid",
                    card.instruction,
                    step.at_ms
                );
                while sim.next_scan_ms < step.at_ms {
                    sim.tick(false)?;
                }
                assert_eq!(
                    sim.next_scan_ms, step.at_ms,
                    "{} ({profile_id}): scan grid drift at {} ms",
                    card.instruction, step.at_ms
                );
                for (tag, expected) in &step.inputs {
                    let addr = resolve_typed(&project.profile, &project.tags, &project.udts, tag)?;
                    let value = expected.to_value(addr.area.kind())?;
                    if addr.area.is_input() {
                        sim.input(addr, value)?;
                    } else {
                        sim.plc.memory.write(addr, value)?;
                    }
                }
                sim.tick(false)?;
                assert_eq!(
                    sim.now_ms, step.at_ms,
                    "{} ({profile_id}): simulated time after scan",
                    card.instruction
                );
                for (tag, expected) in &step.outputs {
                    let addr = resolve_typed(&project.profile, &project.tags, &project.udts, tag)?;
                    let want = expected.to_value(addr.area.kind())?;
                    let got = sim.plc.memory.read(addr)?;
                    assert!(
                        values_match(got, want),
                        "{} ({profile_id}) at {} ms: {tag} expected {want:?}, got {got:?}",
                        card.instruction,
                        step.at_ms
                    );
                }
            }
        }
    }
    Ok(())
}

fn form_diagram(
    card: &cards::Card,
    profile_id: &str,
    profile: &Profile,
    with_context: bool,
) -> Result<Diagram> {
    let form = card.profiles.get(profile_id).ok_or("perfil ausente")?;
    let mut diagram = Diagram::parse_for_profile(&form.form, profile).map_err(|e| {
        format!(
            "{} ({profile_id}): forma '{}': {e}",
            card.instruction, form.form
        )
    })?;
    if !with_context {
        return Ok(diagram);
    }
    let context =
        |source: &str| -> Result<Diagram> { Ok(Diagram::parse_for_profile(source, profile)?) };
    match card.instruction.as_str() {
        "JMP" => diagram.rungs.append(&mut context("LABEL(After)")?.rungs),
        "SUBROUTINE" | "FB" => diagram.rungs.append(&mut context("END()")?.rungs),
        "CALL" => diagram
            .rungs
            .append(&mut context("SUBROUTINE(Work)\nEND()")?.rungs),
        "END" => {
            let mut prefix = context("SUBROUTINE(Work)")?;
            prefix.rungs.append(&mut diagram.rungs);
            diagram = prefix;
        }
        "RET" => {
            let mut prefix = context("SUBROUTINE(Work)")?;
            prefix.rungs.append(&mut diagram.rungs);
            diagram = prefix;
            diagram.rungs.append(&mut context("END()")?.rungs);
        }
        "USE" => diagram
            .rungs
            .append(&mut context("FB(Edge, In, Out)\nEND()")?.rungs),
        _ => {}
    }
    Ok(diagram)
}

#[test]
fn every_profile_form_round_trips_compiles_and_matches_converted_iec() -> Result {
    for card in cards::all()? {
        let iec = Profile::builtin("iec")?;
        let iec_form = card.profiles.get("iec").ok_or("perfil ausente")?;
        let iec_diagram = form_diagram(card, "iec", &iec, false)?;
        assert_eq!(
            iec_diagram.format_for_profile(&iec).trim_end(),
            iec_form.form,
            "{} (iec): forma fora da convenção",
            card.instruction
        );
        let iec_full = form_diagram(card, "iec", &iec, true)?;
        for &(id, _) in BUILTINS {
            let form = card.profiles.get(id).ok_or("perfil ausente")?;
            if !form.available {
                continue;
            }
            let profile = Profile::builtin(id)?;
            let diagram = form_diagram(card, id, &profile, false)?;
            assert_eq!(
                diagram.format_for_profile(&profile).trim_end(),
                form.form,
                "{} ({id}): forma fora da convenção",
                card.instruction
            );
            assert_eq!(
                Diagram::parse_for_profile(&diagram.format_for_profile(&profile), &profile)?,
                diagram,
                "{} ({id}): round-trip da forma",
                card.instruction
            );
            let full = form_diagram(card, id, &profile, true)?;
            compile(&full, &profile, &Tags::new()).map_err(|e| {
                format!(
                    "{} ({id}): forma '{}' não compila: {e}",
                    card.instruction, form.form
                )
            })?;
            if id != "iec" {
                let mut project = Project::free("Formas", "iec")?;
                project.program = iec_full.clone();
                let converted = project.converted(profile)?;
                assert_eq!(
                    converted.program, full,
                    "{} ({id}): forma difere da conversão do IEC",
                    card.instruction
                );
            }
        }
    }
    Ok(())
}

#[test]
fn timer_and_counter_forms_use_profile_instances_and_same_presets() -> Result {
    let timers = [
        ("iec", "T0", "T#5s"),
        ("siemens", "T0", "T#5s"),
        ("slc", "T4:0", "T#5s"),
        ("mitsubishi", "T0", "T#5s"),
        ("clic", "T1", "T#5s"),
    ];
    let counters = [
        ("iec", "C0", "3"),
        ("siemens", "C0", "3"),
        ("slc", "C5:0", "3"),
        ("mitsubishi", "C0", "3"),
        ("clic", "C1", "3"),
    ];
    for card in cards::all()? {
        let cases: &[(&str, &str, &str)] = match card.category {
            CardCategory::Timer => &timers,
            CardCategory::Counter => &counters,
            _ => continue,
        };
        for &(id, instance, preset) in cases {
            let form = card.profiles.get(id).ok_or("perfil ausente")?;
            if !form.available {
                continue;
            }
            let preset = if card.instruction == "CTUD" {
                "2"
            } else {
                preset
            };
            let expected = format!("{}({instance}, {preset}", form.name);
            assert!(
                form.form.contains(&expected),
                "{} ({id}): esperado '{expected}' em '{}'",
                card.instruction,
                form.form
            );
        }
    }
    Ok(())
}
