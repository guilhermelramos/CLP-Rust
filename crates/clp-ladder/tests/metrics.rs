//! Program metrics for lesson stars.
use clp_ladder::{ProgramMetrics, Tags, compile, program_metrics};
use clp_profiles::Profile;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn measure(source: &str, tags: &Tags) -> Result<ProgramMetrics> {
    let profile = Profile::builtin("siemens")?;
    let diagram = source.parse()?;
    let metrics = program_metrics(&diagram, &profile, tags)?;
    let compiled = compile(&diagram, &profile, tags)?;
    assert_eq!(metrics, compiled.metrics);
    assert_eq!(
        metrics.instructions,
        metrics.contacts + metrics.coils + metrics.blocks
    );
    assert!(metrics.code_rungs <= metrics.rungs);
    Ok(metrics)
}

#[test]
fn empty_program_has_zero_metrics() -> Result {
    let metrics = measure("", &Tags::new())?;
    assert_eq!(metrics, ProgramMetrics::default());
    assert!(!metrics.has_duplicate_coils());
    Ok(())
}

#[test]
fn counts_rungs_contacts_coils_and_blocks() -> Result {
    let metrics = measure(
        "NO(I0.0) TON(T0, T#2s)\nNO(T0) COIL(Q0.0)\nP(I0.1) SET(Q0.1)",
        &Tags::new(),
    )?;
    assert_eq!(
        metrics,
        ProgramMetrics {
            rungs: 3,
            code_rungs: 3,
            instructions: 6,
            contacts: 3,
            coils: 2,
            blocks: 1,
            parallel_branches: 0,
            max_branch_depth: 0,
            duplicate_coils: 0,
        }
    );
    Ok(())
}

#[test]
fn comment_only_rungs_count_but_not_as_code() -> Result {
    let metrics = measure(
        "// Só comentário\nNO(I0.0) COIL(Q0.0)\n// outro",
        &Tags::new(),
    )?;
    assert_eq!(metrics.rungs, 3);
    assert_eq!(metrics.code_rungs, 1);
    assert_eq!(metrics.instructions, 2);
    Ok(())
}

#[test]
fn counts_nested_parallel_branches() -> Result {
    let metrics = measure(
        "{ NO(I0.0) | { NO(M0.0) | NO(M0.1) } } NO(I0.1) COIL(Q0.0)",
        &Tags::new(),
    )?;
    assert_eq!(metrics.rungs, 1);
    assert_eq!(metrics.code_rungs, 1);
    assert_eq!(metrics.instructions, 5);
    assert_eq!(metrics.contacts, 4);
    assert_eq!(metrics.coils, 1);
    assert_eq!(metrics.blocks, 0);
    assert_eq!(metrics.parallel_branches, 2);
    assert_eq!(metrics.max_branch_depth, 2);
    assert_eq!(metrics.duplicate_coils, 0);
    Ok(())
}

#[test]
fn duplicate_coils_resolve_tags_and_aliases() -> Result {
    let tags = Tags::from([("Motor".into(), "Q0.0".into())]);
    let profile = Profile::builtin("siemens")?;
    let source = "\
COIL(Motor)
NO(I0.0) NOT_COIL(Q0.0)
NO(I0.1) COIL(Motor)
NO(I0.2) SET(Q0.0)
COIL(Q0.1)
NO(I0.3) NOT_COIL(Q0.1)";
    let diagram = source.parse()?;
    let compiled = compile(&diagram, &profile, &tags)?;
    let metrics = program_metrics(&diagram, &profile, &tags)?;
    assert_eq!(metrics.duplicate_coils, 3);
    assert!(metrics.has_duplicate_coils());
    assert_eq!(metrics.duplicate_coils, compiled.warnings.len());
    assert_eq!(metrics.coils, 6);
    Ok(())
}

#[test]
fn duplicate_coils_inside_parallel_branches_are_counted() -> Result {
    let metrics = measure("{ COIL(Q0.0) | NO(I0.0) COIL(Q0.0) }", &Tags::new())?;
    assert_eq!(metrics.duplicate_coils, 1);
    assert_eq!(metrics.contacts, 1);
    assert_eq!(metrics.coils, 2);
    Ok(())
}

#[test]
fn invalid_programs_return_compile_error() {
    let profile = match Profile::builtin("siemens") {
        Ok(profile) => profile,
        Err(error) => panic!("missing builtin profile: {error}"),
    };
    for source in [
        "NO(Unknown) COIL(Q0.0)",
        "NO(I0.0) COIL(Q0.9)",
        "ADD(MW0, 1)",
    ] {
        let Ok(diagram) = source.parse() else {
            continue;
        };
        assert!(
            program_metrics(&diagram, &profile, &Tags::new()).is_err(),
            "{source}"
        );
    }
}
