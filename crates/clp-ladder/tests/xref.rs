//! Cross reference: rungs that read or write each address.
use clp_core::{Address, Area, Context, Instruction, Operand, Registry};
use clp_ladder::{Access, Reference, Tags, compile, compile_with};
use clp_profiles::Profile;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const PROGRAM: &str = "\
NO(Start) { NO(Stop) | NO(Q0.0) } COIL(Q0.0)
NO(Q0.0) TON(T0, T#2s)
NO(T0) COIL(Q0.1) // T0 is the timer done bit
MOVE(T0.ET, MT0)
NO(I0.2) SR(M0.0, I0.3)
NO(M0.0) ADD(MW0, 1, MW0)";

fn compiled() -> Result<clp_ladder::Compiled> {
    let p = Profile::builtin("siemens")?;
    let tags = Tags::from([
        ("Start".into(), "I0.0".into()),
        ("Stop".into(), "I0.1".into()),
    ]);
    Ok(compile(&PROGRAM.parse()?, &p, &tags)?)
}

fn at(area: Area, index: usize) -> Address {
    Address::new(area, index)
}

#[test]
fn coils_and_contacts() -> Result {
    let x = compiled()?.references;
    let motor = at(Area::Output, 0);
    assert_eq!(x.writers(motor), [0]);
    assert_eq!(x.readers(motor), [0, 1]);
    assert_eq!(x.readers(at(Area::Input, 0)), [0]);
    assert!(x.writers(at(Area::Input, 0)).is_empty());
    assert_eq!(
        x.get(motor).collect::<Vec<_>>(),
        [
            Reference {
                rung: 0,
                access: Access::Read
            },
            Reference {
                rung: 0,
                access: Access::Write
            },
            Reference {
                rung: 1,
                access: Access::Read
            },
        ]
    );
    Ok(())
}

#[test]
fn timer_fields_share_the_instance() -> Result {
    let x = compiled()?.references;
    for field in [Area::TimerQ, Area::TimerEt, Area::TimerPt, Area::TimerIn] {
        assert_eq!(x.writers(at(field, 0)), [1], "{field:?}");
        assert_eq!(x.readers(at(field, 0)), [2, 3], "{field:?}");
    }
    assert_eq!(x.writers(at(Area::Time, 0)), [3]);
    Ok(())
}

#[test]
fn latches_and_math_write_their_destination() -> Result {
    let x = compiled()?.references;
    assert_eq!(x.writers(at(Area::Marker, 0)), [4]);
    assert_eq!(x.readers(at(Area::Marker, 0)), [5]);
    assert_eq!(x.readers(at(Area::Input, 3)), [4]);
    // ADD(MW0, 1, MW0) reads and writes the same word.
    assert_eq!(x.readers(at(Area::Word, 0)), [5]);
    assert_eq!(x.writers(at(Area::Word, 0)), [5]);
    let rung5: Vec<_> = x.in_rung(5).collect();
    assert_eq!(
        rung5,
        [
            (at(Area::Marker, 0), Access::Read),
            (at(Area::Word, 0), Access::Read),
            (at(Area::Word, 0), Access::Write),
        ]
    );
    Ok(())
}

#[test]
fn function_block_rungs_point_to_the_definition() -> Result {
    let p = Profile::builtin("siemens")?;
    let source = "\
USE(Pump1, Seal, I0.0, Q0.0)
USE(Pump2, Seal, I0.1, Q0.1)
FB(Seal, Run, Out)
{ NO(Run) | NO(Out) } COIL(Out)
END()";
    let x = compile(&source.parse()?, &p, &Tags::new())?.references;
    assert_eq!(x.writers(at(Area::Output, 0)), [3]);
    assert_eq!(x.writers(at(Area::Output, 1)), [3]);
    assert_eq!(x.readers(at(Area::Input, 1)), [3]);
    Ok(())
}

#[test]
fn writes_reported_without_matching_operand_are_recorded() -> Result {
    struct Implicit;
    impl Instruction for Implicit {
        fn execute(
            &mut self,
            _: &mut Context<'_>,
            power: bool,
        ) -> std::result::Result<bool, clp_core::Error> {
            Ok(power)
        }
        fn writes(&self) -> Vec<Address> {
            vec![at(Area::Output, 3)]
        }
    }
    let mut registry = Registry::standard();
    registry.register("PROBE", |_, _: &[Operand]| Ok(Box::new(Implicit)));
    let mut profile = Profile::builtin("siemens")?;
    profile.instructions.insert("PROBE".into());
    let d = "PROBE(I0.0) COIL(Q0.4)".parse()?;
    let x = compile_with(&d, &profile, &Tags::new(), &registry)?.references;
    assert_eq!(x.readers(at(Area::Input, 0)), [0]);
    assert_eq!(x.writers(at(Area::Output, 3)), [0]);
    assert!(x.readers(at(Area::Output, 3)).is_empty());
    assert_eq!(x.writers(at(Area::Output, 4)), [0]);
    Ok(())
}

#[test]
fn custom_instructions_default_to_reads() -> Result {
    struct Probe;
    impl Instruction for Probe {
        fn execute(
            &mut self,
            _: &mut Context<'_>,
            power: bool,
        ) -> std::result::Result<bool, clp_core::Error> {
            Ok(power)
        }
    }
    let mut registry = Registry::standard();
    registry.register("PROBE", |_, _: &[Operand]| Ok(Box::new(Probe)));
    let mut profile = Profile::builtin("siemens")?;
    profile.instructions.insert("PROBE".into());
    let d = "PROBE(Q0.3) COIL(Q0.4)".parse()?;
    let x = compile_with(&d, &profile, &Tags::new(), &registry)?.references;
    assert_eq!(x.readers(at(Area::Output, 3)), [0]);
    assert!(x.writers(at(Area::Output, 3)).is_empty());
    assert_eq!(x.writers(at(Area::Output, 4)), [0]);
    Ok(())
}
