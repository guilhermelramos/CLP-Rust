//! F6: optional OpenPLC Modbus TCP client backend against an in-process fake server.
#![cfg(all(not(target_arch = "wasm32"), feature = "modbus-backend"))]

use clp_core::{Mode, Speed, Value};
use clp_scenario::runtime::{
    FrameSnapshot, OpenPlcModbusBackend, OpenPlcModbusConfig, RuntimeCommand, RuntimeEvent,
    RuntimeHandle,
};
use clp_scenario::{DiagnosticClass, DiagnosticCode, LESSONS, Project};
use std::{
    collections::BTreeSet,
    error::Error,
    future::{Ready, ready},
    net::SocketAddr,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tokio_modbus::{
    ExceptionCode, Request, Response,
    server::{Service, tcp::Server},
};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

#[derive(Default)]
struct FakeMemory {
    coils: Vec<bool>,
    holding: Vec<u16>,
    rejected_coils: BTreeSet<usize>,
}

impl FakeMemory {
    fn new(coils: usize, holding: usize) -> Self {
        Self {
            coils: vec![false; coils],
            holding: vec![0; holding],
            rejected_coils: BTreeSet::new(),
        }
    }
}

struct FakeService {
    memory: Arc<Mutex<FakeMemory>>,
}

impl FakeService {
    fn lock(&self) -> std::sync::MutexGuard<'_, FakeMemory> {
        self.memory.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Service for FakeService {
    type Request = Request<'static>;
    type Response = Response;
    type Exception = ExceptionCode;
    type Future = Ready<std::result::Result<Response, ExceptionCode>>;

    fn call(&self, request: Self::Request) -> Self::Future {
        let mut memory = self.lock();
        let result = match request {
            Request::ReadCoils(address, quantity) => {
                let start = usize::from(address);
                let end = start + usize::from(quantity);
                match memory.coils.get(start..end) {
                    Some(values) => Ok(Response::ReadCoils(values.to_vec())),
                    None => Err(ExceptionCode::IllegalDataAddress),
                }
            }
            Request::ReadHoldingRegisters(address, quantity) => {
                let start = usize::from(address);
                let end = start + usize::from(quantity);
                match memory.holding.get(start..end) {
                    Some(values) => Ok(Response::ReadHoldingRegisters(values.to_vec())),
                    None => Err(ExceptionCode::IllegalDataAddress),
                }
            }
            Request::WriteSingleCoil(address, value) => {
                let index = usize::from(address);
                if memory.rejected_coils.contains(&index) {
                    Err(ExceptionCode::IllegalDataAddress)
                } else {
                    match memory.coils.get_mut(index) {
                        Some(slot) => {
                            *slot = value;
                            Ok(Response::WriteSingleCoil(address, value))
                        }
                        None => Err(ExceptionCode::IllegalDataAddress),
                    }
                }
            }
            Request::WriteSingleRegister(address, value) => {
                match memory.holding.get_mut(usize::from(address)) {
                    Some(slot) => {
                        *slot = value;
                        Ok(Response::WriteSingleRegister(address, value))
                    }
                    None => Err(ExceptionCode::IllegalDataAddress),
                }
            }
            Request::WriteMultipleCoils(address, values) => {
                let start = usize::from(address);
                let end = start + values.len();
                if memory.rejected_coils.range(start..end).next().is_some() {
                    return ready(Err(ExceptionCode::IllegalDataAddress));
                }
                match memory.coils.get_mut(start..end) {
                    Some(slots) => {
                        slots.copy_from_slice(&values);
                        Ok(Response::WriteMultipleCoils(address, values.len() as u16))
                    }
                    None => Err(ExceptionCode::IllegalDataAddress),
                }
            }
            Request::WriteMultipleRegisters(address, values) => {
                let start = usize::from(address);
                let end = start + values.len();
                match memory.holding.get_mut(start..end) {
                    Some(slots) => {
                        slots.copy_from_slice(&values);
                        Ok(Response::WriteMultipleRegisters(
                            address,
                            values.len() as u16,
                        ))
                    }
                    None => Err(ExceptionCode::IllegalDataAddress),
                }
            }
            _ => Err(ExceptionCode::IllegalFunction),
        };
        ready(result)
    }
}

struct FakeServer {
    address: SocketAddr,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<thread::JoinHandle<std::io::Result<()>>>,
}

impl FakeServer {
    fn start(memory: Arc<Mutex<FakeMemory>>) -> Result<Self> {
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
        let shared = Arc::clone(&memory);
        let thread = thread::spawn(move || -> std::io::Result<()> {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            runtime.block_on(async move {
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
                let address = listener.local_addr()?;
                let _ = ready_tx.send(address);
                let connect = move |stream, _peer| {
                    let memory = Arc::clone(&shared);
                    async move { Ok::<_, std::io::Error>(Some((FakeService { memory }, stream))) }
                };
                let server = Server::new(listener);
                tokio::select! {
                    result = server.serve(&connect, |_| {}) => result,
                    _ = shutdown_rx => Ok(()),
                }
            })
        });
        let address = ready_rx.recv()?;
        Ok(Self {
            address,
            shutdown: Some(shutdown_tx),
            thread: Some(thread),
        })
    }
}

impl Drop for FakeServer {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn project() -> Result<Project> {
    Ok(LESSONS
        .iter()
        .find(|lesson| lesson.id == "tank_pid")
        .ok_or("tank_pid lesson")?
        .project()?)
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
                "timeout waiting for runtime: seq {} mode {:?} scans {}",
                frame.sequence, frame.mode, frame.clock.scans
            )
            .into());
        }
        thread::sleep(Duration::from_millis(1));
    }
}

fn wait_event(runtime: &RuntimeHandle) -> Result<RuntimeEvent> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(event) = runtime.drain_events().into_iter().next() {
            return Ok(event);
        }
        if Instant::now() >= deadline {
            return Err("timeout waiting for runtime event".into());
        }
        thread::sleep(Duration::from_millis(1));
    }
}

fn words_of(value: f32) -> [u16; 2] {
    let bits = value.to_bits();
    [(bits >> 16) as u16, bits as u16]
}

fn value_of(words: &[u16]) -> Result<f32> {
    Ok(f32::from_bits(
        (u32::from(words[0]) << 16) | u32::from(words[1]),
    ))
}

#[test]
fn modbus_backend_exchanges_digital_and_analog_field_signals() -> Result<()> {
    let project = project()?;
    let probe = clp_scenario::Simulation::new(&project)?;
    let start = probe.profile.address("I0.0")?;
    let level = probe.profile.address("AI0")?;
    let pump = probe.profile.address("Q0.0")?;
    let speed = probe.profile.address("AQ0")?;

    let memory = Arc::new(Mutex::new(FakeMemory::new(256, 448)));
    {
        let mut memory = memory.lock().unwrap_or_else(|e| e.into_inner());
        memory.coils[0] = true; // remote %QX0.0 = pump
        memory.coils[1] = false; // remote %QX0.1 = valve
        let words = words_of(42.5);
        memory.holding[0] = words[0]; // remote %QW0/QW1 = speed
        memory.holding[1] = words[1];
    }
    let server = FakeServer::start(Arc::clone(&memory))?;
    let config = OpenPlcModbusConfig::new(server.address, 100, 200);
    let backend = OpenPlcModbusBackend::new(&project, config)?;
    let runtime = RuntimeHandle::spawn_backend(Box::new(backend))?;
    runtime.send(RuntimeCommand::SetSpeed(Speed::Paused))?;
    runtime.send(RuntimeCommand::SetMode(Mode::Run))?;
    wait_for(&runtime, |frame| frame.mode == Mode::Run)?;

    runtime.send(RuntimeCommand::Step)?;
    let frame = wait_for(&runtime, |frame| frame.clock.scans >= 1)?;

    assert_eq!(frame.signal("pump")?, Value::Bool(true));
    assert_eq!(frame.signal("valve")?, Value::Bool(false));
    assert_eq!(frame.signal("speed")?, Value::Real(42.5));
    assert_eq!(frame.read(pump)?, Value::Bool(true));
    assert_eq!(
        frame.read(probe.profile.address("Q0.1")?)?,
        Value::Bool(false)
    );
    assert_eq!(frame.read(speed)?, Value::Real(42.5));
    assert!(frame.metrics.last_scan_us > 0);

    // The backend wrote the virtual field inputs to the configured coils and
    // holding registers (OpenPLC marker windows / clp-cli input zones).
    {
        let memory = memory.lock().unwrap_or_else(|e| e.into_inner());
        assert!(!memory.coils[100 + start.index]);
        let field_level = frame.signal("level")?;
        let Value::Real(expected_level) = field_level else {
            return Err(format!("expected analog level, got {field_level:?}").into());
        };
        let words = &memory.holding[200 + level.index * 2..200 + level.index * 2 + 2];
        assert_eq!(value_of(words)?, expected_level);
    }

    // An input force is sent to the remote controller while the physical
    // input field stays unchanged.
    runtime.send(RuntimeCommand::Force(start, Some(Value::Bool(true))))?;
    runtime.send(RuntimeCommand::Step)?;
    let frame = wait_for(&runtime, |frame| frame.clock.scans >= 2)?;
    {
        let memory = memory.lock().unwrap_or_else(|e| e.into_inner());
        assert!(memory.coils[100 + start.index]);
    }
    assert_eq!(frame.read(start)?, Value::Bool(true));
    assert_eq!(frame.physical(start)?, Value::Bool(false));
    runtime.send(RuntimeCommand::ClearForces)?;
    runtime.send(RuntimeCommand::Step)?;
    let frame = wait_for(&runtime, |frame| frame.clock.scans >= 3)?;
    assert_eq!(frame.read(start)?, Value::Bool(false));
    {
        let memory = memory.lock().unwrap_or_else(|e| e.into_inner());
        assert!(!memory.coils[100 + start.index]);
    }

    // A control change in the plant reaches the remote controller on the next
    // step, and the remote output force overrides only the local field.
    runtime.send(RuntimeCommand::SetControl(
        "start".into(),
        Value::Bool(true),
    ))?;
    runtime.send(RuntimeCommand::Step)?;
    let frame = wait_for(&runtime, |frame| frame.clock.scans >= 4)?;
    {
        let memory = memory.lock().unwrap_or_else(|e| e.into_inner());
        assert!(memory.coils[100 + start.index]);
    }
    assert_eq!(frame.signal("start")?, Value::Bool(true));

    runtime.send(RuntimeCommand::Force(pump, Some(Value::Bool(false))))?;
    runtime.send(RuntimeCommand::Step)?;
    let frame = wait_for(&runtime, |frame| frame.clock.scans >= 5)?;
    assert_eq!(frame.signal("pump")?, Value::Bool(false));
    assert_eq!(frame.forced(pump), Some(Value::Bool(false)));
    {
        let memory = memory.lock().unwrap_or_else(|e| e.into_inner());
        assert!(
            memory.coils[0],
            "output force must not write the remote PLC"
        );
    }
    runtime.send(RuntimeCommand::ClearForces)?;
    runtime.send(RuntimeCommand::Step)?;
    let frame = wait_for(&runtime, |frame| frame.clock.scans >= 6)?;
    assert_eq!(frame.signal("pump")?, Value::Bool(true));
    assert_eq!(frame.signal("valve")?, Value::Bool(false));

    // Unsupported external operations report an error without breaking the thread.
    runtime.send(RuntimeCommand::SetBreakpoints([0].into_iter().collect()))?;
    match wait_event(&runtime)? {
        RuntimeEvent::Error(message) => assert!(message.contains("breakpoints"), "{message}"),
        other => return Err(format!("unexpected event: {other:?}").into()),
    }
    runtime.send(RuntimeCommand::HotSwap(Box::new(project)))?;
    match wait_event(&runtime)? {
        RuntimeEvent::Error(message) => assert!(message.contains("hot-swap"), "{message}"),
        other => return Err(format!("unexpected event: {other:?}").into()),
    }
    let frame = wait_for(&runtime, |frame| {
        frame
            .diagnostic_events()
            .any(|event| event.code == DiagnosticCode::HotSwapRefused)
    })?;
    assert!(
        frame
            .diagnostic_events()
            .any(|event| event.code == DiagnosticCode::HotSwapRefused
                && event.message.contains("hot-swap")),
        "unsupported hot-swap must be recorded as refused"
    );
    runtime.send(RuntimeCommand::Shutdown)?;
    Ok(())
}

#[test]
fn modbus_backend_rejects_bad_ranges_and_reports_remote_errors() -> Result<()> {
    let project = project()?;
    let addr: SocketAddr = "127.0.0.1:1".parse()?;
    let overlap = OpenPlcModbusConfig::new(addr, 0, 0);
    assert!(OpenPlcModbusBackend::new(&project, overlap).is_err());

    let memory = Arc::new(Mutex::new(FakeMemory::new(256, 448)));
    let server = FakeServer::start(Arc::clone(&memory))?;
    let config = OpenPlcModbusConfig::new(server.address, 100, 200);
    let backend = OpenPlcModbusBackend::new(&project, config)?;
    let runtime = RuntimeHandle::spawn_backend(Box::new(backend))?;
    runtime.send(RuntimeCommand::SetSpeed(Speed::Paused))?;
    runtime.send(RuntimeCommand::SetMode(Mode::Run))?;
    wait_for(&runtime, |frame| frame.mode == Mode::Run)?;

    // A non-finite analog output from the remote PLC is refused as an error.
    {
        let mut memory = memory.lock().unwrap_or_else(|e| e.into_inner());
        let words = words_of(f32::NAN);
        memory.holding[0] = words[0];
        memory.holding[1] = words[1];
    }
    runtime.send(RuntimeCommand::Step)?;
    match wait_event(&runtime)? {
        RuntimeEvent::Error(message) => assert!(message.contains("não é finita"), "{message}"),
        other => return Err(format!("unexpected event: {other:?}").into()),
    }
    let frame = wait_for(&runtime, |frame| {
        frame
            .diagnostic_events()
            .any(|event| event.code == DiagnosticCode::ModbusError)
    })?;
    assert_eq!(frame.clock.scans, 0);
    let event = frame
        .diagnostic_events()
        .find(|event| event.code == DiagnosticCode::ModbusError)
        .ok_or("missing ModbusError diagnostic")?;
    assert_eq!(event.class, DiagnosticClass::Fault);
    assert!(event.message.contains("não é finita"), "{}", event.message);
    runtime.send(RuntimeCommand::Shutdown)?;
    Ok(())
}

#[test]
fn clpsim_serve_skips_refused_sensor_coils_and_keeps_scanning() -> Result<()> {
    let project = LESSONS
        .iter()
        .find(|lesson| lesson.id == "motor")
        .ok_or("motor lesson")?
        .project()?;
    let probe = clp_scenario::Simulation::new(&project)?;
    let running = probe.profile.address("I0.3")?;
    let running_coil = 1000 + running.index;

    let mut memory = FakeMemory::new(1032, 4016);
    memory.rejected_coils.insert(running_coil);
    memory.coils[0] = true; // remote %QX0.0 = main contactor
    memory.coils[1031] = true; // must be overwritten by the last input coil
    let memory = Arc::new(Mutex::new(memory));
    let server = FakeServer::start(Arc::clone(&memory))?;
    let config = OpenPlcModbusConfig::clpsim_serve(server.address);
    let backend = OpenPlcModbusBackend::new(&project, config)?;
    let runtime = RuntimeHandle::spawn_backend(Box::new(backend))?;
    let initial = runtime.latest();
    assert!(
        initial
            .diagnostic_events()
            .any(|event| event.code == DiagnosticCode::BackendChanged
                && event.message.contains("OpenPLC Modbus")),
        "the backend switch must be recorded in the initial frame"
    );
    runtime.send(RuntimeCommand::SetSpeed(Speed::Paused))?;
    runtime.send(RuntimeCommand::SetMode(Mode::Run))?;
    wait_for(&runtime, |frame| frame.mode == Mode::Run)?;

    runtime.send(RuntimeCommand::Step)?;
    let frame = wait_for(&runtime, |frame| frame.clock.scans >= 1)?;
    assert_eq!(frame.mode, Mode::Run);
    assert_eq!(frame.signal("main")?, Value::Bool(true));
    {
        let refused: Vec<_> = frame
            .diagnostic_events()
            .filter(|event| event.code == DiagnosticCode::ModbusRefused)
            .collect();
        assert_eq!(refused.len(), 1, "one event per refused address");
        assert_eq!(refused[0].class, DiagnosticClass::Warning);
        assert!(refused[0].message.contains("IllegalDataAddress"));
        assert!(refused[0].message.contains(&running_coil.to_string()));
        assert_eq!(
            refused[0].origin.address,
            Some(format!("coil {running_coil}"))
        );
    }
    {
        let memory = memory.lock().unwrap_or_else(|e| e.into_inner());
        assert!(!memory.coils[running_coil]);
        assert!(
            !memory.coils[1031],
            "coils after the refused one must still be written"
        );
    }

    // The next scan can change a writable control coil without an error.
    runtime.send(RuntimeCommand::SetControl(
        "start".into(),
        Value::Bool(true),
    ))?;
    runtime.send(RuntimeCommand::Step)?;
    let frame = wait_for(&runtime, |frame| frame.clock.scans >= 2)?;
    assert_eq!(frame.signal("start")?, Value::Bool(true));
    assert_eq!(
        frame
            .diagnostic_events()
            .filter(|event| event.code == DiagnosticCode::ModbusRefused)
            .count(),
        1,
        "a refused address is not logged again on later scans"
    );
    {
        let memory = memory.lock().unwrap_or_else(|e| e.into_inner());
        assert!(memory.coils[1000], "writable START coil must be written");
        assert!(
            !memory.coils[running_coil],
            "refused derived sensor coil must stay untouched"
        );
    }
    runtime.send(RuntimeCommand::Shutdown)?;
    Ok(())
}

#[test]
fn modbus_connection_failure_records_a_fault_diagnostic() -> Result<()> {
    let project = project()?;
    let addr: SocketAddr = "127.0.0.1:1".parse()?;
    let mut config = OpenPlcModbusConfig::new(addr, 100, 200);
    config.timeout = Duration::from_millis(100);
    let backend = OpenPlcModbusBackend::new(&project, config)?;
    let runtime = RuntimeHandle::spawn_backend(Box::new(backend))?;
    runtime.send(RuntimeCommand::SetSpeed(Speed::Paused))?;
    runtime.send(RuntimeCommand::SetMode(Mode::Run))?;
    wait_for(&runtime, |frame| frame.mode == Mode::Run)?;
    runtime.send(RuntimeCommand::Step)?;
    match wait_event(&runtime)? {
        RuntimeEvent::Error(message) => assert!(message.contains("conectar"), "{message}"),
        other => return Err(format!("unexpected event: {other:?}").into()),
    }
    let frame = wait_for(&runtime, |frame| {
        frame
            .diagnostic_events()
            .any(|event| event.code == DiagnosticCode::ModbusError)
    })?;
    let event = frame
        .diagnostic_events()
        .find(|event| event.code == DiagnosticCode::ModbusError)
        .ok_or("missing ModbusError diagnostic")?;
    assert_eq!(event.class, DiagnosticClass::Fault);
    assert!(
        event.message.contains("comunicação Modbus"),
        "{}",
        event.message
    );
    assert_eq!(event.origin.address, Some(addr.to_string()));
    assert_eq!(frame.clock.scans, 0);
    runtime.send(RuntimeCommand::Shutdown)?;
    Ok(())
}
