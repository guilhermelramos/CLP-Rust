use clp_scenario::{Project, Simulation};
use std::fs;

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
