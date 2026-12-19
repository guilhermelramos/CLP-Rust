//! SLC timer status bits in Ladder: `/EN` and `/DN` map to stored status
//! words, while `/TT` is synthesized as `IN && !Q` (and its negation).

use clp_core::{Address, Area, Mode, Outcome, Plc, ProcessImage, Value};
use clp_ladder::Tags;
use clp_profiles::Profile;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn compile(
    profile: &str,
    source: &str,
) -> std::result::Result<clp_ladder::Compiled, clp_ladder::Error> {
    let profile =
        Profile::builtin(profile).map_err(|error| clp_ladder::Error::Invalid(error.to_string()))?;
    let diagram = source.parse()?;
    clp_ladder::compile(&diagram, &profile, &Tags::new())
}

fn output(plc: &Plc, index: usize) -> Result<Value> {
    Ok(plc.memory.read(Address::new(Area::Output, index))?)
}

const TIMING_RUNGS: &str = "\
NO(I:0/0) TON(T4:0, T#30ms)
NO(T4:0/TT) COIL(O:0/0)
NC(T4:0/TT) COIL(O:0/1)
NO(T4:0/EN) COIL(O:0/2)
NO(T4:0/DN) COIL(O:0/3)
";

#[test]
fn slc_tt_en_and_dn_bits_read_correctly() -> Result {
    let profile = Profile::builtin("slc")?;
    let compiled = compile("slc", TIMING_RUNGS)?;
    assert!(
        compiled
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.severity != clp_ladder::Severity::Error),
        "{:?}",
        compiled.diagnostics
    );
    let mut plc = Plc::new(&profile.memory, compiled.program, profile.timing(10))?;
    plc.set_mode(Mode::Run)?;
    plc.memory
        .set_input(Address::new(Area::Input, 0), Value::Bool(true))?;
    for scan in 0..4 {
        assert_eq!(plc.scan()?, Outcome::Complete, "scan {scan}");
        let done = scan == 3;
        // TT is true while timing (IN && !Q), false when done.
        assert_eq!(output(&plc, 0)?, Value::Bool(!done), "TT scan {scan}");
        assert_eq!(output(&plc, 1)?, Value::Bool(done), "NC(TT) scan {scan}");
        assert_eq!(output(&plc, 2)?, Value::Bool(true), "EN scan {scan}");
        assert_eq!(output(&plc, 3)?, Value::Bool(done), "DN scan {scan}");
    }
    plc.memory
        .set_input(Address::new(Area::Input, 0), Value::Bool(false))?;
    assert_eq!(plc.scan()?, Outcome::Complete);
    assert_eq!(output(&plc, 0)?, Value::Bool(false), "TT sem IN");
    assert_eq!(output(&plc, 1)?, Value::Bool(true), "NC(TT) sem IN");
    assert_eq!(output(&plc, 2)?, Value::Bool(false), "EN sem IN");
    assert_eq!(output(&plc, 3)?, Value::Bool(false), "DN sem IN");
    Ok(())
}

#[test]
fn slc_tt_is_rejected_outside_contacts_with_a_clear_message() -> Result {
    for source in [
        "NO(I:0/0) COIL(T4:0/TT)",
        "NO(I:0/0) P(T4:0/TT)",
        "NO(I:0/0) SET(T4:0/TT)",
        "NO(I:0/0) TON(T4:0/TT, T#10ms)",
    ] {
        let error = match compile("slc", source) {
            Ok(_) => return Err(format!("compilou, mas devia falhar: {source}").into()),
            Err(error) => error.to_string(),
        };
        assert!(error.contains("calculado"), "{source}: {error}");
    }
    Ok(())
}

#[test]
fn slc_timer_bits_are_not_accepted_in_other_syntaxes() -> Result {
    for source in [
        "NO(I0.0) TON(T0, T#30ms)\nNO(T0/TT) COIL(Q0.0)",
        "NO(I:0/0) TON(T4:0, T#30ms)\nNO(T4:0/TT) COIL(O:0/0)",
    ] {
        assert!(compile("siemens", source).is_err(), "{source}");
    }
    Ok(())
}
