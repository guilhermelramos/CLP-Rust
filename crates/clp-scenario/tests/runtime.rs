//! F1: dedicated desktop runtime thread, commands, latest-frame buffer and live pacing.
#![cfg(not(target_arch = "wasm32"))]
use clp_core::{Address, Area, Mode, ScanMetrics, ScanPhase, Speed, Value};
use clp_scenario::runtime::{
    FrameSnapshot, RuntimeCommand, RuntimeError, RuntimeEvent, RuntimeHandle,
};
use clp_scenario::{
    AlarmConfig, AlarmEventKind, AlarmPriority, ContactForm, DiagnosticCode, IoElement, IoKind,
    Project, Simulation,
};
use std::{
    error::Error,
    sync::Arc,
    time::{Duration, Instant},
};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const START: IoKind = IoKind::Button {
    form: ContactForm::NormallyOpen,
    latching: false,
};

fn project() -> Result<Project> {
    let mut project = Project::free("Runtime", "siemens")?;
    project.add_io(IoElement::new("start", START))?;
    project.add_io(IoElement::new("lamp0", IoKind::Lamp))?;
    project.add_io(IoElement::new("lamp1", IoKind::Lamp))?;
    project.program = "NO(START) COIL(LAMP0)".parse()?;
    Ok(project)
}

fn wait_for(
    runtime: &RuntimeHandle,
    mut done: impl FnMut(&FrameSnapshot) -> bool,
) -> Result<Arc<FrameSnapshot>> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let frame = runtime.latest();
        if done(&frame) {
            return Ok(frame);
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "timeout waiting for the runtime: seq {} mode {:?} scans {} phase {:?}",
                frame.sequence, frame.mode, frame.clock.scans, frame.phase
            )
            .into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn runtime_commands_publish_forces_metrics_and_hot_swap() -> Result<()> {
    let project = project()?;
    let runtime = RuntimeHandle::spawn(&project)?;
    let probe = Simulation::new(&project)?;
    let start = probe.profile.address("I0.0")?;
    let lamp0 = probe.profile.address("Q0.0")?;
    let lamp1 = probe.profile.address("Q0.1")?;

    let initial = runtime.latest();
    assert_eq!(initial.sequence, 0);
    assert_eq!(initial.mode, Mode::Stop);
    assert_eq!(initial.metrics, ScanMetrics::default());
    assert_eq!(initial.period_ms, 10);
    assert!(initial.powered);
    assert_eq!(initial.forced_count(), 0);
    assert_eq!(initial.signal("lamp0")?, Value::Bool(false));
    assert_eq!(initial.snapshot.clock().scans, 0);

    runtime.send(RuntimeCommand::SetSpeed(Speed::Paused))?;
    runtime.send(RuntimeCommand::SetMode(Mode::Run))?;
    let frame = wait_for(&runtime, |frame| frame.mode == Mode::Run)?;
    assert_eq!(frame.clock.scans, 0);

    // An output force overrides the field and the plant before any scan.
    runtime.send(RuntimeCommand::Force(lamp0, Some(Value::Bool(true))))?;
    let frame = wait_for(&runtime, |frame| {
        frame.forced(lamp0) == Some(Value::Bool(true))
    })?;
    assert_eq!(frame.effective(lamp0)?, Value::Bool(true));
    assert_eq!(frame.signal("lamp0")?, Value::Bool(true));
    assert_eq!(frame.forced_count(), 1);
    assert_eq!(frame.active_forces(), vec![(lamp0, Value::Bool(true))]);
    assert_eq!(frame.clock.scans, 0);

    // A forced input feeds the IR; the output force stays in the field.
    runtime.send(RuntimeCommand::Force(start, Some(Value::Bool(true))))?;
    wait_for(&runtime, |frame| {
        frame.forced(start) == Some(Value::Bool(true))
    })?;
    runtime.send(RuntimeCommand::Step)?;
    let frame = wait_for(&runtime, |frame| frame.clock.scans == 1)?;
    assert_eq!(frame.snapshot.memory().image(lamp0)?, Value::Bool(true));
    assert!(frame.metrics.last_scan_us > 0);
    assert!(frame.metrics.max_scan_us >= frame.metrics.last_scan_us);
    assert_eq!(frame.metrics.jitter_us, 0);
    assert_eq!(frame.next_scan_ms, 10);

    runtime.send(RuntimeCommand::ClearForces)?;
    let frame = wait_for(&runtime, |frame| frame.forced_count() == 0)?;
    assert!(frame.active_forces().is_empty());
    runtime.send(RuntimeCommand::Step)?;
    let frame = wait_for(&runtime, |frame| frame.clock.scans == 2)?;
    assert_eq!(frame.snapshot.memory().image(lamp0)?, Value::Bool(false));
    assert_eq!(frame.signal("lamp0")?, Value::Bool(false));

    // Hot-swap keeps the plant and takes effect on the next scan.
    let mut updated = project.clone();
    updated.program = "NO(START) COIL(LAMP1)".parse()?;
    runtime.send(RuntimeCommand::HotSwap(Box::new(updated)))?;
    runtime.send(RuntimeCommand::Force(start, Some(Value::Bool(true))))?;
    runtime.send(RuntimeCommand::Step)?;
    let frame = wait_for(&runtime, |frame| frame.clock.scans == 3)?;
    assert_eq!(frame.snapshot.memory().image(lamp1)?, Value::Bool(true));
    assert_eq!(frame.signal("lamp1")?, Value::Bool(true));

    // Invalid commands are reported without touching the engine state.
    runtime.send(RuntimeCommand::Force(
        Address::new(Area::Marker, 0),
        Some(Value::Bool(true)),
    ))?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut events = Vec::new();
    while events.is_empty() && Instant::now() < deadline {
        events = runtime.drain_events();
        if events.is_empty() {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    assert!(
        matches!(events.first(), Some(RuntimeEvent::Error(_))),
        "{events:?}"
    );
    assert_eq!(runtime.latest().clock.scans, 3);
    Ok(())
}

#[test]
fn runtime_force_table_commands_record_enable_reason_and_clear() -> Result<()> {
    let project = project()?;
    let runtime = RuntimeHandle::spawn(&project)?;
    let probe = Simulation::new(&project)?;
    let start = probe.profile.address("I0.0")?;
    let lamp0 = probe.profile.address("Q0.0")?;
    runtime.send(RuntimeCommand::SetSpeed(Speed::Paused))?;

    runtime.send(RuntimeCommand::ForceWithReason(
        lamp0,
        Some(Value::Bool(true)),
        "Comissionamento".into(),
    ))?;
    let frame = wait_for(&runtime, |frame| {
        frame.forced(lamp0) == Some(Value::Bool(true))
    })?;
    let entry = frame
        .force_table
        .iter()
        .find(|entry| entry.address == lamp0)
        .ok_or("missing force row")?;
    assert_eq!(entry.reason, "Comissionamento");
    assert_eq!(entry.value, Value::Bool(true));
    assert!(entry.enabled);
    assert_eq!(frame.force_entries().len(), 1);

    runtime.send(RuntimeCommand::SetForceEnabled(lamp0, false))?;
    let frame = wait_for(&runtime, |frame| {
        frame.forced(lamp0).is_none()
            && frame
                .force_table
                .iter()
                .any(|entry| entry.address == lamp0 && !entry.enabled)
    })?;
    assert_eq!(frame.forced_count(), 0);
    assert_eq!(frame.effective(lamp0)?, Value::Bool(false));

    runtime.send(RuntimeCommand::SetAllForcesEnabled(true))?;
    let frame = wait_for(&runtime, |frame| {
        frame.forced(lamp0) == Some(Value::Bool(true))
    })?;
    assert!(frame.force_table.iter().all(|entry| entry.enabled));

    runtime.send(RuntimeCommand::SetForceReason(
        lamp0,
        "Sensor travado".into(),
    ))?;
    let frame = wait_for(&runtime, |frame| {
        frame
            .force_table
            .iter()
            .any(|entry| entry.address == lamp0 && entry.reason == "Sensor travado")
    })?;
    assert_eq!(frame.force_table[0].reason, "Sensor travado");

    runtime.send(RuntimeCommand::ForceWithReason(
        start,
        Some(Value::Bool(true)),
        String::new(),
    ))?;
    let frame = wait_for(&runtime, |frame| frame.forced(start).is_some())?;
    assert_eq!(
        frame
            .force_table
            .iter()
            .find(|entry| entry.address == start)
            .map(|entry| entry.reason.as_str()),
        Some("Manual")
    );

    runtime.send(RuntimeCommand::ClearForces)?;
    let frame = wait_for(&runtime, |frame| {
        frame.forced_count() == 0 && frame.force_table.is_empty()
    })?;
    assert!(frame.force_entries().is_empty());
    assert_eq!(frame.forced(lamp0), None);
    Ok(())
}

#[test]
fn runtime_download_requires_stop_and_swaps_program() -> Result<()> {
    let project = project()?;
    let runtime = RuntimeHandle::spawn(&project)?;
    let probe = Simulation::new(&project)?;
    let start = probe.profile.address("I0.0")?;
    let lamp0 = probe.profile.address("Q0.0")?;
    let lamp1 = probe.profile.address("Q0.1")?;
    let mut updated = project.clone();
    updated.program = "NO(START) COIL(LAMP1)".parse()?;

    runtime.send(RuntimeCommand::SetSpeed(Speed::Paused))?;
    runtime.send(RuntimeCommand::SetMode(Mode::Run))?;
    wait_for(&runtime, |frame| frame.mode == Mode::Run)?;
    runtime.send(RuntimeCommand::Download(Box::new(updated.clone())))?;
    runtime.send(RuntimeCommand::SetMode(Mode::Stop))?;
    wait_for(&runtime, |frame| frame.mode == Mode::Stop)?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut events = Vec::new();
    while events.is_empty() && Instant::now() < deadline {
        events = runtime.drain_events();
        if events.is_empty() {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    assert!(
        events.iter().any(|event| matches!(event, RuntimeEvent::Error(message) if message.contains("Download recusado"))),
        "{events:?}"
    );

    runtime.send(RuntimeCommand::Download(Box::new(updated)))?;
    runtime.send(RuntimeCommand::SetMode(Mode::Run))?;
    wait_for(&runtime, |frame| frame.mode == Mode::Run)?;
    runtime.send(RuntimeCommand::Force(start, Some(Value::Bool(true))))?;
    runtime.send(RuntimeCommand::Step)?;
    let frame = wait_for(&runtime, |frame| {
        frame.clock.scans == 1 && frame.effective(lamp1).ok() == Some(Value::Bool(true))
    })?;
    assert_eq!(frame.effective(lamp0)?, Value::Bool(false));
    assert_eq!(frame.mode, Mode::Run);
    Ok(())
}

#[test]
fn runtime_step_phase_and_restart_keep_force_semantics() -> Result<()> {
    let project = project()?;
    let runtime = RuntimeHandle::spawn(&project)?;
    let probe = Simulation::new(&project)?;
    let lamp0 = probe.profile.address("Q0.0")?;

    runtime.send(RuntimeCommand::SetSpeed(Speed::Paused))?;

    // Phase stepping enters RUN from STOP by itself.
    runtime.send(RuntimeCommand::StepPhase)?;
    let frame = wait_for(&runtime, |frame| frame.phase == Some(ScanPhase::ReadInputs))?;
    assert!(frame.phase_active);
    assert_eq!(frame.clock.scans, 0);
    assert_eq!(frame.next_scan_ms, 0);

    runtime.send(RuntimeCommand::StepPhase)?;
    let frame = wait_for(&runtime, |frame| {
        frame.phase == Some(ScanPhase::ExecuteRung(0))
    })?;
    assert_eq!(frame.clock.scans, 0);

    runtime.send(RuntimeCommand::StepPhase)?;
    let frame = wait_for(&runtime, |frame| {
        frame.phase == Some(ScanPhase::WriteOutputs)
    })?;
    assert!(!frame.phase_active);
    assert_eq!(frame.clock.scans, 1);
    assert_eq!(frame.clock.now_ms, 10);
    assert_eq!(frame.next_scan_ms, 10);
    assert!(frame.metrics.last_scan_us > 0);

    runtime.send(RuntimeCommand::Force(lamp0, Some(Value::Bool(true))))?;
    wait_for(&runtime, |frame| frame.forced(lamp0).is_some())?;
    runtime.send(RuntimeCommand::Restart { cold: false })?;
    let frame = wait_for(&runtime, |frame| {
        frame.mode == Mode::Stop && frame.clock.scans == 0
    })?;
    assert_eq!(frame.forced(lamp0), Some(Value::Bool(true)));
    assert_eq!(frame.now_ms, 0);
    assert_eq!(frame.next_scan_ms, 0);

    runtime.send(RuntimeCommand::Restart { cold: true })?;
    let frame = wait_for(&runtime, |frame| frame.forced(lamp0).is_none())?;
    assert_eq!(frame.forced_count(), 0);
    assert_eq!(frame.mode, Mode::Stop);
    Ok(())
}

#[test]
fn runtime_live_mode_keeps_the_scan_period_with_metrics_and_forces() -> Result<()> {
    let project = project()?;
    let runtime = RuntimeHandle::spawn(&project)?;
    let probe = Simulation::new(&project)?;
    let lamp0 = probe.profile.address("Q0.0")?;

    let started = Instant::now();
    runtime.send(RuntimeCommand::SetMode(Mode::Run))?;
    wait_for(&runtime, |frame| frame.clock.scans >= 5)?;
    let elapsed = started.elapsed();
    assert!(
        elapsed >= Duration::from_millis(25),
        "5 scans at 10 ms took only {elapsed:?}"
    );
    assert!(
        elapsed < Duration::from_secs(3),
        "live scans stalled: {elapsed:?}"
    );

    runtime.send(RuntimeCommand::Force(lamp0, Some(Value::Bool(true))))?;
    let frame = wait_for(&runtime, |frame| {
        frame.forced(lamp0) == Some(Value::Bool(true))
            && frame.signal("lamp0").ok() == Some(Value::Bool(true))
    })?;
    let scans = frame.clock.scans;
    let frame = wait_for(&runtime, |frame| frame.clock.scans > scans)?;
    assert_eq!(frame.signal("lamp0")?, Value::Bool(true));
    assert!(frame.metrics.last_scan_us > 0);
    assert!(frame.metrics.max_scan_us >= frame.metrics.last_scan_us);

    runtime.send(RuntimeCommand::SetSpeed(Speed::Paused))?;
    std::thread::sleep(Duration::from_millis(30));
    let first = runtime.latest();
    std::thread::sleep(Duration::from_millis(40));
    let second = runtime.latest();
    assert_eq!(first.clock.scans, second.clock.scans);
    assert_eq!(second.signal("lamp0")?, Value::Bool(true));

    runtime.send(RuntimeCommand::ClearForces)?;
    let frame = wait_for(&runtime, |frame| frame.forced_count() == 0)?;
    assert_eq!(frame.signal("lamp0")?, Value::Bool(false));
    Ok(())
}

#[test]
fn runtime_breakpoint_pauses_automatic_scans_until_resumed() -> Result<()> {
    let mut project = project()?;
    project.program = "NO(START) COIL(LAMP0)\nNO(START) COIL(LAMP1)".parse()?;
    let runtime = RuntimeHandle::spawn(&project)?;
    let probe = Simulation::new(&project)?;
    let start = probe.profile.address("I0.0")?;
    let lamp1 = probe.profile.address("Q0.1")?;

    runtime.send(RuntimeCommand::Force(start, Some(Value::Bool(true))))?;
    runtime.send(RuntimeCommand::SetBreakpoints([1].into_iter().collect()))?;
    runtime.send(RuntimeCommand::SetMode(Mode::Run))?;

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut events = Vec::new();
    while events.is_empty() && Instant::now() < deadline {
        events = runtime.drain_events();
        if events.is_empty() {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    assert!(
        matches!(events.first(), Some(RuntimeEvent::Breakpoint(1))),
        "{events:?}"
    );
    let paused = runtime.latest();
    assert_eq!(paused.clock.scans, 0);
    assert_eq!(paused.mode, Mode::Run);

    runtime.send(RuntimeCommand::SetMode(Mode::Run))?;
    let frame = wait_for(&runtime, |frame| frame.clock.scans >= 1)?;
    assert_eq!(frame.snapshot.memory().image(lamp1)?, Value::Bool(true));
    assert_eq!(frame.signal("lamp1")?, Value::Bool(true));
    Ok(())
}

#[test]
fn runtime_refused_download_keeps_breakpoint_halt() -> Result<()> {
    let mut project = project()?;
    project.program = "NO(START) COIL(LAMP0)\nNO(START) COIL(LAMP1)".parse()?;
    let runtime = RuntimeHandle::spawn(&project)?;
    let mut updated = project.clone();
    updated.program = "NO(START) COIL(LAMP1)".parse()?;

    runtime.send(RuntimeCommand::Force(
        Simulation::new(&project)?.profile.address("I0.0")?,
        Some(Value::Bool(true)),
    ))?;
    runtime.send(RuntimeCommand::SetBreakpoints([1].into_iter().collect()))?;
    runtime.send(RuntimeCommand::SetMode(Mode::Run))?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut events = Vec::new();
    while events.is_empty() && Instant::now() < deadline {
        events = runtime.drain_events();
        if events.is_empty() {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    assert!(
        matches!(events.first(), Some(RuntimeEvent::Breakpoint(1))),
        "{events:?}"
    );

    // Clear the breakpoint without closing the halted state, then try a download in RUN.
    runtime.send(RuntimeCommand::SetBreakpoints(Default::default()))?;
    runtime.send(RuntimeCommand::Download(Box::new(updated.clone())))?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut refused = false;
    while !refused && Instant::now() < deadline {
        for event in runtime.drain_events() {
            if matches!(&event, RuntimeEvent::Error(message) if message.contains("Download recusado"))
            {
                refused = true;
            }
        }
        if !refused {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    assert!(refused, "refused download event not reported");
    std::thread::sleep(Duration::from_millis(150));
    let frame = runtime.latest();
    assert_eq!(frame.mode, Mode::Run);
    assert_eq!(frame.clock.scans, 0, "refused download resumed the scans");
    assert!(
        !runtime
            .drain_events()
            .iter()
            .any(|event| matches!(event, RuntimeEvent::Breakpoint(_))),
        "refused download cleared the breakpoint halt"
    );

    // An accepted download clears the halt and the new program runs on the next RUN.
    runtime.send(RuntimeCommand::SetMode(Mode::Stop))?;
    runtime.send(RuntimeCommand::Download(Box::new(updated)))?;
    let frame = wait_for(&runtime, |frame| frame.mode == Mode::Stop)?;
    assert_eq!(frame.snapshot.clock().scans, 0);
    runtime.send(RuntimeCommand::SetMode(Mode::Run))?;
    let frame = wait_for(&runtime, |frame| frame.clock.scans >= 1)?;
    assert_eq!(frame.mode, Mode::Run);
    Ok(())
}

#[test]
fn runtime_publishes_alarm_state_and_acknowledgement() -> Result<()> {
    let mut project = project()?;
    project.alarms.push(AlarmConfig {
        name: "Saída ligada".into(),
        message: "Lâmpada comandada".into(),
        priority: AlarmPriority::High,
        tag: "Q0.0".into(),
    });
    let runtime = RuntimeHandle::spawn(&project)?;
    let probe = Simulation::new(&project)?;
    let start = probe.profile.address("I0.0")?;

    runtime.send(RuntimeCommand::SetSpeed(Speed::Paused))?;
    runtime.send(RuntimeCommand::Force(start, Some(Value::Bool(true))))?;
    runtime.send(RuntimeCommand::SetMode(Mode::Run))?;
    runtime.send(RuntimeCommand::Step)?;
    let frame = wait_for(&runtime, |frame| {
        frame.alarms.active_count() == 1 && frame.alarms.unacknowledged_count() == 1
    })?;
    assert_eq!(frame.alarms.rows[0].name, "Saída ligada");
    assert_eq!(frame.alarms.rows[0].priority, AlarmPriority::High);
    assert_eq!(frame.alarms.history.len(), 1);
    assert_eq!(frame.alarms.history[0].kind, AlarmEventKind::Activated);
    assert!(
        frame
            .diagnostics
            .events
            .iter()
            .any(|event| event.code == DiagnosticCode::AlarmActivated)
    );

    runtime.send(RuntimeCommand::AckAlarm("Saída ligada".into()))?;
    let frame = wait_for(&runtime, |frame| frame.alarms.unacknowledged_count() == 0)?;
    assert!(frame.alarms.rows[0].active);
    assert_eq!(frame.alarms.history.len(), 2);
    assert_eq!(frame.alarms.history[1].kind, AlarmEventKind::Acknowledged);
    assert!(
        frame
            .diagnostics
            .events
            .iter()
            .any(|event| event.code == DiagnosticCode::AlarmAcknowledged)
    );

    runtime.send(RuntimeCommand::Force(start, None))?;
    runtime.send(RuntimeCommand::Step)?;
    let frame = wait_for(&runtime, |frame| frame.alarms.active_count() == 0)?;
    assert_eq!(frame.alarms.rows[0].state_label(), "Normal");
    assert_eq!(frame.alarms.history.len(), 3);
    assert_eq!(frame.alarms.history[2].kind, AlarmEventKind::Cleared);
    assert!(
        frame
            .diagnostics
            .events
            .iter()
            .any(|event| event.code == DiagnosticCode::AlarmCleared)
    );
    Ok(())
}

#[test]
fn runtime_refuses_commands_after_shutdown() -> Result<()> {
    let project = project()?;
    let runtime = RuntimeHandle::spawn(&project)?;
    runtime.send(RuntimeCommand::Shutdown)?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match runtime.send(RuntimeCommand::SetSpeed(Speed::Paused)) {
            Err(RuntimeError::Closed) => break,
            Ok(()) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(1)),
            other => return Err(format!("unexpected send result: {other:?}").into()),
        }
    }
    assert_eq!(runtime.latest().mode, Mode::Stop);
    Ok(())
}
