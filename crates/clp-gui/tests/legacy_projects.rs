//! Phase 1 files must remain readable even when the current writer changes.
//! Keep these fixtures frozen. They were exported by clp-cli convert at 7c29353.
//! The Mitsubishi example predates that release (bf5780c).

use clp_gui::Workbench;
use clp_profiles::Syntax;
use clp_scenario::{Project, verify};
use std::{error::Error, path::Path};

fn check_file(
    path: &Path,
    syntax: Syntax,
    plant: &str,
    checks: usize,
) -> Result<(), Box<dyn Error>> {
    let original = Project::load(path)?;
    assert_eq!(original.profile.syntax, syntax);
    assert_eq!(original.scenario()?.plant, plant);
    Workbench::from_path(path.to_owned())?;

    // Round-trip the legacy Ladder spelling through the text editor format.
    let mut edited = original.clone();
    edited.program = original.program.to_string().parse()?;
    assert_eq!(edited.program, original.program);

    let dir = tempfile::tempdir()?;
    let saved = dir.path().join("projeto salvo.ron");
    edited.save(&saved)?;
    let reopened = Project::load(&saved)?;
    assert_eq!(reopened, original);
    Workbench::from_path(saved)?;
    let report = verify(&reopened)?;
    assert_eq!(report.checks.len(), checks);
    assert!(report.passed(), "{syntax:?}: {:#?}", report.checks);
    Ok(())
}

#[test]
fn phase_one_projects_survive_edit_save_and_reopen() -> Result<(), Box<dyn Error>> {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase1");
    for (file, syntax, plant, checks) in [
        ("tank_pid-iec.ron", Syntax::Iec, "tank", 3),
        ("star_delta-siemens.ron", Syntax::Siemens, "star_delta", 5),
        ("parking-slc.ron", Syntax::Slc, "parking", 6),
        ("gate-clic.ron", Syntax::Clic, "gate", 8),
    ] {
        check_file(&fixtures.join(file), syntax, plant, checks)?;
    }
    let motor = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects/motor_fx.ron");
    check_file(&motor, Syntax::Mitsubishi, "motor", 6)
}

#[test]
fn omitted_active_index_selects_first_scenario() -> Result<(), Box<dyn Error>> {
    let source = include_str!("../../../examples/projects/motor_fx.ron");
    let old = source.replace("active: 0,", "");
    assert_ne!(old, source);
    let project = Project::parse_ron(&old)?;
    assert_eq!(project, Project::parse_ron(source)?);
    Workbench::new(project)?;
    Ok(())
}
