//! Findings from CLP-Tester rounds 1 and 2, kept ignored until the owners fix them.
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
    fn write(&mut self, token: &str, value: Value) -> Result<()> {
        self.plc.memory.write(self.profile.address(token)?, value)?;
        Ok(())
    }
    fn tick(&mut self, inputs: &[bool]) -> Result<()> {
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
#[ignore = "T-1 (dúvida): confirmar contra CODESYS se TP aceita subida no scan de vencimento"]
fn tp_accepts_rising_edge_on_expiry_scan() -> Result<()> {
    let (profile, mut plc) = rig("NO(I0.0) TP(T0, T#25ms)")?;
    let mut trace = Vec::new();
    for bit in [true, false, false, true, true, false, false] {
        tick(&mut plc, &[bit])?;
        trace.push((
            read(&profile, &plc, "T0")?.as_bool()?,
            read(&profile, &plc, "T0.ET")?.as_number() as u64,
        ));
    }
    // IEC 61131-3 keeps ET=PT while IN stays high after expiry; that part is correct.
    // Only the order between expiry and the new rising edge in the same scan is open.
    // A pulse starting at t=30 still has 5 ms left at t=50; only t=60 expires it.
    assert_eq!(
        trace,
        vec![
            (true, 0),
            (true, 10),
            (true, 20),
            (true, 0),
            (true, 10),
            (true, 20),
            (false, 0)
        ],
        "T-1 (dúvida): a subida em t=30 ms deveria iniciar novo pulso depois do vencimento em 25 ms"
    );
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

#[test]
#[ignore = "T-11: PID perde a ação proporcional depois de desabilitar no Manual e voltar em Auto"]
fn pid_reenable_in_auto_matches_auto_without_stale_manual_tracking() -> Result<()> {
    let program = "NO(I0.0) PID(MR0,MR1,2.0,0.0,0.0,I0.1,MR2,MR3)";
    let run = |manual_first: bool| -> Result<Vec<f32>> {
        let mut rig = Rig::new(program)?;
        rig.write("MR0", Value::Real(50.0))?;
        rig.write("MR1", Value::Real(40.0))?;
        rig.write("MR2", Value::Real(30.0))?;
        let auto = !manual_first;
        let schedule = [
            (true, auto),
            (true, auto),
            (true, auto),
            (false, false),
            (true, true),
            (true, true),
            (true, true),
        ];
        let mut trace = Vec::new();
        for (enabled, automatic) in schedule {
            rig.tick(&[enabled, automatic])?;
            trace.push(rig.read("MR3")?.as_number() as f32);
        }
        Ok(trace)
    };
    let auto_only = run(false)?;
    let after_manual = run(true)?;
    assert_eq!(auto_only, [20.0, 20.0, 20.0, 0.0, 20.0, 20.0, 20.0]);
    assert_eq!(
        after_manual,
        [30.0, 30.0, 30.0, 0.0, 20.0, 20.0, 20.0],
        "T-11: ao voltar em Auto, o PID deve calcular 2.0*(50-40)=20 como no caso sem Manual anterior"
    );
    Ok(())
}

#[test]
#[ignore = "T-12: pino de FB chamado TRUE/FALSE é aceito e substitui literais booleanos do corpo"]
fn fb_pin_cannot_be_named_like_a_boolean_literal() -> Result<()> {
    let profile = Profile::builtin("siemens")?;
    let source = "USE(U,F,FALSE)\nFB(F,TRUE)\nNO(TRUE) COIL(Q0.0)\nEND()";
    let Ok(compiled) = compile(&source.parse()?, &profile, &Tags::new()) else {
        // Rejecting the reserved pin name is also a valid fix.
        return Ok(());
    };
    let mut plc = Plc::new(&profile.memory, compiled.program, profile.timing(10))?;
    plc.set_mode(Mode::Run)?;
    assert_eq!(plc.scan()?, Outcome::Complete);
    assert_eq!(
        plc.memory.read(profile.address("Q0.0")?)?,
        Value::Bool(true),
        "T-12: NO(TRUE) deve conduzir; FALSE é o operando real do pino chamado TRUE, não o literal TRUE"
    );
    Ok(())
}

#[test]
#[ignore = "T-13: pino de FB com array não é substituído (Arr[0] fica sem dono)"]
fn fb_pin_accepts_array_element_access() -> Result<()> {
    let profile = Profile::builtin("siemens")?;
    let tags: Tags = [
        ("Data".into(), "ARRAY[0..3] OF INT AT MW0".into()),
        ("Out".into(), "Q0.0".into()),
    ]
    .into();
    let source = "USE(U,F,Data,Out)\nFB(F,Arr,Out)\nMOVE(7,Arr[0])\nEQ(Arr[0],7) COIL(Out)\nEND()";
    let compiled = compile(&source.parse()?, &profile, &tags)?;
    let mut plc = Plc::new(&profile.memory, compiled.program, profile.timing(10))?;
    plc.set_mode(Mode::Run)?;
    assert_eq!(plc.scan()?, Outcome::Complete);
    assert_eq!(plc.memory.read(profile.address("MW0")?)?, Value::Int(7));
    assert_eq!(
        plc.memory.read(profile.address("Q0.0")?)?,
        Value::Bool(true)
    );
    Ok(())
}
