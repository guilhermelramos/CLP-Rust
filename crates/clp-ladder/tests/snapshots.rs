//! Complete PLC snapshots, deterministic restore and periodic history.
use clp_core::{
    Address, Area, Clock, Mode, Outcome, Plc, ProcessImage, Snapshot, SnapshotHistory, Timing,
    Value,
};
use clp_ladder::{Tags, compile};
use clp_profiles::Profile;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const RICH: &str = "\
NO(I0.0) TON(T0, T#100ms)
NO(T0) COIL(Q0.0)
P(I0.1) COIL(Q0.1)
NO(I0.2) CTU(C0, 2)
NO(C0) COIL(Q0.2)
NO(I0.4) RTO(T1, T#200ms)
NO(I0.0) ADD(MW0, 1, MW0)
NO(I0.0) PID(AI0, AI0, 1.0, 0.1, 0.01, I0.3, 50.0, MR0)";

fn at(area: Area, index: usize) -> Address {
    Address::new(area, index)
}

fn loaded(source: &str) -> Result<Plc> {
    let p = Profile::builtin("siemens")?;
    let compiled = compile(&source.parse()?, &p, &Tags::new())?;
    Ok(Plc::new(&p.memory, compiled.program, p.timing(10))?)
}

fn rich() -> Result<Plc> {
    loaded(RICH)
}

fn apply_inputs(plc: &mut Plc, i: usize) -> Result {
    plc.memory
        .set_input(at(Area::Input, 0), Value::Bool(!i.is_multiple_of(3)))?;
    plc.memory
        .set_input(at(Area::Input, 1), Value::Bool(i.is_multiple_of(2)))?;
    plc.memory
        .set_input(at(Area::Input, 2), Value::Bool(i % 5 < 2))?;
    plc.memory
        .set_input(at(Area::Input, 3), Value::Bool(i % 4 < 2))?;
    plc.memory
        .set_input(at(Area::Input, 4), Value::Bool(i % 6 < 3))?;
    plc.memory
        .set_input(at(Area::AnalogInput, 0), Value::Real((i % 7) as f32 * 8.0))?;
    Ok(())
}

#[test]
fn snapshot_restores_memory_forcing_timers_and_retention() -> Result {
    let mut plc = rich()?;
    let saved_word = at(Area::Word, 5);
    let motor = at(Area::Output, 0);
    plc.memory.retain(saved_word, true)?;
    plc.memory.write(saved_word, Value::Int(42))?;
    plc.set_mode(Mode::Run)?;

    // Scan 1 at t=0: rising edge on I0.1, first count on I0.2.
    plc.memory
        .set_input(at(Area::Input, 0), Value::Bool(true))?;
    plc.memory
        .set_input(at(Area::Input, 1), Value::Bool(true))?;
    plc.memory
        .set_input(at(Area::Input, 2), Value::Bool(true))?;
    plc.memory
        .set_input(at(Area::Input, 4), Value::Bool(true))?;
    plc.scan()?;
    // Scan 2 at t=10: edge off, counter low, timer running.
    plc.memory
        .set_input(at(Area::Input, 1), Value::Bool(false))?;
    plc.memory
        .set_input(at(Area::Input, 2), Value::Bool(false))?;
    plc.scan()?;
    // Scan 3 at t=20: second rising edge reaches PV, timer at 20 ms.
    plc.memory
        .set_input(at(Area::Input, 2), Value::Bool(true))?;
    plc.scan()?;
    plc.memory.force(motor, Some(Value::Bool(true)))?;

    let saved = plc.snapshot();
    assert_eq!(saved, plc.snapshot());
    assert_eq!(
        saved.clock(),
        Clock {
            now_ms: 30,
            scans: 3
        }
    );
    assert_eq!(saved.mode(), Mode::Run);
    assert!(!saved.paused());
    assert_eq!(saved.fault(), None);
    assert_eq!(saved.read(at(Area::TimerEt, 0))?, Value::Time(20));
    assert_eq!(saved.read(at(Area::TimerEt, 1))?, Value::Time(20));
    assert_eq!(saved.read(at(Area::CounterCv, 0))?, Value::Int(2));
    assert_eq!(saved.read(at(Area::Output, 2))?, Value::Bool(true));
    assert_eq!(saved.read(at(Area::Output, 1))?, Value::Bool(false));
    assert_eq!(saved.read(saved_word)?, Value::Int(42));
    assert_eq!(saved.forced(motor), Some(Value::Bool(true)));
    assert_eq!(
        saved.memory().last_change(motor),
        Some(Clock {
            now_ms: 30,
            scans: 3
        })
    );

    // Move on and change the state in every dimension.
    plc.memory.force(motor, None)?;
    plc.memory.write(saved_word, Value::Int(99))?;
    for i in 3..9 {
        apply_inputs(&mut plc, i)?;
        plc.scan()?;
    }
    assert_ne!(plc.snapshot(), saved);

    plc.restore(&saved)?;
    assert_eq!(plc.snapshot(), saved);
    assert_eq!(plc.clock.now_ms, 30);
    assert_eq!(plc.memory.read(saved_word)?, Value::Int(42));
    assert_eq!(plc.memory.forced(motor), Some(Value::Bool(true)));
    assert_eq!(plc.memory.field(motor)?, Value::Bool(false));

    // The retain flag and force both survived the restore.
    plc.memory.write(saved_word, Value::Int(77))?;
    plc.restart(false);
    assert_eq!(plc.memory.read(saved_word)?, Value::Int(77));
    plc.restart(true);
    assert_eq!(plc.memory.read(saved_word)?, Value::Int(0));
    assert_eq!(plc.memory.forced(motor), None);
    Ok(())
}

#[test]
fn restore_into_fresh_plc_replays_the_same_future() -> Result {
    let mut original = rich()?;
    original.set_mode(Mode::Run)?;
    let mut snapshots = Vec::new();
    for i in 0..30 {
        apply_inputs(&mut original, i)?;
        original.scan()?;
        snapshots.push(original.snapshot());
    }

    let mut replay = rich()?;
    replay.restore(&snapshots[11])?;
    assert_eq!(replay.snapshot(), snapshots[11]);
    for (i, expected) in snapshots.iter().enumerate().skip(12) {
        apply_inputs(&mut replay, i)?;
        replay.scan()?;
        assert_eq!(&replay.snapshot(), expected, "scan {i}");
    }
    Ok(())
}

#[test]
fn restore_rejects_incompatible_program_without_touching_state() -> Result {
    let mut a = rich()?;
    a.set_mode(Mode::Run)?;
    a.scan()?;
    let good = a.snapshot();

    let mut other = loaded("NO(I0.0) COIL(Q0.4)")?;
    other.set_mode(Mode::Run)?;
    other.scan()?;
    let before = other.snapshot();
    assert!(other.restore(&good).is_err());
    assert_eq!(other.snapshot(), before);

    let mut parallel = loaded("{ NO(I0.0) | NO(I0.1) } COIL(Q0.0)")?;
    let mut series = loaded("NO(I0.0) NO(I0.1) COIL(Q0.0)")?;
    parallel.set_mode(Mode::Run)?;
    series.set_mode(Mode::Run)?;
    parallel.scan()?;
    series.scan()?;
    let parallel_snapshot = parallel.snapshot();
    let series_before = series.snapshot();
    assert!(series.restore(&parallel_snapshot).is_err());
    assert_eq!(series.snapshot(), series_before);
    Ok(())
}

#[test]
fn snapshot_keeps_suspended_breakpoint_scan() -> Result {
    let mut plc = loaded("NO(I0.0) COIL(Q0.0)\nNO(I0.1) COIL(Q0.1)\nNO(I0.2) COIL(Q0.2)")?;
    plc.set_mode(Mode::Run)?;
    for index in 0..3 {
        plc.memory
            .set_input(at(Area::Input, index), Value::Bool(true))?;
    }
    plc.breakpoints.insert(1);
    assert_eq!(plc.scan()?, Outcome::Breakpoint(1));
    let saved = plc.snapshot();
    assert!(saved.paused());
    assert_eq!(saved.clock().scans, 0);
    assert_eq!(plc.breakpoint(), Some(1));
    assert_eq!(plc.scan()?, Outcome::Idle);

    assert_eq!(plc.step()?, Outcome::Complete);
    assert_eq!(plc.clock.scans, 1);
    for index in 0..3 {
        assert_eq!(
            plc.memory.field(at(Area::Output, index))?,
            Value::Bool(true)
        );
    }

    plc.restore(&saved)?;
    assert_eq!(plc.snapshot(), saved);
    assert_eq!(plc.breakpoint(), Some(1));
    assert_eq!(plc.step()?, Outcome::Complete);
    assert_eq!(plc.clock.now_ms, 10);
    assert_eq!(plc.clock.scans, 1);
    for index in 0..3 {
        assert_eq!(
            plc.memory.field(at(Area::Output, index))?,
            Value::Bool(true)
        );
    }
    Ok(())
}

#[test]
fn snapshot_keeps_fault_and_stop_mode() -> Result {
    let p = Profile::builtin("siemens")?;
    let timing = Timing {
        period_ms: 10,
        resolution_ms: 1,
        watchdog_us: 1,
    };
    let build = || -> Result<Plc> {
        let compiled = compile(&"NO(I0.0) COIL(Q0.0)".parse()?, &p, &Tags::new())?;
        let mut plc = Plc::new(&p.memory, compiled.program, timing)?;
        plc.set_mode(Mode::Run)?;
        Ok(plc)
    };
    let mut a = build()?;
    assert!(a.scan().is_err());
    let saved = a.snapshot();
    assert_eq!(saved.mode(), Mode::Stop);
    assert!(saved.fault().is_some());

    let mut b = build()?;
    b.restore(&saved)?;
    assert_eq!(b.snapshot(), saved);
    assert_eq!(b.mode(), Mode::Stop);
    assert!(b.fault().is_some());
    assert!(b.set_mode(Mode::Run).is_err());
    Ok(())
}

#[test]
fn history_keeps_every_nth_scan_in_a_bounded_ring() -> Result {
    assert!(SnapshotHistory::new(0, 3).is_err());
    assert!(SnapshotHistory::new(5, 0).is_err());

    let mut plc = loaded("NO(I0.0) TON(T0, T#50ms)\nNO(T0) COIL(Q0.0)\nNO(I0.0) ADD(MW0, 1, MW0)")?;
    plc.set_mode(Mode::Run)?;
    let mut history = SnapshotHistory::new(5, 3)?;
    assert_eq!(history.every(), 5);
    assert_eq!(history.capacity(), 3);
    assert!(history.is_empty());
    assert!(history.capture(&plc));
    assert!(!history.capture(&plc));
    assert_eq!(
        history.at_scan(0).map(Snapshot::clock),
        Some(Clock::default())
    );

    for i in 0..22 {
        plc.memory
            .set_input(at(Area::Input, 0), Value::Bool(i % 3 != 2))?;
        plc.scan()?;
        history.capture(&plc);
    }
    let scans: Vec<u64> = history.snapshots().map(|s| s.clock().scans).collect();
    assert_eq!(scans, [10, 15, 20]);
    assert_eq!(history.len(), 3);
    assert!(history.at_scan(0).is_none());
    assert!(history.at_scan(12).is_none());
    assert_eq!(
        history.latest().map(Snapshot::clock),
        Some(Clock {
            now_ms: 200,
            scans: 20
        })
    );

    let Some(past) = history.at_scan(15).cloned() else {
        return Err("snapshot at scan 15 was dropped".into());
    };
    assert_eq!(
        past.clock(),
        Clock {
            now_ms: 150,
            scans: 15
        }
    );
    plc.restore(&past)?;
    assert_eq!(plc.snapshot(), past);
    assert_eq!(plc.clock.scans, 15);
    assert_eq!(plc.clock.now_ms, 150);
    assert_eq!(
        plc.memory.read(at(Area::Word, 0))?,
        past.read(at(Area::Word, 0))?
    );

    // Rewinding discards future entries instead of duplicating scans.
    assert!(!history.capture(&plc));
    let scans: Vec<u64> = history.snapshots().map(|s| s.clock().scans).collect();
    assert_eq!(scans, [10, 15]);
    for _ in 16..=20 {
        plc.memory
            .set_input(at(Area::Input, 0), Value::Bool(true))?;
        plc.scan()?;
    }
    assert!(history.capture(&plc));
    let scans: Vec<u64> = history.snapshots().map(|s| s.clock().scans).collect();
    assert_eq!(scans, [10, 15, 20]);
    assert_eq!(history.latest(), Some(&plc.snapshot()));
    Ok(())
}

#[test]
fn history_discards_previous_run_after_restart() -> Result {
    let word = at(Area::Word, 0);
    let mut plc = loaded("ADD(MW0, 1, MW0)")?;
    let mut history = SnapshotHistory::new(5, 4)?;
    plc.set_mode(Mode::Run)?;
    assert!(history.capture(&plc));
    for _ in 0..8 {
        plc.scan()?;
        history.capture(&plc);
    }
    let scans: Vec<u64> = history.snapshots().map(|s| s.clock().scans).collect();
    assert_eq!(scans, [0, 5]);
    assert_eq!(
        history.at_scan(0).and_then(|s| s.read(word).ok()),
        Some(Value::Int(0))
    );

    plc.restart(true);
    plc.memory.write(word, Value::Int(100))?;
    plc.set_mode(Mode::Run)?;
    assert!(history.capture(&plc));
    let scans: Vec<u64> = history.snapshots().map(|s| s.clock().scans).collect();
    assert_eq!(scans, [0]);
    assert_eq!(
        history.at_scan(0).and_then(|s| s.read(word).ok()),
        Some(Value::Int(100))
    );
    assert_eq!(history.latest(), Some(&plc.snapshot()));

    for _ in 0..5 {
        plc.scan()?;
    }
    assert!(history.capture(&plc));
    assert_eq!(
        history.at_scan(5).and_then(|s| s.read(word).ok()),
        Some(Value::Int(105))
    );

    // A capture off the sampling grid still notices the new generation.
    plc.restart(false);
    plc.set_mode(Mode::Run)?;
    plc.scan()?;
    assert!(!history.capture(&plc));
    assert!(history.is_empty());
    Ok(())
}
