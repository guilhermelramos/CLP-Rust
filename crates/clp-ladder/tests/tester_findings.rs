//! Findings from the CLP-Tester round 1, kept ignored until the owners fix them.
//! Run a specific test with `cargo test -p clp-ladder --test tester_findings -- --ignored <name>`.
use clp_core::{Address, Area, Mode, Outcome, Plc, ProcessImage, Value};
use clp_ladder::{Tags, compile, export_xml};
use clp_profiles::Profile;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn rig(program: &str) -> Result<(Profile, Plc)> {
    let profile = Profile::builtin("siemens")?;
    let compiled = compile(&program.parse()?, &profile, &Tags::new())?;
    let mut plc = Plc::new(&profile.memory, compiled.program, profile.timing(10))?;
    plc.set_mode(Mode::Run)?;
    Ok((profile, plc))
}

fn read(profile: &Profile, plc: &Plc, token: &str) -> Result<Value> {
    Ok(plc.memory.read(profile.address(token)?)?)
}

fn tick(plc: &mut Plc, inputs: &[bool]) -> Result<()> {
    for (index, &bit) in inputs.iter().enumerate() {
        plc.memory
            .set_input(Address::new(Area::Input, index), Value::Bool(bit))?;
    }
    assert_eq!(plc.scan()?, Outcome::Complete);
    Ok(())
}

#[test]
#[ignore = "T-1: TP perde subida no scan de vencimento e mantém ET=PT com Q=0"]
fn tp_retriggers_after_expiry_and_clears_et() -> Result<()> {
    let (profile, mut plc) = rig("NO(I0.0) TP(T0, T#25ms)")?;
    let mut trace = Vec::new();
    for bit in [true, false, false, true, true, false] {
        tick(&mut plc, &[bit])?;
        trace.push((
            read(&profile, &plc, "T0")?.as_bool()?,
            read(&profile, &plc, "T0.ET")?.as_number() as u64,
        ));
    }
    assert_eq!(
        trace,
        vec![
            (true, 0),
            (true, 10),
            (true, 20),
            (true, 0),
            (true, 10),
            (false, 0)
        ],
        "T-1: a subida em t=30 ms deveria iniciar novo pulso depois do vencimento em 25 ms"
    );

    // With IN held high, ET must clear when the pulse expires (Q goes false).
    let (profile, mut plc) = rig("NO(I0.0) TP(T0, T#30ms)")?;
    for _ in 0..4 {
        tick(&mut plc, &[true])?;
    }
    assert_eq!(read(&profile, &plc, "T0")?, Value::Bool(false));
    assert_eq!(read(&profile, &plc, "T0.ET")?, Value::Time(0));
    Ok(())
}

#[test]
#[ignore = "T-2: TP redispara ao soltar Reset com IN ainda em 1"]
fn tp_reset_does_not_create_a_false_rising_edge() -> Result<()> {
    let (profile, mut plc) = rig("NO(I0.0) TP(T0, T#30ms, I0.1)")?;
    tick(&mut plc, &[true, false])?;
    assert_eq!(read(&profile, &plc, "T0")?, Value::Bool(true));
    tick(&mut plc, &[true, true])?;
    assert_eq!(read(&profile, &plc, "T0")?, Value::Bool(false));
    tick(&mut plc, &[true, false])?;
    assert_eq!(
        read(&profile, &plc, "T0")?,
        Value::Bool(false),
        "T-2: IN nunca caiu, então liberar o Reset não pode criar uma borda de subida"
    );
    Ok(())
}

#[test]
#[ignore = "T-3: SCALE_X liga $OVERFLOW antes de arredondar para o destino inteiro"]
fn scale_x_overflow_checks_the_rounded_destination() -> Result<()> {
    let (profile, mut plc) = rig("SCALE_X(0, MR0, 32767, MW0)")?;
    plc.memory
        .write(profile.address("MR0")?, Value::Real(1.00001))?;
    tick(&mut plc, &[])?;
    assert_eq!(read(&profile, &plc, "MW0")?, Value::Int(32767));
    assert_eq!(
        read(&profile, &plc, "$OVERFLOW")?,
        Value::Bool(false),
        "T-3: 32767.33 arredonda para 32767, que cabe em INT"
    );
    Ok(())
}

#[test]
#[ignore = "T-8: exportação PLCopen XML usa relógio do sistema em creationDateTime"]
fn plcopen_export_is_deterministic() -> Result<()> {
    let profile = Profile::builtin("siemens")?;
    let diagram = "NO(I0.0) COIL(Q0.0)".parse()?;
    let first = export_xml(&diagram, &profile, &Tags::new())?;
    std::thread::sleep(std::time::Duration::from_millis(2));
    let second = export_xml(&diagram, &profile, &Tags::new())?;
    assert_eq!(first, second, "T-8: o mesmo projeto deve gerar o mesmo XML");
    Ok(())
}
