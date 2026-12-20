//! Cross tests: Ladder x ST in all five profiles, Siemens x SLC IR equality,
//! function blocks, flags and runtime equivalence.

use clp_core::{Address, Area, Mode, Outcome, Plc, ProcessImage, Value};
use clp_ladder::Tags;
use clp_profiles::Profile;
use clp_st::Compiled;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const PROFILES: [&str; 5] = ["iec", "siemens", "slc", "mitsubishi", "clic"];

fn tag_map(pairs: &[(&str, &str)]) -> Tags {
    pairs
        .iter()
        .map(|(name, address)| ((*name).to_string(), (*address).to_string()))
        .collect()
}

fn compile_stripped(src: &str, profile: &Profile, tags: &Tags) -> Result<Compiled> {
    clp_st::compile(src, profile, tags).map_err(|errors| {
        errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(" | ")
            .into()
    })
}

/// Tag addresses for the seal + TON program in each profile syntax.
fn seal_tags(profile: &str) -> Result<Tags> {
    let pairs: &[(&str, &str)] = match profile {
        "iec" => &[
            ("Start", "%IX0.0"),
            ("Stop", "%IX0.1"),
            ("Motor", "%QX0.0"),
            ("Done", "%QX0.1"),
            ("Timer", "T0"),
        ],
        "siemens" => &[
            ("Start", "I0.0"),
            ("Stop", "I0.1"),
            ("Motor", "Q0.0"),
            ("Done", "Q0.1"),
            ("Timer", "T0"),
        ],
        "slc" => &[
            ("Start", "I:0/0"),
            ("Stop", "I:0/1"),
            ("Motor", "O:0/0"),
            ("Done", "O:0/1"),
            ("Timer", "T4:0"),
        ],
        "mitsubishi" => &[
            ("Start", "X0"),
            ("Stop", "X1"),
            ("Motor", "Y0"),
            ("Done", "Y1"),
            ("Timer", "T0"),
        ],
        "clic" => &[
            ("Start", "I1"),
            ("Stop", "I2"),
            ("Motor", "Q1"),
            ("Done", "Q2"),
            ("Timer", "T1"),
        ],
        other => return Err(format!("perfil desconhecido: {other}").into()),
    };
    Ok(tag_map(pairs))
}

/// Start/Stop seal keeping Motor, plus a TON fed by Motor and Done from T.
const LADDER_SEAL: &str = "\
{ NO(Start) | NO(Motor) } NC(Stop) COIL(Motor)
NO(Motor) TON(Timer, T#100ms)
NO(Timer) COIL(Done)
";

/// The same seal + TON written in Structured Text; Timer is bound by the
/// project tags map, so the same source works in every profile.
const ST_SEAL: &str = "\
VAR
  Timer : TON;
END_VAR
Motor := (Start OR Motor) AND NOT Stop;
Timer(IN := Motor, PT := T#100ms);
Done := Timer.Q;
";

fn plc_from(profile: &Profile, program: clp_core::Program) -> Result<Plc> {
    let mut plc = Plc::new(&profile.memory, program, profile.timing(10))?;
    plc.set_mode(Mode::Run)?;
    Ok(plc)
}

fn set_inputs(plc: &mut Plc, start: bool, stop: bool) -> Result<()> {
    plc.memory
        .set_input(Address::new(Area::Input, 0), Value::Bool(start))?;
    plc.memory
        .set_input(Address::new(Area::Input, 1), Value::Bool(stop))?;
    Ok(())
}

fn observed(plc: &Plc) -> Result<Vec<Value>> {
    let addresses = [
        Address::new(Area::Output, 0),
        Address::new(Area::Output, 1),
        Address::new(Area::TimerQ, 0),
        Address::new(Area::TimerEt, 0),
        Address::new(Area::TimerPt, 0),
        Address::new(Area::TimerIn, 0),
    ];
    addresses
        .iter()
        .map(|address| Ok(plc.memory.read(*address)?))
        .collect()
}

#[test]
fn accented_ladder_tag_compiles_and_matches_in_st() -> Result {
    let profile = Profile::builtin("siemens")?;
    let tags = tag_map(&[("Térmico", "I0.0"), ("Saída", "Q0.0")]);
    let diagram: clp_ladder::Diagram = "NO(Térmico) COIL(Saída)".parse()?;
    let ladder = clp_ladder::compile(&diagram, &profile, &tags)?;
    let st = compile_stripped("Saída := Térmico;", &profile, &tags)?;
    let mut ladder_plc = plc_from(&profile, ladder.program)?;
    let mut st_plc = plc_from(&profile, st.program)?;
    let input = Address::new(Area::Input, 0);
    let output = Address::new(Area::Output, 0);
    for scan in 0..6usize {
        let on = scan % 2 == 0;
        ladder_plc.memory.set_input(input, Value::Bool(on))?;
        st_plc.memory.set_input(input, Value::Bool(on))?;
        assert_eq!(ladder_plc.scan()?, Outcome::Complete, "Ladder {scan}");
        assert_eq!(st_plc.scan()?, Outcome::Complete, "ST {scan}");
        assert_eq!(
            ladder_plc.memory.read(output)?,
            Value::Bool(on),
            "Ladder {scan}"
        );
        assert_eq!(st_plc.memory.read(output)?, Value::Bool(on), "ST {scan}");
    }
    Ok(())
}

mod properties {
    use super::*;
    use clp_st::{TokenKind, tokenize};
    use proptest::prelude::*;
    use proptest::test_runner::TestCaseError;

    fn failure(error: impl std::fmt::Display) -> TestCaseError {
        TestCaseError::fail(error.to_string())
    }

    fn unicode_identifier() -> impl Strategy<Value = String> {
        let first = prop::sample::select(vec!['_', 'é', 'ç', 'ã', 'É', 'ô', 'Ω', 'λ', 'Ж']);
        let rest = prop::collection::vec(
            prop::sample::select(vec!['a', 'B', '0', '7', '_', 'é', 'ç', 'ã', 'ü', 'Ω']),
            0..8,
        );
        (first, rest).prop_map(|(first, rest)| {
            let mut name = String::new();
            name.push(first);
            name.extend(rest);
            name
        })
    }

    proptest! {
        #[test]
        fn unicode_identifiers_match_between_ladder_and_st(name in unicode_identifier()) {
            let profile = Profile::builtin("siemens").map_err(failure)?;
            let tokens = tokenize(&name);
            prop_assert_eq!(tokens.len(), 1, "tokens: {:?}", tokens);
            prop_assert_eq!(tokens[0].kind, TokenKind::Identifier);
            prop_assert_eq!((tokens[0].start, tokens[0].end), (0, name.len()));

            let tags = Tags::from([
                (name.clone(), "I0.0".to_string()),
                ("Saída".to_string(), "Q0.0".to_string()),
            ]);
            let source = format!("NO({name}) COIL(Saída)");
            let diagram = source.parse::<clp_ladder::Diagram>().map_err(failure)?;
            let ladder = clp_ladder::compile(&diagram, &profile, &tags).map_err(failure)?;
            let st = compile_stripped(&format!("Saída := {name};"), &profile, &tags)
                .map_err(failure)?;
            let mut ladder_plc = plc_from(&profile, ladder.program).map_err(failure)?;
            let mut st_plc = plc_from(&profile, st.program).map_err(failure)?;
            let input = Address::new(Area::Input, 0);
            let output = Address::new(Area::Output, 0);
            for on in [false, true] {
                for plc in [&mut ladder_plc, &mut st_plc] {
                    plc.memory.set_input(input, Value::Bool(on)).map_err(failure)?;
                }
                prop_assert_eq!(ladder_plc.scan().map_err(failure)?, Outcome::Complete);
                prop_assert_eq!(st_plc.scan().map_err(failure)?, Outcome::Complete);
                prop_assert_eq!(
                    ladder_plc.memory.read(output).map_err(failure)?,
                    Value::Bool(on)
                );
                prop_assert_eq!(
                    st_plc.memory.read(output).map_err(failure)?,
                    Value::Bool(on)
                );
            }
        }
    }
}

#[test]
fn ladder_and_st_seal_ton_match_scan_by_scan_in_all_profiles() -> Result {
    for id in PROFILES {
        let profile = Profile::builtin(id)?;
        let tags = seal_tags(id)?;
        let diagram = LADDER_SEAL.parse()?;
        let ladder = clp_ladder::compile(&diagram, &profile, &tags)?;
        let st = compile_stripped(ST_SEAL, &profile, &tags)?;
        let mut ladder_plc = plc_from(&profile, ladder.program)?;
        let mut st_plc = plc_from(&profile, st.program)?;
        assert_eq!(ladder_plc.memory, st_plc.memory, "{id} memória inicial");
        for scan in 0..70usize {
            let start = (2..5).contains(&scan) || (50..53).contains(&scan);
            let stop = (35..37).contains(&scan);
            set_inputs(&mut ladder_plc, start, stop)?;
            set_inputs(&mut st_plc, start, stop)?;
            assert_eq!(ladder_plc.scan()?, Outcome::Complete, "{id} Ladder {scan}");
            assert_eq!(st_plc.scan()?, Outcome::Complete, "{id} ST {scan}");
            let expected = observed(&ladder_plc)?;
            let actual = observed(&st_plc)?;
            assert_eq!(actual, expected, "{id} scan {scan}");
            if scan == 2 {
                assert_eq!(expected[0], Value::Bool(true), "{id} selo liga");
                assert_eq!(expected[1], Value::Bool(false), "{id} TON ainda não");
            }
            // Motor closes at scan 2 (now = 20 ms); PT = T#100ms expires at
            // scan 12 (now = 120 ms). The Clic profile rounds the clock down
            // to its 100 ms resolution and expires earlier, but is also done
            // with ET = 100 by scan 12.
            if scan == 12 {
                assert_eq!(expected[1], Value::Bool(true), "{id} TON venceu");
                assert_eq!(expected[3], Value::Time(100), "{id} ET limitado");
            }
            if scan == 35 {
                assert_eq!(expected[0], Value::Bool(false), "{id} parada");
                assert_eq!(expected[1], Value::Bool(false), "{id} TON zerou");
            }
            if scan == 55 {
                assert_eq!(expected[0], Value::Bool(true), "{id} religou");
            }
        }
    }
    Ok(())
}

const SIEMENS_ST: &str = "\
VAR_INPUT
  Start AT I0.0 : BOOL;
  Stop AT I0.1 : BOOL;
END_VAR
VAR_OUTPUT
  Motor AT Q0.0 : BOOL;
  Done AT Q0.1 : BOOL;
  Timing AT Q0.2 : BOOL;
  Enabled AT Q0.3 : BOOL;
END_VAR
VAR
  Timer : TON;
END_VAR
Motor := (Start OR Motor) AND NOT Stop;
Timer(IN := Motor, PT := T#50ms);
Done := Timer.Q;
Timing := Timer.IN AND NOT Timer.Q;
Enabled := Timer.IN;
";

const SLC_ST: &str = "\
VAR_INPUT
  Start AT I:0/0 : BOOL;
  Stop AT I:0/1 : BOOL;
END_VAR
VAR_OUTPUT
  Motor AT O:0/0 : BOOL;
  Done AT O:0/1 : BOOL;
  Timing AT O:0/2 : BOOL;
  Enabled AT O:0/3 : BOOL;
END_VAR
VAR
  Timer AT T4:0 : TON;
END_VAR
Motor := (Start OR Motor) AND NOT Stop;
Timer(IN := Motor, PT := T#50ms);
Done := T4:0/DN;
Timing := T4:0/TT;
Enabled := T4:0/EN;
";

#[test]
fn siemens_and_slc_st_compile_to_the_same_ir() -> Result {
    let siemens = Profile::builtin("siemens")?;
    let slc = Profile::builtin("slc")?;
    let empty = Tags::new();
    let a = compile_stripped(SIEMENS_ST, &siemens, &empty)?;
    let b = compile_stripped(SLC_ST, &slc, &empty)?;
    assert_eq!(
        a.ir_signature(),
        b.ir_signature(),
        "Siemens:\n{}\nSLC:\n{}",
        a.ir_signature(),
        b.ir_signature()
    );
    // The matrix wraps the Siemens timer field as Timer.In; both sides use
    // the same core addresses.
    assert_eq!(a.bindings["Timer"], Address::new(Area::TimerQ, 0));
    assert_eq!(b.bindings["Timer"], Address::new(Area::TimerQ, 0));
    assert_eq!(a.bindings["Motor"], Address::new(Area::Output, 0));
    assert_eq!(b.bindings["Motor"], Address::new(Area::Output, 0));

    let mut plc_a = plc_from(&siemens, a.program)?;
    let mut plc_b = plc_from(&slc, b.program)?;
    for scan in 0..30usize {
        let start = (3..6).contains(&scan);
        let stop = (20..22).contains(&scan);
        for plc in [&mut plc_a, &mut plc_b] {
            plc.memory
                .set_input(Address::new(Area::Input, 0), Value::Bool(start))?;
            plc.memory
                .set_input(Address::new(Area::Input, 1), Value::Bool(stop))?;
            plc.scan()?;
        }
        for index in 0..4 {
            let address = Address::new(Area::Output, index);
            assert_eq!(
                plc_a.memory.read(address)?,
                plc_b.memory.read(address)?,
                "saída {index}, scan {scan}"
            );
        }
        for area in [Area::TimerQ, Area::TimerEt, Area::TimerPt, Area::TimerIn] {
            let address = Address::new(area, 0);
            assert_eq!(
                plc_a.memory.read(address)?,
                plc_b.memory.read(address)?,
                "{area:?}, scan {scan}"
            );
        }
    }
    Ok(())
}

#[test]
fn r_trig_and_f_trig_pulse_on_the_right_edges() -> Result {
    let profile = Profile::builtin("siemens")?;
    let tags = tag_map(&[("In", "I0.0"), ("Rise", "Q0.0"), ("Fall", "Q0.1")]);
    let compiled = compile_stripped(
        "\
        VAR R : R_TRIG; F : F_TRIG; END_VAR
        R(CLK := In);
        F(CLK := In);
        Rise := R.Q;
        Fall := F.Q;
        ",
        &profile,
        &tags,
    )?;
    let mut plc = plc_from(&profile, compiled.program)?;
    let sequence = [false, false, true, true, false, false, true, true, false];
    let expected = [
        (false, false),
        (false, false),
        (true, false),
        (false, false),
        (false, true),
        (false, false),
        (true, false),
        (false, false),
        (false, true),
    ];
    for (step, (&input, &(rise, fall))) in sequence.iter().zip(&expected).enumerate() {
        plc.memory
            .set_input(Address::new(Area::Input, 0), Value::Bool(input))?;
        plc.scan()?;
        assert_eq!(
            plc.memory.read(Address::new(Area::Output, 0))?,
            Value::Bool(rise),
            "R_TRIG passo {step}"
        );
        assert_eq!(
            plc.memory.read(Address::new(Area::Output, 1))?,
            Value::Bool(fall),
            "F_TRIG passo {step}"
        );
    }
    Ok(())
}

#[test]
fn counters_count_edges_reset_and_load() -> Result {
    let profile = Profile::builtin("siemens")?;
    let tags = tag_map(&[
        ("In", "I0.0"),
        ("Reset", "I0.1"),
        ("Done", "Q0.0"),
        ("DownDone", "Q0.1"),
        ("Down", "I0.2"),
    ]);
    let compiled = compile_stripped(
        "\
        VAR Up AT C0 : CTU; DownC AT C1 : CTD; END_VAR
        Up(CU := In, PV := 3, R := Reset);
        DownC(CD := Down, PV := 2);
        Done := Up.Q;
        DownDone := DownC.Q;
        ",
        &profile,
        &tags,
    )?;
    let mut plc = plc_from(&profile, compiled.program)?;
    let cv =
        |plc: &Plc| -> Result<Value> { Ok(plc.memory.read(Address::new(Area::CounterCv, 0))?) };
    let down_cv =
        |plc: &Plc| -> Result<Value> { Ok(plc.memory.read(Address::new(Area::CounterCv, 1))?) };
    // Three rising edges on CU.
    for step in 0..6 {
        let on = step % 2 == 0;
        plc.memory
            .set_input(Address::new(Area::Input, 0), Value::Bool(on))?;
        plc.scan()?;
        if step == 0 {
            assert_eq!(cv(&plc)?, Value::Int(1));
        }
        if step == 4 {
            assert_eq!(cv(&plc)?, Value::Int(3));
            assert_eq!(
                plc.memory.read(Address::new(Area::Output, 0))?,
                Value::Bool(true)
            );
        }
    }
    // Reset clears CV and Q.
    plc.memory
        .set_input(Address::new(Area::Input, 1), Value::Bool(true))?;
    plc.scan()?;
    assert_eq!(cv(&plc)?, Value::Int(0));
    assert_eq!(
        plc.memory.read(Address::new(Area::Output, 0))?,
        Value::Bool(false)
    );
    plc.memory
        .set_input(Address::new(Area::Input, 1), Value::Bool(false))?;
    // CTD starts at 0 and counts down to <= 0 (Q true).
    for step in 0..4 {
        plc.memory
            .set_input(Address::new(Area::Input, 2), Value::Bool(step % 2 == 0))?;
        plc.scan()?;
    }
    assert_eq!(down_cv(&plc)?, Value::Int(-2));
    assert_eq!(
        plc.memory.read(Address::new(Area::Output, 1))?,
        Value::Bool(true)
    );
    Ok(())
}

fn assert_st_arithmetic_fault(src: &str, expected: &[&str]) -> Result {
    let profile = Profile::builtin("siemens")?;
    let compiled = compile_stripped(src, &profile, &Tags::new())?;
    let mut plc = plc_from(&profile, compiled.program)?;
    let result = plc.scan();
    let Err(clp_core::Error::Arithmetic(message)) = result else {
        return Err(format!("esperado Fault aritmético, veio {result:?}").into());
    };
    for needle in expected {
        assert!(
            message.contains(needle),
            "mensagem {message:?} não contém {needle:?}"
        );
    }
    assert_eq!(plc.fault(), Some(message.as_str()));
    assert_eq!(plc.mode(), Mode::Stop);
    let refused = plc.set_mode(Mode::Run);
    assert!(refused.is_err(), "RUN deve ser recusado após Fault");
    if let Err(error) = refused {
        let text = error.to_string();
        assert!(text.contains("Reinicie o CLP após a falha"), "{text}");
        assert!(text.contains(message.as_str()), "{text}");
    }
    plc.restart(false);
    assert_eq!(plc.fault(), None);
    plc.set_mode(Mode::Run)?;
    Ok(())
}

#[test]
fn division_or_modulo_by_zero_faults_st_scan() -> Result {
    assert_st_arithmetic_fault(
        "VAR Z : INT; END_VAR Z := 10 / 0;",
        &["Divisão por zero", "DIV"],
    )?;
    assert_st_arithmetic_fault(
        "VAR Z : DINT; END_VAR Z := DINT#7 MOD 0;",
        &["Divisão por zero", "MOD"],
    )?;
    assert_st_arithmetic_fault(
        "VAR Z : REAL; END_VAR Z := 1.0 / 0.0;",
        &["Divisão por zero", "DIV"],
    )?;
    Ok(())
}

#[test]
fn overflow_faults_st_scan() -> Result {
    assert_st_arithmetic_fault(
        "VAR W : INT; END_VAR W := 32767 + 1;",
        &["Estouro aritmético", "ADD", "INT"],
    )?;
    assert_st_arithmetic_fault(
        "VAR W : INT; END_VAR W := 300 * 200;",
        &["Estouro aritmético", "MUL", "INT"],
    )?;
    assert_st_arithmetic_fault(
        "VAR W : DINT; END_VAR W := DINT#2147483647 + 1;",
        &["Estouro aritmético", "ADD", "DINT"],
    )?;
    assert_st_arithmetic_fault(
        "VAR W : REAL; END_VAR W := 1.0e38 * 10.0;",
        &["Estouro aritmético", "MUL", "REAL"],
    )?;
    assert_st_arithmetic_fault(
        "VAR W : INT; END_VAR W := -32767 - 1; W := -W;",
        &["Estouro aritmético", "NEG", "INT"],
    )?;
    Ok(())
}

#[test]
fn timer_reset_and_variable_preset_in_st() -> Result {
    let profile = Profile::builtin("siemens")?;
    let tags = tag_map(&[
        ("Run", "I0.0"),
        ("Reset", "I0.1"),
        ("Preset", "MT0"),
        ("Done", "Q0.0"),
    ]);
    let compiled = compile_stripped(
        "\
        VAR T AT T0 : TON; END_VAR
        T(IN := Run, PT := Preset, R := Reset);
        Done := T.Q;
        ",
        &profile,
        &tags,
    )?;
    let mut plc = plc_from(&profile, compiled.program)?;
    let set = |plc: &mut Plc, run: bool, reset: bool, pt: u64| -> Result<()> {
        plc.memory
            .set_input(Address::new(Area::Input, 0), Value::Bool(run))?;
        plc.memory
            .set_input(Address::new(Area::Input, 1), Value::Bool(reset))?;
        plc.memory
            .write(Address::new(Area::Time, 0), Value::Time(pt))?;
        Ok(())
    };
    set(&mut plc, true, false, 30)?;
    for _ in 0..4 {
        plc.scan()?;
    }
    assert_eq!(
        plc.memory.read(Address::new(Area::Output, 0))?,
        Value::Bool(true)
    );
    set(&mut plc, true, true, 30)?;
    plc.scan()?;
    assert_eq!(
        plc.memory.read(Address::new(Area::Output, 0))?,
        Value::Bool(false)
    );
    assert_eq!(
        plc.memory.read(Address::new(Area::TimerEt, 0))?,
        Value::Time(0)
    );
    set(&mut plc, true, false, 30)?;
    for _ in 0..4 {
        plc.scan()?;
    }
    assert_eq!(
        plc.memory.read(Address::new(Area::Output, 0))?,
        Value::Bool(true)
    );
    Ok(())
}

#[test]
fn tof_and_tp_calls_use_the_core_blocks() -> Result {
    let profile = Profile::builtin("siemens")?;
    let tags = tag_map(&[("In", "I0.0"), ("Off", "Q0.0"), ("Pulse", "Q0.1")]);
    let compiled = compile_stripped(
        "\
        VAR A AT T0 : TOF; B AT T1 : TP; END_VAR
        A(IN := In, PT := T#20ms);
        B(IN := In, PT := T#20ms);
        Off := A.Q;
        Pulse := B.Q;
        ",
        &profile,
        &tags,
    )?;
    let mut plc = plc_from(&profile, compiled.program)?;
    // Input high scans 0..3, low afterwards.
    let mut off = Vec::new();
    let mut pulse = Vec::new();
    for scan in 0..8 {
        let input = scan < 3;
        plc.memory
            .set_input(Address::new(Area::Input, 0), Value::Bool(input))?;
        plc.scan()?;
        off.push(plc.memory.read(Address::new(Area::Output, 0))? == Value::Bool(true));
        pulse.push(plc.memory.read(Address::new(Area::Output, 1))? == Value::Bool(true));
    }
    assert_eq!(
        off,
        vec![true, true, true, true, true, false, false, false],
        "TOF"
    );
    assert_eq!(
        pulse,
        vec![true, true, false, false, false, false, false, false],
        "TP"
    );
    Ok(())
}

#[test]
fn ladder_slc_tt_matches_st_scan_by_scan() -> Result {
    let profile = Profile::builtin("slc")?;
    let diagram = "\
NO(I:0/0) TON(T4:0, T#30ms)
NO(T4:0/TT) COIL(O:0/0)
NC(T4:0/TT) COIL(O:0/1)
NO(T4:0/DN) COIL(O:0/2)
"
    .parse()?;
    let ladder = clp_ladder::compile(&diagram, &profile, &Tags::new())?;
    let st = compile_stripped(
        "\
        VAR_INPUT Run AT I:0/0 : BOOL; END_VAR
        VAR_OUTPUT Timing AT O:0/0 : BOOL;
                      NotTiming AT O:0/1 : BOOL;
                      Done AT O:0/2 : BOOL; END_VAR
        VAR Timer AT T4:0 : TON; END_VAR
        Timer(IN := Run, PT := T#30ms);
        Timing := T4:0/TT;
        NotTiming := NOT T4:0/TT;
        Done := T4:0/DN;
        ",
        &profile,
        &Tags::new(),
    )?;
    let mut ladder_plc = plc_from(&profile, ladder.program)?;
    let mut st_plc = plc_from(&profile, st.program)?;
    for scan in 0..8usize {
        let input = scan < 5;
        for plc in [&mut ladder_plc, &mut st_plc] {
            plc.memory
                .set_input(Address::new(Area::Input, 0), Value::Bool(input))?;
            assert_eq!(plc.scan()?, Outcome::Complete, "scan {scan}");
        }
        for index in 0..3 {
            let address = Address::new(Area::Output, index);
            assert_eq!(
                ladder_plc.memory.read(address)?,
                st_plc.memory.read(address)?,
                "saída {index}, scan {scan}"
            );
        }
        assert_eq!(
            ladder_plc.memory.read(Address::new(Area::Output, 0))?,
            Value::Bool(scan < 3),
            "TT scan {scan}"
        );
    }
    Ok(())
}

fn set_input_bits(plc: &mut Plc, values: &[bool]) -> Result<()> {
    for (index, &value) in values.iter().enumerate() {
        plc.memory
            .set_input(Address::new(Area::Input, index), Value::Bool(value))?;
    }
    Ok(())
}

#[test]
fn st_ctud_matches_ladder_scan_by_scan() -> Result {
    for name in ["iec", "siemens", "slc", "mitsubishi"] {
        let profile = Profile::builtin(name)?;
        let counter = profile.format(Address::new(Area::CounterQ, 0));
        let up = profile.format(Address::new(Area::Input, 0));
        let down = profile.format(Address::new(Area::Input, 1));
        let reset = profile.format(Address::new(Area::Input, 2));
        let load = profile.format(Address::new(Area::Input, 3));
        let qu = profile.format(Address::new(Area::Output, 0));
        let qd = profile.format(Address::new(Area::Output, 1));
        let tags = tag_map(&[
            ("Up", up.as_str()),
            ("Down", down.as_str()),
            ("Reset", reset.as_str()),
            ("Load", load.as_str()),
            ("Qu", qu.as_str()),
            ("Qd", qd.as_str()),
        ]);
        let ladder_source = format!(
            "NO(Up) CTUD({counter}, 3, Down, Reset, Load)\n\
             NO({counter}.QU) COIL(Qu)\n\
             NO({counter}.QD) COIL(Qd)"
        );
        let diagram = ladder_source.parse()?;
        let ladder = clp_ladder::compile(&diagram, &profile, &tags)?;
        let st = compile_stripped(
            "\
            VAR C : CTUD; END_VAR
            C(CU := Up, CD := Down, PV := 3, R := Reset, LD := Load);
            Qu := C.QU;
            Qd := C.QD;
            ",
            &profile,
            &tags,
        )?;
        let mut ladder_plc = plc_from(&profile, ladder.program)?;
        let mut st_plc = plc_from(&profile, st.program)?;
        let sequence = [
            [true, false, false, false],
            [true, false, false, false],
            [false, false, false, false],
            [false, true, false, false],
            [false, true, false, false],
            [true, false, false, false],
            [true, false, false, false],
            [false, false, false, false],
            [true, true, false, false],
            [false, false, false, false],
            [true, false, false, false],
            [false, false, false, false],
            [true, false, false, false],
            [false, false, false, false],
            [false, false, true, false],
            [false, false, false, true],
            [false, false, true, true],
        ];
        let expected_cv = [1, 1, 1, 0, 0, 1, 1, 1, 1, 1, 2, 2, 3, 3, 0, 3, 0];
        let watched = [
            Address::new(Area::CounterQ, 0),
            Address::new(Area::CounterCv, 0),
            Address::new(Area::CounterDown, 0),
            Address::new(Area::Output, 0),
            Address::new(Area::Output, 1),
        ];
        for (scan, bits) in sequence.iter().enumerate() {
            set_input_bits(&mut ladder_plc, bits)?;
            set_input_bits(&mut st_plc, bits)?;
            ladder_plc.scan()?;
            st_plc.scan()?;
            for address in watched {
                assert_eq!(
                    ladder_plc.memory.read(address)?,
                    st_plc.memory.read(address)?,
                    "{name}: {address:?} divergiu no scan {scan} ({bits:?})"
                );
            }
            let cv = st_plc.memory.read(Address::new(Area::CounterCv, 0))?;
            assert_eq!(cv, Value::Int(expected_cv[scan]), "{name} CV scan {scan}");
            assert_eq!(
                st_plc.memory.read(Address::new(Area::Output, 0))?,
                Value::Bool(expected_cv[scan] >= 3),
                "{name} QU scan {scan}"
            );
            assert_eq!(
                st_plc.memory.read(Address::new(Area::Output, 1))?,
                Value::Bool(expected_cv[scan] <= 0),
                "{name} QD scan {scan}"
            );
        }
    }
    Ok(())
}

#[test]
fn st_sr_and_rs_match_ladder_in_all_profiles() -> Result {
    for name in PROFILES {
        let profile = Profile::builtin(name)?;
        let set = profile.format(Address::new(Area::Input, 0));
        let reset = profile.format(Address::new(Area::Input, 1));
        let sr_out = profile.format(Address::new(Area::Output, 0));
        let rs_out = profile.format(Address::new(Area::Output, 1));
        let sr_bit = profile.format(Address::new(Area::Marker, 0));
        let rs_bit = profile.format(Address::new(Area::Marker, 1));
        let tags = tag_map(&[
            ("Set", set.as_str()),
            ("Reset", reset.as_str()),
            ("SrOut", sr_out.as_str()),
            ("RsOut", rs_out.as_str()),
        ]);
        let ladder_source = format!(
            "NO(Set) SR({sr_bit}, Reset)\n\
             NO(Set) RS({rs_bit}, Reset)\n\
             NO({sr_bit}) COIL(SrOut)\n\
             NO({rs_bit}) COIL(RsOut)"
        );
        let diagram = ladder_source.parse()?;
        let ladder = clp_ladder::compile(&diagram, &profile, &tags)?;
        let st = compile_stripped(
            "\
            VAR L_SR : SR; L_RS : RS; END_VAR
            L_SR(S1 := Set, R := Reset);
            L_RS(S := Set, R1 := Reset);
            SrOut := L_SR.Q1;
            RsOut := L_RS.Q1;
            ",
            &profile,
            &tags,
        )?;
        let mut ladder_plc = plc_from(&profile, ladder.program)?;
        let mut st_plc = plc_from(&profile, st.program)?;
        let sequence = [
            [false, false],
            [true, false],
            [false, false],
            [true, true],
            [false, true],
            [false, false],
            [true, false],
            [true, true],
            [false, true],
            [true, true],
            [true, false],
            [false, false],
        ];
        let expected_sr = [
            false, true, true, true, false, false, true, true, false, true, true, true,
        ];
        let expected_rs = [
            false, true, true, false, false, false, true, false, false, false, true, true,
        ];
        for (scan, bits) in sequence.iter().enumerate() {
            set_input_bits(&mut ladder_plc, bits)?;
            set_input_bits(&mut st_plc, bits)?;
            ladder_plc.scan()?;
            st_plc.scan()?;
            for index in 0..2 {
                let address = Address::new(Area::Output, index);
                assert_eq!(
                    ladder_plc.memory.read(address)?,
                    st_plc.memory.read(address)?,
                    "{name}: saída {index} divergiu no scan {scan} ({bits:?})"
                );
            }
            assert_eq!(
                st_plc.memory.read(Address::new(Area::Output, 0))?,
                Value::Bool(expected_sr[scan]),
                "{name} SR scan {scan}"
            );
            assert_eq!(
                st_plc.memory.read(Address::new(Area::Output, 1))?,
                Value::Bool(expected_rs[scan]),
                "{name} RS scan {scan}"
            );
        }
    }
    Ok(())
}

#[test]
fn st_standard_functions_cover_min_max_limit_sel_and_mux() -> Result {
    let profile = Profile::builtin("siemens")?;
    let compiled = compile_stripped(
        "\
        VAR
          A AT MW0 : INT; B AT MW2 : INT; C AT MW4 : INT; K AT MW6 : INT;
          KD AT MD4 : DINT; G AT I0.0 : BOOL;
          OutMin AT MW10 : INT; OutMax AT MW12 : INT; OutLimit AT MW14 : INT;
          OutSel AT MW16 : INT; OutMux AT MW18 : INT; OutMuxD AT MW20 : INT;
          OutReal AT MR8 : REAL; Flag AT Q0.0 : BOOL; Cond AT Q0.1 : BOOL;
          MuxCond AT Q0.2 : BOOL;
        END_VAR
        OutMin := MIN(A, B, C);
        OutMax := MAX(A, B, C);
        OutLimit := LIMIT(A, B, C);
        OutSel := SEL(G, A, C);
        OutMux := MUX(K, A, B, C);
        OutMuxD := MUX(KD, A, B, C);
        OutReal := LIMIT(0, 1.5, 2.0);
        Flag := MUX(K, TRUE, FALSE, TRUE);
        Cond := SEL(G, FALSE, A > B);
        IF MUX(K, FALSE, TRUE, FALSE) THEN
          MuxCond := TRUE;
        ELSE
          MuxCond := FALSE;
        END_IF;
        ",
        &profile,
        &Tags::new(),
    )?;
    let mut plc = plc_from(&profile, compiled.program)?;
    let w = |plc: &mut Plc, address: &str, value: Value| -> Result<()> {
        let address = profile.address(address)?;
        plc.memory.write(address, value)?;
        Ok(())
    };
    let r = |plc: &Plc, address: &str| -> Result<Value> {
        Ok(plc.memory.read(profile.address(address)?)?)
    };
    w(&mut plc, "MW0", Value::Int(5))?;
    w(&mut plc, "MW2", Value::Int(-2))?;
    w(&mut plc, "MW4", Value::Int(7))?;
    w(&mut plc, "MW6", Value::Int(1))?;
    w(&mut plc, "MD4", Value::DInt(2))?;
    plc.memory
        .set_input(profile.address("I0.0")?, Value::Bool(true))?;
    plc.scan()?;
    assert_eq!(r(&plc, "MW10")?, Value::Int(-2), "MIN");
    assert_eq!(r(&plc, "MW12")?, Value::Int(7), "MAX");
    assert_eq!(r(&plc, "MW14")?, Value::Int(5), "LIMIT");
    assert_eq!(r(&plc, "MW16")?, Value::Int(7), "SEL true");
    assert_eq!(r(&plc, "MW18")?, Value::Int(-2), "MUX K=1");
    assert_eq!(r(&plc, "MW20")?, Value::Int(7), "MUX DINT K=2");
    assert_eq!(r(&plc, "MR8")?, Value::Real(1.5), "LIMIT real");
    assert_eq!(r(&plc, "Q0.0")?, Value::Bool(false), "bool MUX K=1");
    assert_eq!(r(&plc, "Q0.1")?, Value::Bool(true), "SEL condition");
    assert_eq!(r(&plc, "Q0.2")?, Value::Bool(true), "MUX condition");

    plc.memory
        .set_input(profile.address("I0.0")?, Value::Bool(false))?;
    w(&mut plc, "MW6", Value::Int(0))?;
    w(&mut plc, "MD4", Value::DInt(9))?;
    plc.scan()?;
    assert_eq!(r(&plc, "MW16")?, Value::Int(5), "SEL false");
    assert_eq!(r(&plc, "MW18")?, Value::Int(5), "MUX K=0");
    assert_eq!(r(&plc, "MW20")?, Value::Int(7), "MUX DINT out of range");
    assert_eq!(r(&plc, "Q0.0")?, Value::Bool(true), "bool MUX K=0");
    assert_eq!(r(&plc, "Q0.1")?, Value::Bool(false), "SEL condition false");
    assert_eq!(r(&plc, "Q0.2")?, Value::Bool(false), "MUX condition K=0");

    let profile = Profile::builtin("siemens")?;
    let cases = [
        (
            "VAR X : INT; END_VAR X := MIN(1);",
            "MIN espera de 2 a 8 valores",
        ),
        (
            "VAR X : INT; END_VAR X := MAX(1, 2, 3, 4, 5, 6, 7, 8, 9);",
            "MAX espera de 2 a 8 valores",
        ),
        (
            "VAR X : INT; END_VAR X := LIMIT(1, 2);",
            "LIMIT espera 3 argumentos",
        ),
        ("VAR X : INT; END_VAR X := SEL(1, 2, 3);", "esperado BOOL"),
        (
            "VAR X : INT; END_VAR X := MUX(TRUE, 1, 2);",
            "Seletor de MUX precisa ser INT ou DINT",
        ),
        (
            "VAR X : INT; END_VAR X := MUX(0, TRUE, 1);",
            "Tipo incompatível",
        ),
        (
            "VAR X : INT; END_VAR X := MIN(TRUE, FALSE);",
            "MIN espera valores INT, DINT ou REAL",
        ),
        (
            "VAR X : INT; END_VAR X := FOO(1);",
            "Função 'FOO' não é suportada em expressão",
        ),
    ];
    for (src, needle) in cases {
        let Err(errors) = clp_st::compile(src, &profile, &Tags::new()) else {
            return Err(format!("compilou, mas devia falhar: {src}").into());
        };
        assert!(
            errors.iter().any(|error| error.msg.contains(needle)),
            "{src}: {errors:?} (esperava {needle})"
        );
    }
    Ok(())
}
