//! F6: CPU diagnostic buffer — every event source, virtual clock and ring bounds.
use clp_core::{
    Clock, Context, Error as CoreError, Instruction, Mode, Network, Node, Operation, Outcome,
    Program, Value,
};
use clp_scenario::{
    ContactForm, DiagnosticBuffer, DiagnosticClass, DiagnosticCode, DiagnosticOrigin, IoElement,
    IoKind, Project, Simulation,
};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const START: IoKind = IoKind::Button {
    form: ContactForm::NormallyOpen,
    latching: false,
};

fn project() -> Result<Project> {
    let mut project = Project::free("Diagnóstico de CPU", "siemens")?;
    project.add_io(IoElement::new("start", START))?;
    project.add_io(IoElement::new("lamp0", IoKind::Lamp))?;
    project.add_io(IoElement::new("lamp1", IoKind::Lamp))?;
    project.program = "NO(START) COIL(LAMP0)".parse()?;
    Ok(project)
}

fn last_event(sim: &Simulation, code: DiagnosticCode) -> Result<clp_scenario::CpuEvent> {
    sim.diagnostics()
        .events
        .into_iter()
        .rev()
        .find(|event| event.code == code)
        .ok_or_else(|| format!("missing diagnostic {code}").into())
}

#[test]
fn mode_pause_step_and_stop_events_use_the_virtual_clock() -> Result {
    let project = project()?;
    let mut sim = Simulation::new(&project)?;
    assert!(sim.diagnostics().is_empty());
    assert_eq!(sim.backend_name(), "Rust embarcado");
    assert_eq!(
        sim.diagnostic_capacity(),
        DiagnosticBuffer::DEFAULT_CAPACITY
    );

    sim.mode(Mode::Run)?;
    let event = last_event(&sim, DiagnosticCode::Mode)?;
    assert_eq!(event.class, DiagnosticClass::Info);
    assert_eq!(event.clock, Clock::default());
    assert!(event.message.contains("STOP") && event.message.contains("RUN"));
    assert!(event.origin.is_empty());

    sim.tick(false)?;
    let scanned = Clock {
        now_ms: 10,
        scans: 1,
    };
    assert_eq!(sim.clock(), scanned);

    sim.pause();
    let event = last_event(&sim, DiagnosticCode::Pause)?;
    assert_eq!(event.class, DiagnosticClass::Info);
    assert_eq!(event.clock, scanned);
    assert!(event.message.contains("PAUSE"));
    let before_idle = sim.diagnostic_count();
    assert_eq!(sim.tick(false)?, Outcome::Idle);
    assert_eq!(sim.diagnostic_count(), before_idle, "paused scan is idle");

    // Single step while paused runs one scan and records STEP at the clock of
    // the completed scan.
    assert_eq!(sim.tick(true)?, Outcome::Complete);
    let event = last_event(&sim, DiagnosticCode::Step)?;
    assert_eq!(event.class, DiagnosticClass::Info);
    assert_eq!(
        event.clock,
        Clock {
            now_ms: 20,
            scans: 2
        }
    );
    assert!(event.message.contains("STEP"));
    assert!(sim.plc.paused());

    // Explicit RUN resumes from PAUSE and records the transition.
    sim.mode(Mode::Run)?;
    let event = last_event(&sim, DiagnosticCode::Mode)?;
    assert_eq!(event.class, DiagnosticClass::Info);
    assert!(event.message.contains("retomada"), "{}", event.message);
    assert_eq!(
        event.clock,
        Clock {
            now_ms: 20,
            scans: 2
        }
    );

    sim.mode(Mode::Stop)?;
    let event = last_event(&sim, DiagnosticCode::Mode)?;
    assert_eq!(event.class, DiagnosticClass::Info);
    assert!(event.message.contains("RUN") && event.message.contains("STOP"));
    assert_eq!(
        event.clock,
        Clock {
            now_ms: 20,
            scans: 2
        }
    );

    // Repeating the current mode without pause is a no-op.
    let count = sim.diagnostic_count();
    sim.mode(Mode::Stop)?;
    assert_eq!(sim.diagnostic_count(), count);
    Ok(())
}

#[test]
fn single_step_from_stop_records_the_step_and_run_transition() -> Result {
    let project = project()?;
    let mut sim = Simulation::new(&project)?;
    assert_eq!(sim.tick(true)?, Outcome::Complete);
    let events = sim.diagnostics().events;
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].code, DiagnosticCode::Mode);
    assert_eq!(events[0].class, DiagnosticClass::Info);
    assert!(events[0].message.contains("STOP") && events[0].message.contains("RUN"));
    assert_eq!(events[1].code, DiagnosticCode::Step);
    assert_eq!(events[1].class, DiagnosticClass::Info);
    assert_eq!(
        events[1].clock,
        Clock {
            now_ms: 10,
            scans: 1
        }
    );
    assert!(sim.plc.paused());
    Ok(())
}

#[test]
fn watchdog_fault_records_the_network_origin_and_stops_the_plc() -> Result {
    let project = project()?;
    let mut sim = Simulation::new(&project)?;
    sim.plc.timing.watchdog_us = 1;
    sim.mode(Mode::Run)?;
    assert!(sim.tick(false).is_err());
    let event = last_event(&sim, DiagnosticCode::Watchdog)?;
    assert_eq!(event.class, DiagnosticClass::Fault);
    assert_eq!(event.origin.network, Some(0));
    assert_eq!(event.origin.line, None);
    assert!(event.message.contains("Watchdog excedido na rede 1"));
    assert_eq!(
        event.clock,
        Clock::default(),
        "the failed scan did not finish"
    );
    assert_eq!(sim.plc.mode(), Mode::Stop);
    Ok(())
}

struct FaultingInstruction(&'static str);

impl Instruction for FaultingInstruction {
    fn execute(
        &mut self,
        _ctx: &mut Context<'_>,
        _power: bool,
    ) -> std::result::Result<bool, CoreError> {
        Err(CoreError::Invalid(self.0.into()))
    }
}

fn install_fault_program(sim: &mut Simulation, message: &'static str) {
    sim.plc.program = Program {
        networks: vec![Network {
            nodes: vec![Node::new(Operation::Block(Box::new(FaultingInstruction(
                message,
            ))))],
            source: 0,
            powered: false,
            visited: false,
        }],
        main_len: 1,
        routines: Vec::new(),
    };
}

#[test]
fn st_arithmetic_faults_from_203_become_arithmetic_fault_events() -> Result {
    for (source, needles) in [
        (
            "VAR Z : INT; END_VAR Z := 10 / 0;",
            &["Divisão por zero", "DIV"][..],
        ),
        (
            "VAR W : INT; END_VAR W := 32767 + 1;",
            &["Estouro aritmético", "ADD", "INT"][..],
        ),
    ] {
        let mut project = project()?;
        project.st = Some(source.into());
        let mut sim = Simulation::new(&project)?;
        sim.mode(Mode::Run)?;
        assert!(sim.tick(false).is_err());
        let event = last_event(&sim, DiagnosticCode::ArithmeticFault)?;
        assert_eq!(event.class, DiagnosticClass::Fault);
        for needle in needles {
            assert!(event.message.contains(needle), "{}", event.message);
        }
        assert!(event.origin.is_empty());
        assert_eq!(event.clock, Clock::default());
        assert_eq!(sim.plc.mode(), Mode::Stop);
        assert_eq!(
            sim.diagnostics()
                .events
                .iter()
                .filter(|event| event.code == DiagnosticCode::ScanFault)
                .count(),
            0,
            "arithmetic faults must not fall back to ScanFault"
        );
    }
    Ok(())
}

#[test]
fn other_runtime_faults_become_scan_fault_events() -> Result {
    let project = project()?;
    let mut sim = Simulation::new(&project)?;
    install_fault_program(&mut sim, "falha de runtime simulada");
    sim.mode(Mode::Run)?;
    assert!(sim.tick(false).is_err());
    let event = last_event(&sim, DiagnosticCode::ScanFault)?;
    assert_eq!(event.class, DiagnosticClass::Fault);
    assert_eq!(event.message, "falha de runtime simulada");
    assert!(event.origin.is_empty());
    assert_eq!(event.clock, Clock::default());
    assert_eq!(sim.plc.mode(), Mode::Stop);
    Ok(())
}

#[test]
fn ladder_arithmetic_flags_record_warnings_only_on_rising_edges() -> Result {
    for (program, needle) in [
        ("DIV(9,0,MW2)\nNO($DIV0) COIL(LAMP0)", "$DIV0"),
        ("ADD(32767,1,MW0)\nNO($OVERFLOW) COIL(LAMP0)", "$OVERFLOW"),
    ] {
        let mut project = project()?;
        project.program = program.parse()?;
        let mut sim = Simulation::new(&project)?;
        sim.mode(Mode::Run)?;
        sim.tick(false)?;
        let event = last_event(&sim, DiagnosticCode::ArithmeticWarning)?;
        assert_eq!(event.class, DiagnosticClass::Warning);
        assert!(event.message.contains(needle), "{}", event.message);
        assert_eq!(
            event.clock,
            Clock {
                now_ms: 10,
                scans: 1
            }
        );
        assert_eq!(sim.plc.mode(), Mode::Run, "Ladder arithmetic still runs");

        let count = sim.diagnostic_count();
        sim.tick(false)?;
        assert_eq!(
            sim.diagnostic_count(),
            count,
            "a still-set flag is the same occurrence, not a new event"
        );
    }
    Ok(())
}

#[test]
fn scan_overrun_records_a_warning_with_real_duration_and_virtual_clock() -> Result {
    use std::sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    };
    let project = project()?;
    let mut sim = Simulation::new(&project)?;
    let step = Arc::new(AtomicU64::new(120));
    let current = Arc::new(AtomicU64::new(0));
    let step_clock = Arc::clone(&step);
    sim.plc.set_wall_clock(Some(Box::new(move || {
        current.fetch_add(step_clock.load(Ordering::SeqCst), Ordering::SeqCst)
    })));
    sim.plc.reset_metrics();
    sim.mode(Mode::Run)?;
    sim.tick(false)?;
    assert!(
        sim.diagnostics()
            .events
            .iter()
            .all(|event| event.code != DiagnosticCode::ScanOverrun),
        "a short scan must not overrun"
    );

    let period_ms = sim.plc.timing.period_ms;
    let long = period_ms * 1_000 + 5_000;
    step.store(long, Ordering::SeqCst);
    sim.tick(false)?;
    assert_eq!(sim.metrics().overrun_count, 1);
    let event = last_event(&sim, DiagnosticCode::ScanOverrun)?;
    assert_eq!(event.class, DiagnosticClass::Warning);
    assert!(
        event.message.contains(&long.to_string()),
        "{}",
        event.message
    );
    assert!(
        event.message.contains(&period_ms.to_string()),
        "{}",
        event.message
    );
    assert_eq!(
        event.clock,
        Clock {
            now_ms: period_ms * 2,
            scans: 2
        }
    );
    Ok(())
}

#[test]
fn hot_swap_acceptance_and_refusals_are_recorded() -> Result {
    let project = project()?;
    let mut sim = Simulation::new(&project)?;
    sim.mode(Mode::Run)?;

    let mut updated = project.clone();
    updated.program = "NO(START) COIL(LAMP0)\nNO(LAMP0) COIL(LAMP1)".parse()?;
    sim.hot_swap(&updated)?;
    let event = last_event(&sim, DiagnosticCode::HotSwapAccepted)?;
    assert_eq!(event.class, DiagnosticClass::Info);
    assert!(event.message.contains("aceito"), "{}", event.message);
    assert!(event.origin.is_empty());

    let mut bad = updated.clone();
    bad.program = "NO(MISSING) COIL(LAMP1)".parse()?;
    assert!(sim.hot_swap(&bad).is_err());
    let event = last_event(&sim, DiagnosticCode::HotSwapRefused)?;
    assert_eq!(event.class, DiagnosticClass::Warning);
    assert!(event.message.contains("recusado"), "{}", event.message);
    assert_eq!(event.origin.network, Some(0));

    sim.mode(Mode::Stop)?;
    assert!(sim.hot_swap(&updated).is_err());
    let event = last_event(&sim, DiagnosticCode::HotSwapRefused)?;
    assert_eq!(event.class, DiagnosticClass::Warning);
    assert!(event.message.contains("RUN"), "{}", event.message);
    assert!(event.origin.is_empty());

    sim.record_hot_swap_refused("Programa com erros");
    let event = last_event(&sim, DiagnosticCode::HotSwapRefused)?;
    assert!(event.message.contains("Programa com erros"));
    Ok(())
}

#[test]
fn force_on_off_and_clear_all_record_the_address_and_count() -> Result {
    let project = project()?;
    let mut sim = Simulation::new(&project)?;
    let start = sim.profile.address("I0.0")?;
    let lamp0 = sim.profile.address("Q0.0")?;
    let start_label = sim.profile.format(start);
    let lamp_label = sim.profile.format(lamp0);
    sim.mode(Mode::Run)?;

    sim.force(start, Some(Value::Bool(true)))?;
    let event = last_event(&sim, DiagnosticCode::ForceOn)?;
    assert_eq!(event.class, DiagnosticClass::Info);
    assert_eq!(event.origin.address.as_deref(), Some(start_label.as_str()));
    assert!(
        event.message.contains(&start_label) && event.message.contains("true"),
        "{}",
        event.message
    );

    sim.force(lamp0, Some(Value::Bool(false)))?;
    let event = last_event(&sim, DiagnosticCode::ForceOn)?;
    assert_eq!(event.origin.address.as_deref(), Some(lamp_label.as_str()));
    assert!(event.message.contains("false"), "{}", event.message);

    sim.force(start, None)?;
    let event = last_event(&sim, DiagnosticCode::ForceOff)?;
    assert_eq!(event.class, DiagnosticClass::Info);
    assert_eq!(event.origin.address.as_deref(), Some(start_label.as_str()));
    assert!(event.message.contains("desligado"), "{}", event.message);

    sim.force(start, Some(Value::Bool(true)))?;
    assert_eq!(sim.forced_count(), 2);
    sim.clear_forces()?;
    let event = last_event(&sim, DiagnosticCode::ForcesCleared)?;
    assert_eq!(event.class, DiagnosticClass::Info);
    assert!(event.message.contains('2'), "{}", event.message);
    assert!(event.origin.is_empty());

    let count = sim.diagnostic_count();
    sim.clear_forces()?;
    assert_eq!(
        sim.diagnostic_count(),
        count,
        "clearing without active forces is a no-op"
    );
    Ok(())
}

#[test]
fn backend_switch_records_a_single_info_event() -> Result {
    let project = project()?;
    let mut sim = Simulation::new(&project)?;
    assert!(sim.diagnostics().is_empty());
    sim.switch_backend("  OpenPLC Modbus (127.0.0.1:502)  ");
    assert_eq!(sim.backend_name(), "OpenPLC Modbus (127.0.0.1:502)");
    let event = last_event(&sim, DiagnosticCode::BackendChanged)?;
    assert_eq!(event.class, DiagnosticClass::Info);
    assert!(event.message.contains("Rust embarcado"));
    assert!(event.message.contains("OpenPLC Modbus"));
    assert_eq!(event.clock, Clock::default());

    let count = sim.diagnostic_count();
    sim.switch_backend("OpenPLC Modbus (127.0.0.1:502)");
    sim.switch_backend("   ");
    assert_eq!(sim.diagnostic_count(), count);

    sim.switch_backend("Outro backend");
    let event = last_event(&sim, DiagnosticCode::BackendChanged)?;
    assert!(event.message.contains("Outro backend"));
    assert_eq!(sim.diagnostic_count(), count + 1);

    sim.clear_diagnostics();
    assert!(sim.diagnostics().is_empty());
    assert_eq!(sim.diagnostic_count(), 0);
    Ok(())
}

#[test]
fn cold_restart_records_stop_and_cleared_forces_while_keeping_history() -> Result {
    let project = project()?;
    let mut sim = Simulation::new(&project)?;
    let start = sim.profile.address("I0.0")?;
    sim.mode(Mode::Run)?;
    sim.force(start, Some(Value::Bool(true)))?;
    let before_restart = sim.diagnostic_count();
    sim.restart(true)?;
    assert!(sim.diagnostics().len() >= before_restart + 2);
    let stop = last_event(&sim, DiagnosticCode::Mode)?;
    assert!(stop.message.contains("STOP") && stop.message.contains("frio"));
    assert_eq!(stop.clock, Clock::default());
    let cleared = last_event(&sim, DiagnosticCode::ForcesCleared)?;
    assert!(cleared.message.contains('1'), "{}", cleared.message);
    assert_eq!(sim.forced_count(), 0);
    assert_eq!(
        sim.diagnostics().events[0].code,
        DiagnosticCode::Mode,
        "events before the restart remain in the buffer"
    );
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn runtime_frame_carries_diagnostics_without_waiting_for_a_scan() -> Result {
    use clp_core::Speed;
    use clp_scenario::runtime::{RuntimeCommand, RuntimeHandle};
    use std::time::{Duration, Instant};

    fn wait_for(
        runtime: &RuntimeHandle,
        mut done: impl FnMut(&clp_scenario::runtime::FrameSnapshot) -> bool,
    ) -> Result<std::sync::Arc<clp_scenario::runtime::FrameSnapshot>> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let frame = runtime.latest();
            if done(&frame) {
                return Ok(frame);
            }
            if Instant::now() >= deadline {
                return Err("timeout waiting for runtime frame".into());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    let project = project()?;
    let probe = Simulation::new(&project)?;
    let lamp0 = probe.profile.address("Q0.0")?;
    let runtime = RuntimeHandle::spawn(&project)?;
    runtime.send(RuntimeCommand::SetSpeed(Speed::Paused))?;
    runtime.send(RuntimeCommand::SetMode(Mode::Run))?;
    let frame = wait_for(&runtime, |frame| frame.mode == Mode::Run)?;
    assert!(
        frame
            .diagnostic_events()
            .any(|event| event.code == DiagnosticCode::Mode),
        "mode event must travel in the published frame"
    );

    runtime.send(RuntimeCommand::Force(lamp0, Some(Value::Bool(true))))?;
    let frame = wait_for(&runtime, |frame| {
        frame.forced(lamp0) == Some(Value::Bool(true))
    })?;
    let forced = frame
        .diagnostic_events()
        .find(|event| event.code == DiagnosticCode::ForceOn)
        .ok_or("missing ForceOn in frame")?;
    assert_eq!(forced.origin.address.as_deref(), Some("Q0.0"));

    runtime.send(RuntimeCommand::ClearForces)?;
    let frame = wait_for(&runtime, |frame| frame.forced_count() == 0)?;
    assert!(
        frame
            .diagnostic_events()
            .any(|event| event.code == DiagnosticCode::ForcesCleared)
    );

    runtime.send(RuntimeCommand::Pause)?;
    let frame = wait_for(&runtime, |frame| frame.paused)?;
    assert!(
        frame
            .diagnostic_events()
            .any(|event| event.code == DiagnosticCode::Pause)
    );
    Ok(())
}

mod property {
    use super::*;
    use proptest::prelude::*;
    use proptest::test_runner::TestCaseError;

    fn failure(error: impl std::fmt::Display) -> TestCaseError {
        TestCaseError::fail(error.to_string())
    }

    proptest! {
        #[test]
        fn diagnostic_buffer_respects_capacity_and_keeps_newest_in_order(
            capacity in 1usize..=48,
            count in 0usize..=240,
            seed in any::<u64>(),
        ) {
            let mut buffer = DiagnosticBuffer::new(capacity).map_err(failure)?;
            for index in 0..count {
                let code = DiagnosticCode::ALL[(seed.wrapping_add(index as u64) as usize) % DiagnosticCode::ALL.len()];
                let clock = Clock {
                    now_ms: seed.wrapping_add((index as u64).wrapping_mul(37)) % 100_000,
                    scans: index as u64,
                };
                let origin = if index % 3 == 0 {
                    DiagnosticOrigin::address(format!("Q{index}"))
                } else {
                    DiagnosticOrigin::default()
                };
                let message = format!("evento {index}");
                let evicted = buffer.record(code, message, clock, origin);
                if index >= capacity {
                    prop_assert_eq!(
                        evicted.map(|event| event.message),
                        Some(format!("evento {}", index - capacity))
                    );
                } else {
                    prop_assert!(evicted.is_none());
                }
                let expected_len = (index + 1).min(capacity);
                prop_assert_eq!(buffer.len(), expected_len);
                prop_assert_eq!(buffer.capacity(), capacity);
                let snapshot = buffer.snapshot();
                prop_assert_eq!(snapshot.events.len(), expected_len);
                let first = index + 1 - expected_len;
                let first_message = format!("evento {first}");
                let last_message = format!("evento {index}");
                prop_assert_eq!(snapshot.events[0].message.as_str(), first_message.as_str());
                prop_assert_eq!(snapshot.events[expected_len - 1].message.as_str(), last_message.as_str());
                for (offset, event) in snapshot.events.iter().enumerate() {
                    let expected = first + offset;
                    let expected_message = format!("evento {expected}");
                    prop_assert_eq!(event.message.as_str(), expected_message.as_str());
                    prop_assert_eq!(event.code, code_for(seed, expected));
                    prop_assert_eq!(event.class, event.code.class());
                    prop_assert_eq!(event.clock.scans, expected as u64);
                }
            }
            let snapshot = buffer.snapshot();
            let expected_len = count.min(capacity);
            prop_assert_eq!(snapshot.events.len(), expected_len);
            if count == 0 {
                prop_assert!(buffer.latest().is_none());
                prop_assert!(snapshot.latest().is_none());
            } else {
                let last = format!("evento {}", count - 1);
                prop_assert_eq!(buffer.latest().map(|event| event.message.as_str()), Some(last.as_str()));
                prop_assert_eq!(snapshot.latest().map(|event| event.message.as_str()), Some(last.as_str()));
            }
        }
    }

    fn code_for(seed: u64, index: usize) -> DiagnosticCode {
        DiagnosticCode::ALL[(seed.wrapping_add(index as u64) as usize) % DiagnosticCode::ALL.len()]
    }
}
