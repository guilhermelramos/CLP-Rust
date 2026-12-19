use clp_ladder::{Diagram, Element, Tags, compile, op_mnemonic};
use clp_profiles::{BUILTINS, Profile, Syntax};
use clp_scenario::{LESSONS, Project, Simulation, challenge::CHALLENGES, verify};
use std::{fs, path::Path};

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

#[test]
fn project_load_accepts_profile_mnemonics_in_ld_files() -> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    fs::write(
        tmp.path().join("main.ld"),
        "{ XIC(START) | XIC(KM) } XIO(STOP) OTE(KM)\n",
    )?;
    let scenario = r#"
name = "Selo SLC"
profile = "slc"
plant = "motor"
seed = 42
program = "main.ld"
duration_ms = 500
scan_ms = 10
step_ms = 5

[wiring]
start = "I:0/0"
stop = "I:0/1"
thermal = "I:0/2"
running = "I:0/3"
permit = "I:0/4"
main = "O:0/0"

[tags]
START = "I:0/0"
STOP = "I:0/1"
KM = "O:0/0"
"#;
    fs::write(tmp.path().join("proj.toml"), scenario)?;
    let project = Project::load(tmp.path().join("proj.toml"))?;
    assert_eq!(
        project.program.to_string(),
        "{ NO(START) | NO(KM) } NC(STOP) COIL(KM)\n"
    );
    let _sim = Simulation::new(&project)?;
    Ok(())
}

#[test]
fn project_load_accepts_mitsubishi_mnemonics_in_ld_files() -> Result<(), Box<dyn std::error::Error>>
{
    let tmp = tempfile::tempdir()?;
    fs::write(tmp.path().join("main.ld"), "LD(X0) OUT(Y0)\n")?;
    let scenario = r#"
name = "Saída FX"
profile = "mitsubishi"
plant = "motor"
seed = 42
program = "main.ld"
duration_ms = 200
scan_ms = 10
step_ms = 5

[wiring]
start = "X0"
stop = "X1"
thermal = "X2"
running = "X3"
permit = "X4"
main = "Y0"

[tags]
START = "X0"
OUT = "Y0"
"#;
    fs::write(tmp.path().join("proj.toml"), scenario)?;
    let project = Project::load(tmp.path().join("proj.toml"))?;
    assert_eq!(project.program.to_string(), "NO(X0) COIL(Y0)\n");
    // The Mitsubishi output address is Y0, not the tag name.
    assert_eq!(project.tags["OUT"], "Y0");
    Ok(())
}

/// Expected reasons why specific bundled lessons do not fit the smaller CLIC profile.
fn expected_clic_incompatibility(lesson_id: &str) -> Option<&'static str> {
    match lesson_id {
        "panel" | "bornes_emergencia" | "traffic" | "tank" | "tank_pid" | "elevator" | "oven" => {
            Some("não cabe")
        }
        "parking" | "filling" => Some("CTUD"),
        _ => None,
    }
}

#[test]
fn every_lesson_round_trips_through_profile_mnemonics_across_all_profiles()
-> Result<(), Box<dyn std::error::Error>> {
    for lesson in LESSONS {
        let base = lesson.project()?;
        for &(id, _) in BUILTINS {
            let target = Profile::builtin(id)?;
            let expected_err = (id == "clic")
                .then(|| expected_clic_incompatibility(lesson.id))
                .flatten();
            let mut converted = match (base.converted(target), expected_err) {
                (Ok(p), None) => p,
                (Ok(_), Some(reason)) => {
                    return Err(format!(
                        "{} -> {id}: expected incompatibility ({reason}), but conversion succeeded",
                        lesson.id
                    )
                    .into());
                }
                (Err(err), Some(reason)) => {
                    let message = err.to_string();
                    assert!(
                        message.contains(reason),
                        "{} -> {id}: expected error mentioning '{reason}', got: {message}",
                        lesson.id
                    );
                    continue;
                }
                (Err(err), None) => return Err(format!("{} -> {id}: {err}", lesson.id).into()),
            };
            let formatted = converted.program.format_for_profile(&converted.profile);
            match converted.profile.syntax {
                Syntax::Iec | Syntax::Siemens | Syntax::Clic => {
                    assert_eq!(
                        formatted,
                        converted.program.to_string(),
                        "{} ({id})",
                        lesson.id
                    );
                }
                Syntax::Slc | Syntax::Mitsubishi => {
                    let mut ops = Vec::new();
                    for rung in &converted.program.rungs {
                        collect_ops(&rung.elements, &mut ops);
                    }
                    for op in ops {
                        let alias = op_mnemonic(&converted.profile, op);
                        assert!(
                            formatted.contains(&format!("{alias}(")),
                            "{} ({id}): missing mnemonic '{alias}' for '{op}' in\n{formatted}",
                            lesson.id
                        );
                    }
                }
            }
            let reparsed = Diagram::parse_for_profile(&formatted, &converted.profile)?;
            assert_eq!(reparsed, converted.program, "{} ({id})", lesson.id);
            assert_eq!(
                reparsed.format_for_profile(&converted.profile),
                formatted,
                "{} ({id})",
                lesson.id
            );
            converted.program = reparsed;
            let report = verify(&converted)?;
            assert!(
                report.passed(),
                "{} ({id}): {:#?}",
                lesson.id,
                report.checks
            );
        }
    }
    Ok(())
}

#[test]
fn every_challenge_solution_grades_three_stars_after_mnemonic_round_trip()
-> Result<(), Box<dyn std::error::Error>> {
    for challenge in CHALLENGES {
        for &(id, _) in BUILTINS {
            let Ok(mut solved) = challenge.solution(id) else {
                assert_eq!(
                    (challenge.id, id),
                    ("semaforo", "clic"),
                    "unexpected incompatible challenge {} on {id}",
                    challenge.id
                );
                continue;
            };
            let formatted = solved.program.format_for_profile(&solved.profile);
            let reparsed = Diagram::parse_for_profile(&formatted, &solved.profile)?;
            assert_eq!(reparsed, solved.program, "{} ({id})", challenge.id);
            solved.program = reparsed;
            let outcome = challenge.grade(&solved, 0)?;
            assert!(outcome.solved(), "{} ({id}): {outcome:#?}", challenge.id);
            assert_eq!(outcome.stars, 3, "{} ({id}): {outcome:#?}", challenge.id);
        }
    }
    Ok(())
}

#[test]
fn standalone_example_ld_programs_round_trip_and_compile() -> Result<(), Box<dyn std::error::Error>>
{
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/programs");
    for (file, profile_id) in [
        ("seal_mitsubishi.ld", "mitsubishi"),
        ("seal_siemens.ld", "siemens"),
    ] {
        let profile = Profile::builtin(profile_id)?;
        let source = fs::read_to_string(root.join(file))?;
        let parsed = Diagram::parse_for_profile(&source, &profile)?;
        let formatted = parsed.format_for_profile(&profile);
        let reparsed = Diagram::parse_for_profile(&formatted, &profile)?;
        assert_eq!(reparsed, parsed, "{file}");
        compile(&reparsed, &profile, &Tags::new())?;
    }
    Ok(())
}
