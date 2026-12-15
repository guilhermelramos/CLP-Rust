use clp_core::{
    Address, Area, Context, Instruction, Mode, Operand, Outcome, Plc, ProcessImage, Registry, Value,
};
use clp_ladder::{Diagram, Tags, compile, compile_with};
use clp_profiles::Profile;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;
const START: Address = Address::new(Area::Input, 0);
const STOP: Address = Address::new(Area::Input, 1);
const Q: Address = Address::new(Area::Output, 0);

fn loaded(profile: &str, source: &str) -> Result<Plc> {
    let p = Profile::builtin(profile)?;
    let compiled = compile(&source.parse()?, &p, &Tags::new())?;
    let mut plc = Plc::new(&p.memory, compiled.program, p.timing(10))?;
    plc.set_mode(Mode::Run)?;
    Ok(plc)
}

#[test]
fn seal_in_two_dialects() -> Result {
    for (profile, source) in [
        (
            "siemens",
            include_str!("../../../examples/programs/seal_siemens.ld"),
        ),
        (
            "mitsubishi",
            include_str!("../../../examples/programs/seal_mitsubishi.ld"),
        ),
    ] {
        let mut plc = loaded(profile, source)?;
        for (start, stop, expected) in [
            (true, false, true),
            (false, false, true),
            (false, true, false),
            (true, true, false),
        ] {
            plc.memory.set_input(START, Value::Bool(start))?;
            plc.memory.set_input(STOP, Value::Bool(stop))?;
            assert_eq!(plc.scan()?, Outcome::Complete);
            assert_eq!(plc.memory.field(Q)?, Value::Bool(expected));
        }
        assert_eq!(plc.clock.now_ms, 40);
    }
    Ok(())
}

#[test]
fn duplicate_coil_last_writer_wins() -> Result {
    let p = Profile::builtin("iec")?;
    let d = "COIL(%QX0.0)\nNO(FALSE) COIL(%QX0.0)".parse()?;
    let result = compile(&d, &p, &Tags::new())?;
    assert_eq!(result.warnings.len(), 1);
    let mut plc = Plc::new(&p.memory, result.program, p.timing(10))?;
    plc.step()?;
    assert_eq!(plc.memory.field(Q)?, Value::Bool(false));
    Ok(())
}

#[test]
fn breakpoint_freezes_input_image_and_delays_output_commit() -> Result {
    let mut plc = loaded("siemens", "NO(I0.0) COIL(Q0.0)\nNO(I0.0) COIL(Q0.1)")?;
    plc.breakpoints.insert(1);
    plc.memory.set_input(START, Value::Bool(true))?;
    assert_eq!(plc.scan()?, Outcome::Breakpoint(1));
    assert_eq!(plc.memory.read(Q)?, Value::Bool(true));
    assert_eq!(plc.memory.field(Q)?, Value::Bool(false));
    plc.memory.set_input(START, Value::Bool(false))?;
    assert_eq!(plc.scan()?, Outcome::Idle);
    assert_eq!(plc.clock.scans, 0);
    plc.set_mode(Mode::Run)?;
    assert_eq!(plc.scan()?, Outcome::Complete);
    assert_eq!(plc.memory.field(Q)?, Value::Bool(true));
    assert_eq!(
        plc.memory.field(Address::new(Area::Output, 1))?,
        Value::Bool(true)
    );
    plc.step()?;
    assert_eq!(plc.memory.field(Q)?, Value::Bool(false));
    assert!(plc.paused());
    plc.set_mode(Mode::Program)?;
    assert!(plc.step().is_err());
    Ok(())
}

#[test]
fn edge_contacts_negated_coil_set_and_reset() -> Result {
    let mut plc = loaded(
        "siemens",
        "P(I0.0) COIL(Q0.0)\nN(I0.0) COIL(Q0.1)\nNO(I0.0) NOT_COIL(Q0.2)\nNO(I0.0) SET(Q0.3)\nNO(I0.1) RESET(Q0.3)",
    )?;
    for (i, x) in [false, true, true, false, false].into_iter().enumerate() {
        plc.memory.set_input(START, Value::Bool(x))?;
        plc.memory.set_input(STOP, Value::Bool(i == 4))?;
        plc.scan()?;
        for (index, bit) in [i == 1, i == 3, !x, (1..4).contains(&i)]
            .into_iter()
            .enumerate()
        {
            assert_eq!(
                plc.memory.field(Address::new(Area::Output, index))?,
                Value::Bool(bit)
            );
        }
    }
    Ok(())
}

#[test]
fn every_parallel_path_executes() -> Result {
    let mut plc = loaded(
        "siemens",
        "{ NO(I0.1) | { P(I0.0) | NO(FALSE) } } COIL(Q0.0)",
    )?;
    plc.memory.set_input(START, Value::Bool(true))?;
    plc.memory.set_input(STOP, Value::Bool(true))?;
    plc.scan()?;
    plc.memory.set_input(STOP, Value::Bool(false))?;
    plc.scan()?;
    assert!(!plc.memory.read(Q)?.as_bool()?);
    Ok(())
}

#[test]
fn type_and_profile_errors_are_compile_time() -> Result {
    for invalid in [
        "NO(MW10)",
        "COIL(I0.0)",
        "SET(TRUE)",
        "NC(I0.0, Q0.1)",
        "NO(X0)",
        "DIV(1,1,MW0)",
    ] {
        let id = if invalid.starts_with("DIV") {
            "clic"
        } else {
            "siemens"
        };
        assert!(
            compile(&invalid.parse()?, &Profile::builtin(id)?, &Tags::new()).is_err(),
            "{invalid}"
        );
    }
    let tags = Tags::from([
        ("Run".into(), "I0.0".into()),
        ("Motor".into(), "Q0.0".into()),
    ]);
    let d = "NO(Run) COIL(Motor)".parse::<Diagram>()?;
    assert_eq!(
        compile(&d, &Profile::builtin("siemens")?, &tags)?
            .addresses
            .len(),
        2
    );
    Ok(())
}

#[test]
fn extension_needs_no_runtime_changes() -> Result {
    struct Invert;
    impl Instruction for Invert {
        fn execute(
            &mut self,
            _: &mut Context<'_>,
            power: bool,
        ) -> std::result::Result<bool, clp_core::Error> {
            Ok(!power)
        }
    }
    let mut registry = Registry::standard();
    registry.register("INV", |_, _: &[Operand]| Ok(Box::new(Invert)));
    let mut profile = Profile::builtin("siemens")?;
    profile.instructions.insert("INV".into());
    let d = "NO(FALSE) INV() COIL(Q0.0)".parse()?;
    let c = compile_with(&d, &profile, &Tags::new(), &registry)?;
    let mut plc = Plc::new(&profile.memory, c.program, profile.timing(10))?;
    plc.step()?;
    assert!(plc.memory.field(Q)?.as_bool()?);
    Ok(())
}
