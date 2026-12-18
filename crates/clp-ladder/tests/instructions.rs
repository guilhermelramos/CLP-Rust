use clp_core::{
    Address, Area, DataType, Error as RuntimeError, Mode, Outcome, Plc, ProcessImage, Value,
};
use clp_ladder::{Diagram, Tags, UdtDef, UdtDefs, compile, compile_with_udts};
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

#[test]
fn timer_diagrams_in_ms() -> Result {
    // time   00 10 20 30 40 50 60 70 80
    // input   0  1  1  1  1  0  0  0  1
    let input = [0, 1, 1, 1, 1, 0, 0, 0, 1];
    for (op, q, et) in [
        (
            "TON",
            [0, 0, 0, 1, 1, 0, 0, 0, 0],
            [0, 0, 10, 20, 20, 0, 0, 0, 0],
        ),
        (
            "TOF",
            [0, 1, 1, 1, 1, 1, 1, 0, 1],
            [0, 0, 0, 0, 0, 0, 10, 20, 0],
        ),
        (
            "TP",
            [0, 1, 1, 0, 0, 0, 0, 0, 1],
            [0, 0, 10, 20, 20, 0, 0, 0, 0],
        ),
        (
            "RTO",
            [0, 0, 0, 1, 1, 1, 1, 1, 1],
            [0, 0, 10, 20, 20, 20, 20, 20, 20],
        ),
        (
            "TONR",
            [0, 0, 0, 1, 1, 1, 1, 1, 1],
            [0, 0, 10, 20, 20, 20, 20, 20, 20],
        ),
    ] {
        let mut rig = Rig::new(&format!("NO(I0.0) {op}(T0,T#20ms) COIL(Q0.0)"))?;
        for i in 0..input.len() {
            rig.tick(&[input[i] == 1])?;
            assert_eq!(rig.read("T0.IN")?, Value::Bool(input[i] == 1));
            assert_eq!(rig.read("T0.PT")?, Value::Time(20));
            assert_eq!(rig.read("T0.ET")?, Value::Time(et[i]), "{op} at scan {i}");
            assert_eq!(
                rig.read("T0.Q")?,
                Value::Bool(q[i] == 1),
                "{op} at scan {i}"
            );
            assert_eq!(rig.read("Q0.0")?, rig.read("T0")?);
        }
    }
    Ok(())
}

#[test]
fn timer_reset_dynamic_pt_and_resolution() -> Result {
    let mut rig = Rig::new("NO(I0.0) TON(T0,MT0,I0.1)")?;
    rig.write("MT0", Value::Time(50))?;
    for _ in 0..3 {
        rig.tick(&[true, false])?;
    }
    assert_eq!(rig.read("T0.ET")?, Value::Time(20));
    rig.tick(&[true, true])?;
    assert_eq!(rig.read("T0.ET")?, Value::Time(0));
    rig.tick(&[true, false])?;
    rig.tick(&[true, false])?;
    rig.write("MT0", Value::Time(15))?;
    rig.tick(&[true, false])?;
    assert_eq!(rig.read("T0")?, Value::Bool(true));
    rig.write("MT0", Value::Time(40))?;
    rig.tick(&[true, false])?;
    assert_eq!(rig.read("T0")?, Value::Bool(false));
    assert_eq!(rig.read("T0.ET")?, Value::Time(30));
    let mut slow = Rig::new("TON(T0,T#10ms)")?;
    slow.plc.timing.resolution_ms = 30;
    for expected in [false, false, false, true] {
        slow.tick(&[])?;
        assert_eq!(slow.read("T0")?, Value::Bool(expected));
    }
    Ok(())
}

#[test]
fn retentive_timer_holds_only_enabled_intervals() -> Result {
    let mut rig = Rig::new("NO(I0.0) RTO(T0,T#30ms,I0.1)")?;
    for (input, reset, et) in [
        (1, 0, 0),
        (1, 0, 10),
        (0, 0, 20),
        (0, 0, 20),
        (1, 0, 20),
        (1, 0, 30),
        (1, 1, 0),
    ] {
        rig.tick(&[input == 1, reset == 1])?;
        assert_eq!(rig.read("T0.ET")?, Value::Time(et));
    }
    Ok(())
}

#[test]
fn pulse_ignores_retrigger_and_tof_cancels_off_delay() -> Result {
    let mut rig = Rig::new("NO(I0.0) TP(T0,T#30ms)\nNO(I0.0) TOF(T1,T#30ms)")?;
    for (bit, tp, tof) in [
        (1, 1, 1),
        (0, 1, 1),
        (1, 1, 1),
        (0, 0, 1),
        (0, 0, 1),
        (0, 0, 1),
        (0, 0, 0),
    ] {
        rig.tick(&[bit == 1])?;
        assert_eq!(rig.read("T0")?, Value::Bool(tp == 1));
        assert_eq!(rig.read("T1")?, Value::Bool(tof == 1));
    }
    Ok(())
}

#[test]
fn counter_diagrams_and_latches() -> Result {
    let mut rig = Rig::new(
        "NO(I0.0) CTU(C0,2,I0.2)\nNO(I0.0) CTD(C1,2,I0.3)\nNO(I0.0) CTUD(C2,2,I0.1,I0.2,I0.3)\nNO(I0.0) SR(M0.0,I0.1)\nNO(I0.0) RS(M0.1,I0.1)",
    )?;
    // UP DOWN RESET LOAD | up/down/both CV | SR RS
    for (input, values, sr, rs) in [
        ([0, 0, 0, 1], [0, 2, 2], 0, 0),
        ([1, 0, 0, 0], [1, 1, 3], 1, 1),
        ([1, 0, 0, 0], [1, 1, 3], 1, 1),
        ([0, 1, 0, 0], [1, 1, 2], 0, 0),
        ([0, 0, 0, 0], [1, 1, 2], 0, 0),
        ([1, 1, 0, 0], [2, 0, 2], 1, 0),
        ([1, 1, 1, 1], [0, 2, 0], 1, 0),
    ] {
        rig.tick(&input.map(|b| b == 1))?;
        for (i, cv) in values.into_iter().enumerate() {
            assert_eq!(rig.read(&format!("C{i}.CV"))?, Value::Int(cv));
        }
        assert_eq!(rig.read("C0")?, Value::Bool(values[0] >= 2));
        assert_eq!(rig.read("C1")?, Value::Bool(values[1] <= 0));
        assert_eq!(rig.read("C2.QU")?, Value::Bool(values[2] >= 2));
        assert_eq!(rig.read("C2.QD")?, Value::Bool(values[2] <= 0));
        assert_eq!(rig.read("M0.0")?, Value::Bool(sr == 1));
        assert_eq!(rig.read("M0.1")?, Value::Bool(rs == 1));
    }
    Ok(())
}

#[test]
fn counter_overflow_and_underflow() -> Result {
    for (op, extreme) in [("CTU", i16::MAX), ("CTD", i16::MIN)] {
        let mut rig = Rig::new(&format!("NO(I0.0) {op}(C0,3)"))?;
        rig.write("C0.CV", Value::Int(extreme))?;
        rig.tick(&[true])?;
        assert_eq!(rig.read("$OVERFLOW")?, Value::Bool(true));
        assert_eq!(rig.read("C0.CV")?, Value::Int(extreme));
        rig.tick(&[true])?;
        assert_eq!(rig.read("$OVERFLOW")?, Value::Bool(false));
    }
    Ok(())
}

#[test]
fn all_comparisons() -> Result {
    for (op, bits) in [
        ("EQ", [0, 1, 0]),
        ("NE", [1, 0, 1]),
        ("GT", [0, 0, 1]),
        ("GE", [0, 1, 1]),
        ("LT", [1, 0, 0]),
        ("LE", [1, 1, 0]),
    ] {
        let mut rig = Rig::new(&format!("{op}(MW0,1) COIL(Q0.0)"))?;
        for (n, expected) in bits.iter().enumerate() {
            rig.write("MW0", Value::Int(n as i16))?;
            rig.tick(&[])?;
            assert_eq!(rig.read("Q0.0")?, Value::Bool(*expected == 1), "{op}");
        }
    }
    Ok(())
}

#[test]
fn integer_and_word_operations() -> Result {
    for (src, want) in [
        ("ADD(2,3,MW0)", 5),
        ("SUB(3,5,MW0)", -2),
        ("MUL(-3,2,MW0)", -6),
        ("DIV(-5,2,MW0)", -2),
        ("MOD(-5,2,MW0)", -1),
        ("NEG(-2,MW0)", 2),
        ("ABS(-3,MW0)", 3),
        ("MOVE(3,MW0)", 3),
        ("AND(3,6,MW0)", 2),
        ("OR(3,6,MW0)", 7),
        ("XOR(3,6,MW0)", 5),
        ("NOT(0,MW0)", -1),
        ("SHL(1,15,MW0)", i16::MIN),
        ("SHR(-1,1,MW0)", i16::MAX),
        ("SHL(1,16,MW0)", 0),
        ("SHR(-1,17,MW0)", 0),
        ("ROL(-32768,1,MW0)", 1),
        ("ROR(1,17,MW0)", i16::MIN),
        ("ROR(123,0,MW0)", 123),
    ] {
        let mut rig = Rig::new(src)?;
        rig.tick(&[])?;
        assert_eq!(rig.read("MW0")?, Value::Int(want), "{src}");
        assert_eq!(rig.read("$OVERFLOW")?, Value::Bool(false));
    }
    Ok(())
}

#[test]
fn real_dint_time_bool_and_disabled_move() -> Result {
    let mut rig = Rig::new(
        "MOVE(T#2s,MT0)\nMOVE(TRUE,M0.0)\nMUL(1.5,2.0,MR0)\nSHR(DINT#-1,1,MD0)\nNO(FALSE) MOVE(0.0,MR0)\nEQ(MT0,T#2000ms) GT(MR0,2.0) COIL(Q0.0)",
    )?;
    rig.tick(&[])?;
    assert_eq!(rig.read("MT0")?, Value::Time(2000));
    assert_eq!(rig.read("MR0")?, Value::Real(3.0));
    assert_eq!(rig.read("MD0")?, Value::DInt(i32::MAX));
    assert_eq!(rig.read("Q0.0")?, Value::Bool(true));
    assert_eq!(rig.read("M0.0")?, Value::Bool(true));
    Ok(())
}

#[test]
fn arithmetic_faults_do_not_abort_scan() -> Result {
    let mut rig = Rig::new(
        "ADD(32767,1,MW0)\nSUB(DINT#-2147483648,DINT#1,MD0)\nDIV(-32768,-1,MW1)\nDIV(9,0,MW2)\nMOD(1,0,MW3)\nDIV(4.0,0.0,MR0)\nNEG(-32768,MW4)\nABS(DINT#-2147483648,MD1)\nNO($DIV0) NO($OVERFLOW) COIL(Q0.0)",
    )?;
    rig.tick(&[])?;
    assert_eq!(rig.read("Q0.0")?, Value::Bool(true));
    for s in ["MW0", "MW1", "MW4"] {
        assert_eq!(rig.read(s)?, Value::Int(i16::MAX));
    }
    for s in ["MW2", "MW3"] {
        assert_eq!(rig.read(s)?, Value::Int(0));
    }
    assert_eq!(rig.read("MR0")?, Value::Real(0.0));
    assert_eq!(rig.read("MD0")?, Value::DInt(i32::MIN));
    assert_eq!(rig.read("MD1")?, Value::DInt(i32::MAX));
    Ok(())
}

#[test]
fn system_bits_follow_virtual_time_and_restart() -> Result {
    let mut rig = Rig::new("NO($FIRST) NO($ON) NC($OFF) COIL(Q0.0)")?;
    for scan in 0..=100 {
        rig.tick(&[])?;
        assert_eq!(rig.read("Q0.0")?, Value::Bool(scan == 0));
        for (bit, period) in [("$CLK10", 10), ("$CLK2", 50), ("$CLK1", 100)] {
            assert_eq!(rig.read(bit)?, Value::Bool(scan % period < period / 2));
        }
    }
    rig.plc.set_mode(Mode::Stop)?;
    rig.plc.set_mode(Mode::Run)?;
    rig.tick(&[])?;
    assert_eq!(rig.read("$FIRST")?, Value::Bool(true));
    Ok(())
}

#[test]
fn stop_keeps_forced_output_in_the_field_and_release_clears_it() -> Result {
    let mut rig = Rig::new("NO(I0.0) COIL(Q0.0)\nNO(I0.0) COIL(Q0.1)")?;
    let forced = rig.profile.address("Q0.0")?;
    let other = rig.profile.address("Q0.1")?;
    rig.tick(&[true])?;
    assert_eq!(rig.plc.memory.field(forced)?, Value::Bool(true));
    assert_eq!(rig.plc.memory.field(other)?, Value::Bool(true));

    rig.plc.memory.force(forced, Some(Value::Bool(true)))?;
    rig.plc.set_mode(Mode::Stop)?;
    assert_eq!(rig.plc.memory.field(forced)?, Value::Bool(true));
    assert_eq!(rig.plc.memory.field(other)?, Value::Bool(false));
    assert_eq!(rig.read("Q0.1")?, Value::Bool(true));

    rig.plc.memory.force(forced, None)?;
    assert_eq!(rig.plc.memory.field(forced)?, Value::Bool(false));

    rig.plc.memory.force(forced, Some(Value::Bool(true)))?;
    assert_eq!(rig.plc.memory.field(forced)?, Value::Bool(true));

    rig.plc.set_mode(Mode::Run)?;
    rig.tick(&[false])?;
    assert_eq!(rig.plc.memory.field(forced)?, Value::Bool(true));
    assert_eq!(rig.plc.memory.field(other)?, Value::Bool(false));
    rig.plc.memory.force(forced, None)?;
    rig.tick(&[false])?;
    assert_eq!(rig.plc.memory.field(forced)?, Value::Bool(false));
    Ok(())
}

#[test]
fn stop_run_preserves_forces_and_power_loss_keeps_only_retained_cells() -> Result {
    let mut rig = Rig::new("NO(I0.0) COIL(Q0.0)\nNO(Q0.0) COIL(Q0.1)\nRTO(T0,T#1s)")?;
    let q = rig.profile.address("Q0.0")?;
    let i = rig.profile.address("I0.0")?;
    rig.plc.memory.force(i, Some(Value::Bool(true)))?;
    rig.plc.memory.force(q, Some(Value::Bool(false)))?;
    rig.tick(&[false])?;
    assert_eq!(rig.read("I0.0")?, Value::Bool(true));
    assert_eq!(rig.plc.memory.field(q)?, Value::Bool(false));
    // The output force applies after the IR: NO(Q0.0) still sees the logic
    // image written by the first rung, while the field of Q0.0 is forced off.
    assert_eq!(rig.plc.memory.image(q)?, Value::Bool(true));
    assert_eq!(rig.read("Q0.1")?, Value::Bool(true));
    assert_eq!(
        rig.plc.memory.field(rig.profile.address("Q0.1")?)?,
        Value::Bool(true)
    );
    rig.plc.set_mode(Mode::Stop)?;
    rig.plc.set_mode(Mode::Run)?;
    rig.tick(&[false])?;
    assert_eq!(rig.read("Q0.0")?, Value::Bool(false));
    rig.plc.memory.force(q, None)?;
    rig.tick(&[false])?;
    assert_eq!(rig.plc.memory.field(q)?, Value::Bool(true));
    rig.write("MW0", Value::Int(12))?;
    rig.write("MW1", Value::Int(34))?;
    for name in ["MW0", "T0"] {
        rig.plc.memory.retain(rig.profile.address(name)?, true)?;
    }
    rig.plc.restart(false);
    assert_eq!(rig.read("MW0")?, Value::Int(12));
    assert_eq!(rig.read("MW1")?, Value::Int(0));
    assert_eq!(rig.plc.memory.field(q)?, Value::Bool(false));
    rig.plc.set_mode(Mode::Run)?;
    rig.tick(&[false])?;
    assert_eq!(rig.read("T0.ET")?, Value::Time(20));
    rig.plc.restart(true);
    assert_eq!(rig.read("MW0")?, Value::Int(0));
    assert_eq!(rig.plc.memory.forced(i), None);
    Ok(())
}

#[test]
fn jump_call_return_and_fb_state() -> Result {
    let mut rig = Rig::new(
        "JMP(next)\nCOIL(Q0.7)\nLABEL(next)\nCALL(run)\nUSE(left,edge,I0.0,Q0.0)\nUSE(right,edge,I0.1,Q0.1)\nSUBROUTINE(run)\nADD(MW0,1,MW0)\nRET()\nCOIL(Q0.7)\nEND()\nFB(edge,input,output)\nP(input) COIL(output)\nEND()",
    )?;
    for (n, input) in [[true, false], [true, true], [true, true]]
        .iter()
        .enumerate()
    {
        rig.tick(input)?;
        assert_eq!(rig.read("MW0")?, Value::Int(n as i16 + 1));
        assert_eq!(rig.read("Q0.7")?, Value::Bool(false));
        assert_eq!(rig.read("Q0.0")?, Value::Bool(n == 0));
        assert_eq!(rig.read("Q0.1")?, Value::Bool(n == 1));
    }
    Ok(())
}

#[test]
fn fb_rejects_literal_pin_names_but_accepts_literal_actuals() -> Result {
    for pin in ["TRUE", "FALSE"] {
        let program = format!("USE(U,F,{pin})\nFB(F,{pin})\nNO({pin}) COIL(Q0.0)\nEND()");
        let error = Rig::new(&program)
            .err()
            .ok_or_else(|| format!("literal pin name {pin} must be rejected"))?;
        assert!(
            error.to_string().contains("nome reservado"),
            "{pin}: {error}"
        );
    }
    let mut rig =
        Rig::new("USE(U,F,TRUE)\nFB(F,In)\nNO(In) COIL(Q0.0)\nNO(TRUE) COIL(Q0.1)\nEND()")?;
    rig.tick(&[])?;
    assert_eq!(rig.read("Q0.0")?, Value::Bool(true));
    assert_eq!(rig.read("Q0.1")?, Value::Bool(true));
    Ok(())
}

#[test]
fn fb_pin_substitutes_array_element_access() -> Result {
    let profile = Profile::builtin("siemens")?;
    let tags: Tags = [
        ("Data".into(), "ARRAY[0..3] OF INT AT MW0".into()),
        ("ArrExtra".into(), "MW3".into()),
        ("Out".into(), "Q0.0".into()),
    ]
    .into();
    let compiled = compile(
        &"USE(U,F,Data,Out)\nFB(F,Arr,Out)\nMOVE(7,Arr[2])\nMOVE(3,ArrExtra)\nEQ(Arr[2],7) COIL(Out)\nEND()"
            .parse()?,
        &profile,
        &tags,
    )?;
    let mut plc = Plc::new(&profile.memory, compiled.program, profile.timing(10))?;
    plc.set_mode(Mode::Run)?;
    assert_eq!(plc.scan()?, Outcome::Complete);
    assert_eq!(plc.memory.read(profile.address("MW2")?)?, Value::Int(7));
    assert_eq!(plc.memory.read(profile.address("MW3")?)?, Value::Int(3));
    assert_eq!(
        plc.memory.read(profile.address("Q0.0")?)?,
        Value::Bool(true)
    );
    Ok(())
}

#[test]
fn ret_in_main_is_rejected() -> Result {
    for program in ["RET()", "NO(I0.0) RET()\nNO(TRUE) COIL(Q0.0)"] {
        let error = Rig::new(program)
            .err()
            .ok_or_else(|| format!("RET in main must be rejected: {program}"))?;
        assert!(
            error
                .to_string()
                .contains("RET só pode ser usado dentro de FB ou SUBROUTINE"),
            "{program}: {error}"
        );
    }
    Ok(())
}

#[test]
fn fb_pin_substitutes_variable_array_index() -> Result {
    let profile = Profile::builtin("siemens")?;
    let tags: Tags = [
        ("Data".into(), "ARRAY[0..3] OF INT AT MW0".into()),
        ("Idx".into(), "MW4".into()),
        ("Out".into(), "Q0.0".into()),
    ]
    .into();
    let run = |source: &str, expected_word: Address| -> Result<Plc> {
        let compiled = compile(&source.parse()?, &profile, &tags)?;
        let mut plc = Plc::new(&profile.memory, compiled.program, profile.timing(10))?;
        plc.set_mode(Mode::Run)?;
        assert_eq!(plc.scan()?, Outcome::Complete);
        assert_eq!(plc.memory.read(expected_word)?, Value::Int(7));
        assert_eq!(plc.memory.read(profile.address("MW4")?)?, Value::Int(2));
        assert_eq!(
            plc.memory.read(profile.address("Q0.0")?)?,
            Value::Bool(true)
        );
        Ok(plc)
    };
    // Both the array and the index are pins of the FB.
    run(
        "USE(U,F,Data,Idx,Out)\nFB(F,Arr,Index,Out)\nMOVE(2,Index)\nMOVE(7,Arr[Index])\nEQ(Arr[Index],7) COIL(Out)\nEND()",
        profile.address("MW2")?,
    )?;
    // Only the index is a pin; the array is a project tag.
    run(
        "USE(U,F,Idx,Out)\nFB(F,Index,Out)\nMOVE(2,Index)\nMOVE(7,Data[Index])\nEQ(Data[Index],7) COIL(Out)\nEND()",
        profile.address("MW2")?,
    )?;

    // An actual argument with brackets is not re-scanned for pins: Target
    // receives Data[I] and must not have its I replaced by the other pin.
    let compiled = compile(
        &"USE(U,F,Data[I],J)\nFB(F,Target,I)\nMOVE(7,Target)\nEND()".parse()?,
        &profile,
        &Tags::from([
            ("Data".into(), "ARRAY[0..3] OF INT AT MW0".into()),
            ("I".into(), "MW4".into()),
            ("J".into(), "MW5".into()),
        ]),
    )?;
    let mut plc = Plc::new(&profile.memory, compiled.program, profile.timing(10))?;
    plc.memory.write(profile.address("MW4")?, Value::Int(2))?;
    plc.memory.write(profile.address("MW5")?, Value::Int(1))?;
    plc.set_mode(Mode::Run)?;
    assert_eq!(plc.scan()?, Outcome::Complete);
    assert_eq!(plc.memory.read(profile.address("MW2")?)?, Value::Int(7));
    assert_eq!(plc.memory.read(profile.address("MW1")?)?, Value::Int(0));
    Ok(())
}

#[test]
fn unused_fb_is_validated_without_creating_networks() -> Result {
    let profile = Profile::builtin("siemens")?;
    let diagram: Diagram = "FB(Mixed, Run, Input, Output)\nNO(Run) MOVE(Input, Output)\nADD(Output, 1, Output)\nLABEL(Again)\nJMP(Again)\nEND()\nFB(Wait, Timer)\nTON(Timer, T#10ms)\nNO(Timer) COIL(Q0.0)\nEND()"
        .parse()?;
    let compiled = compile(&diagram, &profile, &Tags::new())?;
    assert!(compiled.program.networks.is_empty());
    assert_eq!(compiled.program.main_len, 0);
    assert!(
        compiled.diagnostics.is_empty(),
        "{:#?}",
        compiled.diagnostics
    );
    Ok(())
}

#[test]
fn unused_fb_keeps_distinct_udt_fields_and_array_indices() -> Result {
    let profile = Profile::builtin("siemens")?;
    let motor: UdtDefs = [(
        "Motor".into(),
        UdtDef {
            fields: [
                ("Run".into(), DataType::Bool),
                ("Speed".into(), DataType::Int),
            ]
            .into(),
        },
    )]
    .into();
    let tags: Tags = [("Data".into(), "ARRAY[0..3] OF INT AT MW0".into())].into();
    let diagram: Diagram = "FB(Drive, M)\nNO(M.Run) MOVE(100, M.Speed)\nEND()\nFB(Indexed, Cfg)\nMOVE(2, Cfg.Idx)\nNO(Cfg.Enable) COIL(Q0.0)\nMOVE(7, Data[Cfg.Idx])\nEND()"
        .parse()?;
    let compiled = compile_with_udts(&diagram, &profile, &tags, &motor)?;
    assert!(compiled.program.networks.is_empty());
    assert_eq!(compiled.program.main_len, 0);
    assert!(
        compiled.diagnostics.is_empty(),
        "{:#?}",
        compiled.diagnostics
    );
    Ok(())
}

#[test]
fn unused_fb_reports_deep_error_after_many_pins_without_search_explosion() -> Result {
    let profile = Profile::builtin("siemens")?;
    let invalid: Diagram = "FB(Many, A1, B1, A2, B2, A3, B3, A4, B4, Bad)\nNO(A1) COIL(B1)\nMOVE(A2, B2)\nMOVE(A3, B3)\nNO(A4) COIL(B4)\nADD(Bad, 1.0, Q0.0)\nEND()"
        .parse()?;
    let error = compile(&invalid, &profile, &Tags::new())
        .err()
        .ok_or("unused FB with a type error in the last rung must be rejected")?;
    assert!(
        error
            .to_string()
            .contains("ADD: Esperado Real, encontrado Bool"),
        "{error}"
    );
    let valid: Diagram = "FB(Many, A1, B1, A2, B2, A3, B3, A4, B4, Bad)\nNO(A1) COIL(B1)\nMOVE(A2, B2)\nMOVE(A3, B3)\nNO(A4) COIL(B4)\nMOVE(1, Bad)\nEND()"
        .parse()?;
    let compiled = compile(&valid, &profile, &Tags::new())?;
    assert!(compiled.program.networks.is_empty());
    assert_eq!(compiled.program.main_len, 0);
    Ok(())
}

#[test]
fn watchdog_is_latched_until_restart() -> Result {
    let mut rig = Rig::new("LABEL(back)\nNO(I0.0) JMP(back)\nCOIL(Q0.0)")?;
    rig.plc.timing.watchdog_us = 50;
    rig.tick(&[false])?;
    rig.plc
        .memory
        .set_input(Address::new(Area::Input, 0), Value::Bool(true))?;
    assert!(matches!(rig.plc.scan(), Err(RuntimeError::Watchdog { .. })));
    assert!(rig.plc.fault().is_some());
    assert_eq!(rig.plc.mode(), Mode::Stop);
    assert!(rig.plc.set_mode(Mode::Run).is_err());
    assert_eq!(rig.plc.clock.scans, 1);
    assert_eq!(
        rig.plc.memory.field(Address::new(Area::Output, 0))?,
        Value::Bool(false)
    );
    rig.plc.restart(false);
    rig.plc.set_mode(Mode::Run)?;
    rig.tick(&[false])?;
    Ok(())
}

#[test]
fn malformed_calls_types_and_duplicate_instances_rejected() -> Result {
    for program in [
        "JMP(missing)",
        "LABEL(x)\nLABEL(x)",
        "CALL(1)",
        "USE(X,Unknown)",
        "SUBROUTINE(run)",
        "RET(x)",
        "END()",
        "JMP(x) COIL(Q0.1)\nLABEL(x)",
        "{ CALL(a) | NO(TRUE) }",
        "TON(T0,0)",
        "TON(T0,T#1s)\nTOF(T0,T#1s)",
        "CTUD(C0,1)",
        "CTU(T0,1)",
        "ADD(1,2.0,MW0)",
        "MOD(1.0,2.0,MR0)",
        "MOVE(TRUE,MD0)",
        "SHL(1,-1,MW0)",
        "EQ(1,DINT#1)",
        "USE(left,edge,MR0)\nFB(edge,input)\nNO(input)\nEND()",
    ] {
        assert!(Rig::new(program).is_err(), "{program}");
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
        fn saturated_integer_arithmetic(x in any::<i16>(), y in any::<i16>(), a in any::<i32>(), b in any::<i32>()) {
            let mut rig=Rig::new("ADD(MW0,MW1,MW2)\nMUL(MW0,MW1,MW3)\nSUB(MD0,MD1,MD2)\nMUL(MD0,MD1,MD3)").map_err(failure)?;
            for (dest,value) in [("MW0",Value::Int(x)),("MW1",Value::Int(y)),("MD0",Value::DInt(a)),("MD1",Value::DInt(b))] {
                rig.write(dest,value).map_err(failure)?;
            }
            rig.tick(&[]).map_err(failure)?;
            prop_assert_eq!(rig.read("MW2").map_err(failure)?,Value::Int(x.saturating_add(y)));
            prop_assert_eq!(rig.read("MW3").map_err(failure)?,Value::Int(x.saturating_mul(y)));
            prop_assert_eq!(rig.read("MD2").map_err(failure)?,Value::DInt(a.saturating_sub(b)));
            prop_assert_eq!(rig.read("MD3").map_err(failure)?,Value::DInt(a.saturating_mul(b)));
            let overflow=x.checked_add(y).is_none()||x.checked_mul(y).is_none()||a.checked_sub(b).is_none()||a.checked_mul(b).is_none();
            prop_assert_eq!(rig.read("$OVERFLOW").map_err(failure)?,Value::Bool(overflow));
        }

        #[test]
        fn ctu_counts_only_edges(events in prop::collection::vec((any::<bool>(),any::<bool>()),0..128)) {
            let mut rig=Rig::new("NO(I0.0) CTU(C0,3,I0.1)").map_err(failure)?;
            let (mut last,mut cv)=(false,0_i16);
            for (input,reset) in events {
                rig.tick(&[input,reset]).map_err(failure)?;
                cv=if reset{0}else{cv+i16::from(input && !last)};
                last=input;
                prop_assert_eq!(rig.read("C0.CV").map_err(failure)?,Value::Int(cv));
                prop_assert_eq!(rig.read("C0.Q").map_err(failure)?,Value::Bool(cv>=3));
            }
        }
    }
}

#[test]
fn normalize_scale_and_pid_saturation_and_manual_tracking() -> Result {
    let mut rig = Rig::new(
        "NORM_X(0,250,1000,MR0)\nSCALE_X(-100,MR0,100,MW0)\nPID(MR1,MR2,2.0,1.0,0.0,I0.0,37.0,AQ0)",
    )?;
    rig.write("MR1", Value::Real(200.0))?;
    for _ in 0..300 {
        rig.tick(&[true])?;
    }
    assert_eq!(rig.read("MR0")?, Value::Real(0.25));
    assert_eq!(rig.read("MW0")?, Value::Int(-50));
    assert_eq!(rig.read("AQ0")?, Value::Real(100.0));
    rig.write("MR1", Value::Real(0.0))?;
    rig.tick(&[true])?;
    assert_eq!(rig.read("AQ0")?, Value::Real(0.0));
    rig.tick(&[false])?;
    assert_eq!(rig.read("AQ0")?, Value::Real(37.0));
    rig.write("MR1", Value::Real(10.0))?;
    rig.tick(&[true])?;
    assert_eq!(rig.read("AQ0")?, Value::Real(37.0));
    rig.tick(&[true])?;
    assert!(rig.read("AQ0")?.as_number() > 37.0);
    assert!(Rig::new("PID(0,0,1,1,1,TRUE,0,AQ0)").is_err());
    Ok(())
}

#[test]
fn pid_power_loss_keeps_auto_integral() -> Result {
    let mut rig = Rig::new("NO(I0.0) PID(MR0,0.0,0.0,100.0,0.0,TRUE,0.0,AQ0)")?;
    rig.write("MR0", Value::Real(10.0))?;
    rig.tick(&[true])?;
    assert_eq!(rig.read("AQ0")?, Value::Real(10.0));
    rig.tick(&[false])?;
    assert_eq!(rig.read("AQ0")?, Value::Real(0.0));
    rig.tick(&[true])?;
    assert_eq!(rig.read("AQ0")?, Value::Real(20.0));
    Ok(())
}

#[test]
fn off_delay_requires_another_falling_edge_after_expiry() -> Result {
    let mut rig = Rig::new("NO(I0.0) TOF(T0, MT0)")?;
    rig.write("MT0", Value::Time(20))?;
    for bit in [true, false, false, false] {
        rig.tick(&[bit])?;
    }
    assert_eq!(rig.read("T0")?, Value::Bool(false));
    rig.write("MT0", Value::Time(1000))?;
    rig.tick(&[false])?;
    assert_eq!(rig.read("T0")?, Value::Bool(false));
    assert_eq!(rig.read("T0.ET")?, Value::Time(20));
    rig.tick(&[true])?;
    rig.tick(&[false])?;
    assert_eq!(rig.read("T0")?, Value::Bool(true));
    Ok(())
}

#[test]
fn integral_only_output_reaches_limit_and_unwinds_immediately() -> Result {
    let mut rig = Rig::new("PID(MR0,0.0,0.0,100.0,0.0,TRUE,0.0,AQ0)")?;
    for (error, output) in [
        (150.0, 100.0),
        (150.0, 100.0),
        (-1.0, 99.0),
        (-120.0, 0.0),
        (2.0, 2.0),
    ] {
        rig.write("MR0", Value::Real(error))?;
        rig.tick(&[])?;
        assert_eq!(rig.read("AQ0")?, Value::Real(output));
    }
    Ok(())
}

#[test]
fn warm_restart_retains_whole_instance_and_rejects_zero_resolution() -> Result {
    let mut rig = Rig::new("NO(I0.0) RTO(T0,T#100ms)\nNO(I0.0) CTU(C0,1)")?;
    rig.plc
        .memory
        .retain(Address::new(Area::TimerEt, 0), true)?;
    rig.plc
        .memory
        .retain(Address::new(Area::CounterCv, 0), true)?;
    for _ in 0..3 {
        rig.tick(&[true])?;
    }
    rig.plc.restart(false);
    assert_eq!(rig.read("C0")?, Value::Bool(true));
    assert_eq!(rig.read("T0.PT")?, Value::Time(100));
    rig.plc.set_mode(Mode::Run)?;
    rig.tick(&[false])?;
    assert_eq!(rig.read("T0.ET")?, Value::Time(20));
    rig.plc.timing.resolution_ms = 0;
    assert!(rig.plc.scan().is_err());
    assert_eq!(rig.plc.mode(), Mode::Stop);
    Ok(())
}
