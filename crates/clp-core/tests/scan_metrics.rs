//! Real scan metrics, with a controllable wall clock for deterministic tests.
use clp_core::{
    Layout, Mode, Outcome, PhaseOutcome, Plc, Program, ScanMetrics, ScanPhase, Timing, WallClock,
};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn layout() -> Layout {
    Layout {
        inputs: 1,
        outputs: 1,
        analog_inputs: 0,
        analog_outputs: 0,
        markers: 0,
        words: 0,
        dwords: 0,
        reals: 0,
        times: 0,
        timers: 0,
        counters: 0,
    }
}

fn plc(period_ms: u64) -> Result<Plc> {
    let program = Program {
        networks: Vec::new(),
        main_len: 0,
        routines: Vec::new(),
    };
    Ok(Plc::new(
        &layout(),
        program,
        Timing {
            period_ms,
            resolution_ms: 1,
            watchdog_us: 50_000,
        },
    )?)
}

/// Each call to the wall clock returns an increasing instant. Calling it twice
/// around a scan advances the instant by `step` microseconds.
fn stepping_clock(initial_step: u64) -> (Arc<AtomicU64>, WallClock) {
    let step = Arc::new(AtomicU64::new(initial_step));
    let current = Arc::new(AtomicU64::new(0));
    let step_for_clock = step.clone();
    let clock: WallClock = Box::new(move || {
        current.fetch_add(step_for_clock.load(Ordering::SeqCst), Ordering::SeqCst)
    });
    (step, clock)
}

#[test]
fn metrics_measure_duration_max_jitter_and_overruns() -> Result {
    let (step, clock) = stepping_clock(100);
    let mut plc = plc(10)?;
    plc.set_wall_clock(Some(clock));
    assert!(plc.metrics_enabled());
    plc.set_mode(Mode::Run)?;

    assert!(matches!(plc.scan()?, Outcome::Complete));
    assert_eq!(
        plc.metrics,
        ScanMetrics {
            last_scan_us: 100,
            max_scan_us: 100,
            jitter_us: 0,
            overrun_count: 0,
        }
    );
    assert_eq!(plc.metrics(), plc.metrics);

    step.store(300, Ordering::SeqCst);
    plc.scan()?;
    assert_eq!(
        plc.metrics,
        ScanMetrics {
            last_scan_us: 300,
            max_scan_us: 300,
            jitter_us: 200,
            overrun_count: 0,
        }
    );

    // The configured period is 10 ms = 10_000 us; this scan overruns.
    step.store(20_000, Ordering::SeqCst);
    plc.scan()?;
    assert_eq!(
        plc.metrics,
        ScanMetrics {
            last_scan_us: 20_000,
            max_scan_us: 20_000,
            jitter_us: 19_700,
            overrun_count: 1,
        }
    );

    step.store(25_000, Ordering::SeqCst);
    plc.scan()?;
    assert_eq!(
        plc.metrics,
        ScanMetrics {
            last_scan_us: 25_000,
            max_scan_us: 25_000,
            jitter_us: 5_000,
            overrun_count: 2,
        }
    );

    plc.reset_metrics();
    assert_eq!(plc.metrics, ScanMetrics::default());
    plc.scan()?;
    assert_eq!(
        plc.metrics,
        ScanMetrics {
            last_scan_us: 25_000,
            max_scan_us: 25_000,
            jitter_us: 0,
            overrun_count: 1,
        }
    );

    plc.restart(false);
    assert_eq!(plc.metrics, ScanMetrics::default());
    Ok(())
}

#[test]
fn phase_steps_accumulate_one_scan_and_idle_adds_nothing() -> Result {
    let (_, clock) = stepping_clock(100);
    let mut plc = plc(10)?;
    plc.set_wall_clock(Some(clock));
    assert!(matches!(plc.step_phase()?, PhaseOutcome::Idle));
    assert_eq!(plc.metrics, ScanMetrics::default());

    plc.set_mode(Mode::Run)?;
    assert!(matches!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ReadInputs)
    ));
    assert_eq!(plc.metrics, ScanMetrics::default());
    assert!(matches!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::WriteOutputs)
    ));
    assert_eq!(
        plc.metrics,
        ScanMetrics {
            last_scan_us: 200,
            max_scan_us: 200,
            jitter_us: 0,
            overrun_count: 0,
        }
    );
    Ok(())
}

#[test]
fn disabled_wall_clock_leaves_metrics_zero() -> Result {
    let mut plc = plc(10)?;
    plc.set_wall_clock(None);
    assert!(!plc.metrics_enabled());
    plc.set_mode(Mode::Run)?;
    assert!(matches!(plc.scan()?, Outcome::Complete));
    assert_eq!(plc.metrics, ScanMetrics::default());
    Ok(())
}
