//! F1 criterion: 10,000 headless PLC cycles must fit in less than 50 ms in release.
use clp_core::{Address, Area, Mode, Outcome, Plc, Value};
use clp_ladder::{Tags, compile};
use clp_profiles::Profile;
use std::time::{Duration, Instant};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

#[test]
fn ten_thousand_headless_scans_fit_the_release_budget() -> Result {
    let profile = Profile::builtin("siemens")?;
    let source = "NO(I0.0) COIL(Q0.0)\nNO(Q0.0) COIL(Q0.1)\nNO(I0.1) TON(T0, T#50ms)";
    let compiled = compile(&source.parse()?, &profile, &Tags::new())?;
    let mut plc = Plc::new(&profile.memory, compiled.program, profile.timing(10))?;
    plc.set_mode(Mode::Run)?;
    let input = Address::new(Area::Input, 0);
    let other = Address::new(Area::Input, 1);

    let started = Instant::now();
    for i in 0..10_000_u64 {
        plc.memory.set_input(input, Value::Bool(i % 7 == 0))?;
        plc.memory.set_input(other, Value::Bool(i % 3 == 0))?;
        if !matches!(plc.scan()?, Outcome::Complete) {
            return Err("headless scan did not complete".into());
        }
    }
    let elapsed = started.elapsed();
    println!("10.000 ciclos headless: {elapsed:?}");
    assert_eq!(plc.clock.scans, 10_000);
    if !cfg!(debug_assertions) {
        assert!(
            elapsed < Duration::from_millis(50),
            "10.000 scans headless levaram {elapsed:?}, acima do limite de 50 ms"
        );
    }
    Ok(())
}
