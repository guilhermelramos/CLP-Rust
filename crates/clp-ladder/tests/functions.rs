//! Standard functions added in phase 2: conversions, LIMIT, MIN, MAX, SEL,
//! SQRT, EXPT and single-bit access inside words.
use clp_core::{Address, Area, Mode, Outcome, Plc, ProcessImage, Value};
use clp_ladder::{Tags, compile, export_xml};
use clp_profiles::Profile;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

struct Rig {
    profile: Profile,
    plc: Plc,
}

impl Rig {
    fn new(program: &str) -> Result<Self> {
        let profile = Profile::builtin("siemens")?;
        let compiled = compile(&program.parse()?, &profile, &Tags::new())?;
        let mut plc = Plc::new(&profile.memory, compiled.program, profile.timing(10))?;
        plc.set_mode(Mode::Run)?;
        Ok(Self { profile, plc })
    }
    fn read(&self, token: &str) -> Result<Value> {
        Ok(self.plc.memory.read(self.profile.address(token)?)?)
    }
    fn write(&mut self, token: &str, v: Value) -> Result {
        Ok(self.plc.memory.write(self.profile.address(token)?, v)?)
    }
    fn tick(&mut self, inputs: &[bool]) -> Result {
        for (index, &bit) in inputs.iter().enumerate() {
            self.plc
                .memory
                .set_input(Address::new(Area::Input, index), Value::Bool(bit))?;
        }
        assert_eq!(self.plc.scan()?, Outcome::Complete);
        Ok(())
    }
}

/// Runs a one-rung program and checks the destination and `$OVERFLOW`.
fn check(cases: &[(&str, &str, Value, bool)]) -> Result {
    for &(src, dest, want, overflow) in cases {
        let mut rig = Rig::new(src)?;
        rig.tick(&[])?;
        assert_eq!(rig.read(dest)?, want, "{src}");
        assert_eq!(rig.read("$OVERFLOW")?, Value::Bool(overflow), "{src}");
    }
    Ok(())
}

#[test]
fn conversions_round_half_even_and_saturate() -> Result {
    check(&[
        ("CONV(1.5,MW0)", "MW0", Value::Int(2), false),
        ("CONV(2.5,MW0)", "MW0", Value::Int(2), false),
        ("CONV(-2.5,MW0)", "MW0", Value::Int(-2), false),
        ("CONV(300,MR0)", "MR0", Value::Real(300.0), false),
        ("CONV(-7,MD0)", "MD0", Value::DInt(-7), false),
        ("CONV(DINT#70000,MW0)", "MW0", Value::Int(i16::MAX), true),
        ("CONV(DINT#-70000,MW0)", "MW0", Value::Int(i16::MIN), true),
        ("CONV(DINT#5000,MT0)", "MT0", Value::Time(5000), false),
        ("CONV(T#2s,MD0)", "MD0", Value::DInt(2000), false),
        ("CONV(-1,MT0)", "MT0", Value::Time(0), true),
        ("CONV(1.0E10,MD0)", "MD0", Value::DInt(i32::MAX), true),
        ("ROUND(2.5,MW0)", "MW0", Value::Int(2), false),
        ("ROUND(3.5,MW0)", "MW0", Value::Int(4), false),
        ("ROUND(-1.5,MD0)", "MD0", Value::DInt(-2), false),
        ("ROUND(2.6,MR0)", "MR0", Value::Real(3.0), false),
        ("TRUNC(-2.7,MW0)", "MW0", Value::Int(-2), false),
        ("TRUNC(2.7,MD0)", "MD0", Value::DInt(2), false),
        ("TRUNC(-2.7,MR0)", "MR0", Value::Real(-2.0), false),
    ])
}

#[test]
fn limit_min_max_and_select() -> Result {
    check(&[
        ("LIMIT(0,150,100,MW0)", "MW0", Value::Int(100), false),
        ("LIMIT(0,-5,100,MW0)", "MW0", Value::Int(0), false),
        ("LIMIT(0,42,100,MW0)", "MW0", Value::Int(42), false),
        ("LIMIT(0.0,0.5,1.0,MR0)", "MR0", Value::Real(0.5), false),
        ("LIMIT(T#1s,T#5s,T#3s,MT0)", "MT0", Value::Time(3000), false),
        ("MIN(3,-2,7,MW0)", "MW0", Value::Int(-2), false),
        ("MAX(3,-2,7,MW0)", "MW0", Value::Int(7), false),
        ("MAX(T#1s,T#3s,MT0)", "MT0", Value::Time(3000), false),
        ("MIN(1.5,2.5,MR0)", "MR0", Value::Real(1.5), false),
        ("SEL(FALSE,10,20,MW0)", "MW0", Value::Int(10), false),
        ("SEL(TRUE,10,20,MW0)", "MW0", Value::Int(20), false),
        (
            "SEL(TRUE,FALSE,TRUE,M0.1)",
            "M0.1",
            Value::Bool(true),
            false,
        ),
    ])?;
    // Inverted limits pass the value through and cut the power flow (ENO).
    let mut rig = Rig::new("LIMIT(10,5,0,MW0) COIL(Q0.0)\nLIMIT(0,5,10,MW1) COIL(Q0.1)")?;
    rig.tick(&[])?;
    assert_eq!(rig.read("MW0")?, Value::Int(5));
    assert_eq!(rig.read("Q0.0")?, Value::Bool(false));
    assert_eq!(rig.read("Q0.1")?, Value::Bool(true));
    // A live selector follows the input every scan.
    let mut rig = Rig::new("SEL(I0.0,MW0,MW1,MW2)")?;
    rig.write("MW0", Value::Int(-1))?;
    rig.write("MW1", Value::Int(9))?;
    rig.tick(&[true])?;
    assert_eq!(rig.read("MW2")?, Value::Int(9));
    rig.tick(&[false])?;
    assert_eq!(rig.read("MW2")?, Value::Int(-1));
    Ok(())
}

#[test]
fn scale_and_normalize_reject_min_not_below_max() -> Result {
    // Inverted or equal limits clear ENO, zero the destination and compute no invalid value.
    let mut rig = Rig::new(
        "SCALE_X(10,0.5,0,MW0) COIL(Q0.0)\n\
         SCALE_X(5,0.5,5,MW1) COIL(Q0.1)\n\
         SCALE_X(DINT#10,0.5,DINT#0,MD0) COIL(Q0.2)\n\
         SCALE_X(10.0,0.5,5.0,MR0) COIL(Q0.3)\n\
         NORM_X(10,5,0,MR1) COIL(Q0.4)\n\
         SCALE_X(0,0.5,100,MW2) COIL(Q0.5)",
    )?;
    rig.write("MW0", Value::Int(123))?;
    rig.write("MW1", Value::Int(123))?;
    rig.write("MD0", Value::DInt(123))?;
    rig.write("MR0", Value::Real(1.5))?;
    rig.write("MR1", Value::Real(1.5))?;
    rig.tick(&[])?;
    assert_eq!(rig.read("MW0")?, Value::Int(0));
    assert_eq!(rig.read("MW1")?, Value::Int(0));
    assert_eq!(rig.read("MD0")?, Value::DInt(0));
    assert_eq!(rig.read("MR0")?, Value::Real(0.0));
    assert_eq!(rig.read("MR1")?, Value::Real(0.0));
    for bit in 0..5 {
        assert_eq!(
            rig.read(&format!("Q0.{bit}"))?,
            Value::Bool(false),
            "Q0.{bit}"
        );
    }
    assert_eq!(rig.read("Q0.5")?, Value::Bool(true));
    assert_eq!(rig.read("MW2")?, Value::Int(50));
    assert_eq!(rig.read("$DIV0")?, Value::Bool(false));
    assert_eq!(rig.read("$OVERFLOW")?, Value::Bool(false));

    // NORM_X with MIN == MAX also turns ENO off and zeroes OUT, and flags $DIV0.
    let mut rig = Rig::new("NORM_X(5,7,5,MR1) COIL(Q0.4)")?;
    rig.write("MR1", Value::Real(1.5))?;
    rig.tick(&[])?;
    assert_eq!(rig.read("MR1")?, Value::Real(0.0));
    assert_eq!(rig.read("Q0.4")?, Value::Bool(false));
    assert_eq!(rig.read("$DIV0")?, Value::Bool(true));
    assert_eq!(rig.read("$OVERFLOW")?, Value::Bool(false));
    Ok(())
}

#[test]
fn square_root_and_power() -> Result {
    check(&[
        ("SQRT(16.0,MR0)", "MR0", Value::Real(4.0), false),
        (
            "SQRT(2,MR0)",
            "MR0",
            Value::Real(std::f32::consts::SQRT_2),
            false,
        ),
        ("SQRT(-1.0,MR0)", "MR0", Value::Real(0.0), true),
        ("EXPT(2.0,10,MR0)", "MR0", Value::Real(1024.0), false),
        ("EXPT(9,0.5,MR0)", "MR0", Value::Real(3.0), false),
        ("EXPT(2.0,-1,MR0)", "MR0", Value::Real(0.5), false),
        ("EXPT(-8.0,0.5,MR0)", "MR0", Value::Real(0.0), true),
        ("EXPT(10.0,100.0,MR0)", "MR0", Value::Real(f32::MAX), true),
    ])
}

#[test]
fn bits_inside_words() -> Result {
    let mut rig = Rig::new(
        "TEST_BIT(MW0,2) COIL(Q0.0)\n\
         TEST_BIT(MW0,1) COIL(Q0.1)\n\
         SET_BIT(MW1,15)\n\
         NO(I0.0) RESET_BIT(MW2,0)\n\
         NO(I0.1) OUT_BIT(MD0,31)\n\
         TEST_BIT(MD0,MW3) COIL(Q0.2)",
    )?;
    rig.write("MW0", Value::Int(5))?;
    rig.write("MW2", Value::Int(-1))?;
    rig.write("MW3", Value::Int(31))?;
    rig.tick(&[false, true])?;
    assert_eq!(rig.read("Q0.0")?, Value::Bool(true));
    assert_eq!(rig.read("Q0.1")?, Value::Bool(false));
    assert_eq!(rig.read("MW1")?, Value::Int(i16::MIN));
    assert_eq!(rig.read("MW2")?, Value::Int(-1));
    assert_eq!(rig.read("MD0")?, Value::DInt(i32::MIN));
    assert_eq!(rig.read("Q0.2")?, Value::Bool(true));
    rig.tick(&[true, false])?;
    assert_eq!(rig.read("MW2")?, Value::Int(-2));
    assert_eq!(rig.read("MD0")?, Value::DInt(0));
    assert_eq!(rig.read("Q0.2")?, Value::Bool(false));
    Ok(())
}

#[test]
fn variable_bit_index_out_of_range_faults_the_plc() -> Result {
    let mut rig = Rig::new("TEST_BIT(MW0,MW1) COIL(Q0.0)")?;
    rig.write("MW1", Value::Int(16))?;
    let error = rig.plc.scan().err().ok_or("scan should fault")?;
    assert!(error.to_string().contains("Bit 16"), "{error}");
    assert!(rig.plc.fault().is_some());
    assert_eq!(rig.plc.mode(), Mode::Stop);
    Ok(())
}

#[test]
fn malformed_functions_are_rejected() -> Result {
    for program in [
        "CONV(TRUE,MW0)",
        "CONV(1,M0.0)",
        "CONV(1,5)",
        "ROUND(5,MW0)",
        "TRUNC(2.5,MT0)",
        "LIMIT(0,1.0,2,MR0)",
        "LIMIT(0,1,MW0)",
        "MIN(1,MW0)",
        "MAX(1,2,3,4,5,6,7,8,9,MW0)",
        "MAX(1,DINT#2,MW0)",
        "SEL(1,2,3,MW0)",
        "SEL(TRUE,2,3,MR0)",
        "SQRT(T#1s,MR0)",
        "SQRT(4.0,MW0)",
        "EXPT(2.0,MR0)",
        "TEST_BIT(MW0,16)",
        "TEST_BIT(MD0,32)",
        "TEST_BIT(MW0,-1)",
        "TEST_BIT(MR0,1)",
        "TEST_BIT(MW0,1.0)",
        "SET_BIT(5,1)",
        "SET_BIT(I0.0,1)",
    ] {
        assert!(Rig::new(program).is_err(), "{program}");
    }
    let clic = Profile::builtin("clic")?;
    assert!(compile(&"CONV(1,W1)".parse()?, &clic, &Tags::new()).is_err());
    Ok(())
}

#[test]
fn new_functions_are_available_in_every_full_profile() -> Result {
    let ops = [
        "CONV",
        "ROUND",
        "TRUNC",
        "LIMIT",
        "MIN",
        "MAX",
        "SEL",
        "SQRT",
        "EXPT",
        "TEST_BIT",
        "SET_BIT",
        "RESET_BIT",
        "OUT_BIT",
    ];
    for id in ["iec", "siemens", "slc", "mitsubishi"] {
        let profile = Profile::builtin(id)?;
        for op in ops {
            assert!(profile.instructions.contains(op), "{id} {op}");
        }
    }
    Ok(())
}

#[test]
fn cross_reference_marks_bit_writes_and_destinations() -> Result {
    let profile = Profile::builtin("siemens")?;
    let compiled = compile(
        &"TEST_BIT(MW0,1) SET_BIT(MW1,2)\nMIN(MW2,MW3,MW4)".parse()?,
        &profile,
        &Tags::new(),
    )?;
    let writes = |token: &str| -> Result<bool> {
        Ok(!compiled
            .references
            .writers(profile.address(token)?)
            .is_empty())
    };
    assert!(!writes("MW0")?);
    assert!(writes("MW1")?);
    assert!(!writes("MW2")?);
    assert!(writes("MW4")?);
    Ok(())
}

#[test]
fn standard_functions_export_to_plcopen() -> Result {
    let profile = Profile::builtin("iec")?;
    let xml = export_xml(
        &"LIMIT(0,%MW0,100,%MW1)\nSEL(%MX0.0,%MW0,%MW1,%MW2)\nMIN(%MW0,%MW1,%MW3)\nSQRT(%MR0,%MR1)\nEXPT(%MR0,2.0,%MR2)\nTRUNC(%MR0,%MW4)\nROUND(%MR0,%MD0)\nCONV(%MW0,%MD1)"
            .parse()?,
        &profile,
        &Tags::new(),
    )?;
    for name in [
        "LIMIT", "SEL", "MIN", "SQRT", "EXPT", "TRUNC", "ROUND", "CONV",
    ] {
        assert!(xml.contains(&format!(r#"typeName="{name}""#)), "{name}");
    }
    for pin in ["MN", "MX", "G", "IN0", "IN1"] {
        assert!(
            xml.contains(&format!(r#"formalParameter="{pin}""#)),
            "{pin}"
        );
    }
    Ok(())
}

mod properties {
    use super::*;
    use proptest::prelude::*;
    use proptest::test_runner::TestCaseError;

    fn failure(e: Box<dyn Error>) -> TestCaseError {
        TestCaseError::fail(e.to_string())
    }

    proptest! {
        #[test]
        fn round_and_trunc_match_reference(x in -1.0e12_f32..1.0e12_f32) {
            let mut rig = Rig::new("ROUND(MR0,MD0)\nTRUNC(MR0,MD1)\nCONV(MR0,MW0)").map_err(failure)?;
            rig.write("MR0", Value::Real(x)).map_err(failure)?;
            rig.tick(&[]).map_err(failure)?;
            let wide = f64::from(x);
            let round = wide.round_ties_even().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32;
            let trunc = wide.trunc().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32;
            let int = wide.round_ties_even().clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
            prop_assert_eq!(rig.read("MD0").map_err(failure)?, Value::DInt(round));
            prop_assert_eq!(rig.read("MD1").map_err(failure)?, Value::DInt(trunc));
            prop_assert_eq!(rig.read("MW0").map_err(failure)?, Value::Int(int));
            let overflow = wide.round_ties_even() < f64::from(i16::MIN)
                || wide.round_ties_even() > f64::from(i16::MAX);
            prop_assert_eq!(rig.read("$OVERFLOW").map_err(failure)?, Value::Bool(overflow));
        }

        #[test]
        fn bit_set_then_test_round_trips(word in any::<i16>(), n in 0_i16..16) {
            let mut rig = Rig::new("SET_BIT(MW0,MW1)\nTEST_BIT(MW0,MW1) COIL(Q0.0)\nRESET_BIT(MW2,MW1)\nTEST_BIT(MW2,MW1) COIL(Q0.1)").map_err(failure)?;
            for (dest, value) in [("MW0", word), ("MW1", n), ("MW2", word)] {
                rig.write(dest, Value::Int(value)).map_err(failure)?;
            }
            rig.tick(&[]).map_err(failure)?;
            let mask = (1_u16 << n) as i16;
            prop_assert_eq!(rig.read("MW0").map_err(failure)?, Value::Int(word | mask));
            prop_assert_eq!(rig.read("MW2").map_err(failure)?, Value::Int(word & !mask));
            prop_assert_eq!(rig.read("Q0.0").map_err(failure)?, Value::Bool(true));
            prop_assert_eq!(rig.read("Q0.1").map_err(failure)?, Value::Bool(false));
        }
    }
}
