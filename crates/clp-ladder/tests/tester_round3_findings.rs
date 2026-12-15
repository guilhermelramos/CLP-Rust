//! Findings from the CLP-Tester round 3, kept ignored until the owners decide/fix them.
//! Run with `cargo test -p clp-ladder --test tester_round3_findings -- --ignored`.
use clp_core::{Mode, Outcome, Plc, ProcessImage, SnapshotHistory, Value};
use clp_ladder::{Tags, compile};
use clp_profiles::Profile;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

#[test]
#[ignore = "D-9 (dúvida): SnapshotHistory mantém o snapshot do scan 0 da execução anterior após Plc::restart"]
fn snapshot_history_resets_after_restart() -> Result<()> {
    let profile = Profile::builtin("siemens")?;
    let compiled = compile(&"ADD(MW0, 1, MW0)".parse()?, &profile, &Tags::new())?;
    let mut plc = Plc::new(&profile.memory, compiled.program, profile.timing(10))?;
    let mut history = SnapshotHistory::new(5, 4)?;
    plc.set_mode(Mode::Run)?;
    assert!(history.capture(&plc));
    for _ in 0..8 {
        assert_eq!(plc.scan()?, Outcome::Complete);
        history.capture(&plc);
    }
    let word = profile.address("MW0")?;
    assert_eq!(
        history.at_scan(0).and_then(|s| s.read(word).ok()),
        Some(Value::Int(0))
    );
    assert_eq!(plc.memory.read(word)?, Value::Int(8));

    plc.restart(true);
    plc.memory.write(word, Value::Int(100))?;
    plc.set_mode(Mode::Run)?;
    // A new run starts at scan 0 with MW0=100; the old run's scan-0 snapshot is stale.
    assert!(
        history.capture(&plc),
        "D-9 (dúvida): depois de Plc::restart, o primeiro capture em scan 0 deveria registrar a nova execução"
    );
    assert_eq!(
        history.at_scan(0).and_then(|s| s.read(word).ok()),
        Some(Value::Int(100)),
        "D-9 (dúvida): o snapshot do scan 0 deveria ser o da execução atual, não o da anterior"
    );
    Ok(())
}
