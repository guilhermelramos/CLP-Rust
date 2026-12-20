//! Deterministic calendar clock (`RTC`/`SET_RTC`) through the Ladder compiler.
use clp_core::{Address, Area, DateTime, Mode, Outcome, Plc, ProcessImage, Value};
use clp_ladder::{Access, Error as LadderError, Tags, compile, export_xml};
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

    fn tick(&mut self, input: bool) -> Result<Outcome> {
        self.plc
            .memory
            .set_input(Address::new(Area::Input, 0), Value::Bool(input))?;
        Ok(self.plc.scan()?)
    }
}

fn timestamp_ms() -> Result<u64> {
    Ok(DateTime::from_fields(2026, 3, 29, 1, 59, 59, 0)?.to_epoch_ms()?)
}

#[test]
fn rtc_and_set_rtc_advance_with_the_virtual_clock() -> Result {
    let mut rig = Rig::new(
        "NO($FIRST) SET_RTC(2026, 3, 29, 1, 59, 59)\nNO($ON) RTC(MD0, MD1, MD2, MD3, MD4, MD5, MD6, MT0)",
    )?;
    let start = timestamp_ms()?;
    assert_eq!(rig.tick(false)?, Outcome::Complete);
    let fields = |rig: &Rig| -> Result<Vec<Value>> {
        (0..7)
            .map(|index| rig.read(&format!("MD{index}")))
            .collect()
    };
    assert_eq!(
        fields(&rig)?,
        [
            Value::DInt(2026),
            Value::DInt(3),
            Value::DInt(29),
            Value::DInt(1),
            Value::DInt(59),
            Value::DInt(59),
            Value::DInt(0),
        ]
    );
    assert_eq!(rig.read("MT0")?, Value::Time(start));
    assert_eq!(rig.plc.rtc_ms(), start + 10);

    for _ in 2..=101 {
        assert_eq!(rig.tick(false)?, Outcome::Complete);
    }
    // Scan 101 executes at elapsed 1000 ms: 01:59:59 -> 02:00:00, same Sunday.
    assert_eq!(
        fields(&rig)?,
        [
            Value::DInt(2026),
            Value::DInt(3),
            Value::DInt(29),
            Value::DInt(2),
            Value::DInt(0),
            Value::DInt(0),
            Value::DInt(0),
        ]
    );
    assert_eq!(rig.read("MT0")?, Value::Time(start + 1_000));
    assert_eq!(rig.plc.rtc_ms(), start + 1_010);
    let calendar = rig.plc.rtc_datetime();
    assert_eq!((calendar.hour, calendar.minute, calendar.second), (2, 0, 0));
    Ok(())
}

#[test]
fn set_rtc_validates_the_date_and_faults_with_a_clear_message() -> Result {
    let mut rig = Rig::new("NO($ON) SET_RTC(2023, 2, 29, 12, 0, 0)")?;
    let error = rig
        .tick(false)
        .err()
        .ok_or("invalid date should fault the scan")?;
    let message = error.to_string();
    assert!(message.contains("SET_RTC"), "{message}");
    assert!(message.contains("29"), "{message}");
    assert!(message.contains("28"), "{message}");
    assert_eq!(rig.plc.mode(), Mode::Stop);
    assert!(
        rig.plc
            .fault()
            .is_some_and(|fault| fault.contains("SET_RTC"))
    );
    assert_eq!(rig.plc.rtc_ms(), 0);

    let mut year = Rig::new("NO($ON) SET_RTC(1969, 12, 31, 23, 59, 59)")?;
    let message = year
        .tick(false)
        .err()
        .ok_or("year before 1970 should fault")?
        .to_string();
    assert!(message.contains("1969"), "{message}");
    Ok(())
}

#[test]
fn snapshot_restore_warm_start_and_restart_handle_the_calendar_clock() -> Result {
    let mut rig = Rig::new(
        "NO(I0.0) SET_RTC(2026, 12, 20, 8, 0, 0)\nNO($ON) RTC(MD0, MD1, MD2, MD3, MD4, MD5, MD6, MT0)",
    )?;
    // Only the first scan sets the clock; later scans merely read it.
    assert_eq!(rig.tick(true)?, Outcome::Complete);
    assert_eq!(rig.tick(false)?, Outcome::Complete);
    let base = rig.plc.rtc_ms();
    let saved = rig.plc.snapshot();

    for _ in 0..5 {
        assert_eq!(rig.tick(false)?, Outcome::Complete);
    }
    assert_eq!(rig.plc.rtc_ms(), base + 50);
    rig.plc.restore(&saved)?;
    assert_eq!(rig.plc.rtc_ms(), base);

    rig.plc.warm_start();
    assert_eq!(rig.plc.rtc_ms(), base);
    assert_eq!(rig.tick(false)?, Outcome::Complete);
    assert_eq!(rig.read("MT0")?, Value::Time(base));
    assert_eq!(rig.plc.rtc_ms(), base + 10);

    rig.plc.restart(true);
    assert_eq!(rig.plc.rtc_ms(), 0);
    assert_eq!(rig.read("MT0")?, Value::Time(0));
    rig.plc.set_mode(Mode::Run)?;
    assert_eq!(rig.tick(false)?, Outcome::Complete);
    assert_eq!(rig.read("MD0")?, Value::DInt(1970));
    assert_eq!(rig.read("MD1")?, Value::DInt(1));
    assert_eq!(rig.read("MD2")?, Value::DInt(1));
    assert_eq!(rig.read("MT0")?, Value::Time(0));
    Ok(())
}

#[test]
fn every_profile_accepts_rtc_and_set_rtc_and_plcopen_reports_them() -> Result {
    for (id, _) in clp_profiles::BUILTINS {
        let profile = Profile::builtin(id)?;
        assert!(profile.instructions.contains("RTC"), "{id}");
        assert!(profile.instructions.contains("SET_RTC"), "{id}");
        let mut local = Tags::new();
        for index in 0..7 {
            local.insert(
                format!("F{index}"),
                profile.format(Address::new(Area::Word, index)),
            );
        }
        local.insert("STAMP".into(), profile.format(Address::new(Area::Time, 0)));
        let diagram =
            "NO($ON) SET_RTC(2026, 3, 29, 1, 59, 59)\nNO($ON) RTC(F0, F1, F2, F3, F4, F5, F6, STAMP)"
                .parse()?;
        compile(&diagram, &profile, &local)?;
    }

    let siemens = Profile::builtin("siemens")?;
    for (program, expected) in [
        ("NO($ON) SET_RTC(2026, 3, 29, 1, 59, 59)", "SET_RTC"),
        ("NO($ON) RTC(MD0, MD1, MD2, MD3, MD4, MD5, MD6)", "RTC"),
    ] {
        let result = export_xml(&program.parse()?, &siemens, &Tags::new());
        match result {
            Err(LadderError::Export(message)) => {
                assert!(message.contains(expected), "{message}");
                assert!(message.contains("sem tradução portátil"), "{message}");
            }
            other => return Err(format!("{expected}: esperado erro de export: {other:?}").into()),
        }
    }
    Ok(())
}

#[test]
fn xref_marks_rtc_destinations_as_writes_and_clock_setters_as_reads() -> Result {
    let profile = Profile::builtin("siemens")?;
    let compiled = compile(
        &"SET_RTC(MW10, MW11, MW12, MW13, MW14, MW15)\nRTC(MD0, MD1, MD2, MD3, MD4, MD5, MD6, MT0)"
            .parse()?,
        &profile,
        &Tags::new(),
    )?;
    for index in 0..7 {
        let destination = Address::new(Area::DWord, index);
        assert!(
            compiled
                .references
                .rungs(destination, Access::Write)
                .contains(&1),
            "{destination:?} write"
        );
    }
    assert!(
        compiled
            .references
            .writers(Address::new(Area::Time, 0))
            .contains(&1)
    );
    for index in 10..16 {
        let source = Address::new(Area::Word, index);
        assert!(compiled.references.writers(source).is_empty());
        assert!(compiled.references.readers(source).contains(&0));
    }
    Ok(())
}

#[test]
fn invalid_rtc_and_set_rtc_operands_are_rejected_at_compile_time() -> Result {
    let profile = Profile::builtin("siemens")?;
    for (program, needle) in [
        ("NO($ON) RTC(MD0)", "RTC espera"),
        (
            "NO($ON) RTC(MR0, MD1, MD2, MD3, MD4, MD5, MD6)",
            "INT ou DINT",
        ),
        (
            "NO($ON) RTC(MD0, MD1, MD2, MD3, MD4, MD5, MD6, MR0)",
            "Esperado Time",
        ),
        ("NO($ON) SET_RTC(2026, 1, 1, 0, 0, TRUE)", "INT ou DINT"),
        ("NO($ON) SET_RTC(2026, 1, 1, 0, 0)", "SET_RTC espera"),
    ] {
        let result = compile(&program.parse()?, &profile, &Tags::new());
        let message = result
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
        assert!(message.contains(needle), "{program}: {message}");
    }
    Ok(())
}
