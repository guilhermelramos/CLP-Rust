//! Dedicated desktop runtime thread.
//!
//! The PLC and its plant run on a worker thread that owns the [`Simulation`].
//! The UI queues [`RuntimeCommand`] values on a bounded channel and reads the
//! newest [`FrameSnapshot`] without waiting for a scan: frames travel through
//! an internal three-slot buffer whose slots have exclusive ownership, so the
//! reader and the worker never contend for the same `Mutex`. The wasm build
//! keeps using [`Simulation`] synchronously.
use super::{
    AlarmSnapshot, DiagnosticSnapshot, Error, Event, ForceEntry, Project, Result, Simulation,
};
mod backend;
#[cfg(feature = "modbus-backend")]
mod modbus;
pub use backend::{EmbeddedRustBackend, PlcRuntimeBackend};
use clp_core::{
    Address, Clock, Mode, Outcome, PhaseOutcome, ScanMetrics, ScanPhase, Snapshot, Speed, Value,
};
use clp_plant::{Fault, Signals};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, TryRecvError, bounded};
#[cfg(feature = "modbus-backend")]
pub use modbus::{OpenPlcModbusBackend, OpenPlcModbusConfig};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const COMMAND_CAPACITY: usize = 256;
const EVENT_CAPACITY: usize = 256;
const MAX_SCANS_PER_BURST: usize = 400;
const MAX_SPEED_PAUSE: Duration = Duration::from_millis(1);

/// Failure to queue a command because the worker thread stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RuntimeError {
    #[error("O runtime do motor foi encerrado")]
    Closed,
}

/// Message for the engine thread. Commands are applied in queue order; an
/// invalid command reports a [`RuntimeEvent::Error`] and leaves the engine as
/// it was.
#[derive(Debug)]
pub enum RuntimeCommand {
    SetMode(Mode),
    Pause,
    SetSpeed(Speed),
    Step,
    StepPhase,
    Force(Address, Option<Value>),
    ForceWithReason(Address, Option<Value>, String),
    SetForceEnabled(Address, bool),
    SetAllForcesEnabled(bool),
    SetForceReason(Address, String),
    ClearForces,
    Input(Address, Value),
    SetControl(String, Value),
    Inject { name: String, fault: Option<Fault> },
    Event(Event),
    ScheduledEvent(Event),
    Restart { cold: bool },
    HotSwap(Box<Project>),
    Download(Box<Project>),
    AckAlarm(String),
    AckAllAlarms,
    SetBreakpoints(BTreeSet<usize>),
    Shutdown,
}

/// Asynchronous reports from the engine thread, drained by the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeEvent {
    Error(String),
    Breakpoint(usize),
}

/// Last published state of the engine and plant.
///
/// `sequence` increments on every publication. The PLC snapshot is taken after
/// the command or scan that produced the frame, and `metrics` is the separate
/// real-time measurement of scans.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameSnapshot {
    pub sequence: u64,
    pub clock: Clock,
    pub now_ms: u64,
    pub next_scan_ms: u64,
    /// Configured scan period in milliseconds; the UI shows it as the cycle time.
    pub period_ms: u64,
    pub mode: Mode,
    pub paused: bool,
    pub powered: bool,
    pub fault: Option<String>,
    pub metrics: ScanMetrics,
    pub phase: Option<ScanPhase>,
    pub phase_active: bool,
    pub snapshot: Snapshot,
    /// Plant model state keys (same as `Simulation::state`).
    pub state: Signals,
    /// Current value of every plant port, including faults and applied forces.
    pub signals: Signals,
    /// Current value of every plant control.
    pub controls: Signals,
    /// Injected plant faults.
    pub faults: BTreeMap<String, Fault>,
    /// Snapshot of the CPU diagnostic circular buffer (oldest first). Read
    /// from the published frame without waiting for or locking the engine.
    pub diagnostics: DiagnosticSnapshot,
    /// Global force table rows (active and disabled) in stable I/O order.
    pub force_table: Vec<ForceEntry>,
    /// Alarm rows and bounded history in project order.
    pub alarms: AlarmSnapshot,
}

impl FrameSnapshot {
    fn capture(sim: &Simulation, sequence: u64) -> Self {
        let snapshot = sim.plc.snapshot();
        let mut signals = Signals::new();
        for port in sim.plant.ports() {
            if let Ok(value) = sim.plant.signal(port.name) {
                signals.insert(port.name.to_owned(), value);
            }
        }
        Self {
            sequence,
            clock: snapshot.clock(),
            now_ms: sim.now_ms,
            next_scan_ms: sim.next_scan_ms,
            period_ms: sim.plc.timing.period_ms,
            mode: snapshot.mode(),
            paused: snapshot.paused(),
            powered: sim.plant.powered(),
            fault: snapshot.fault().map(str::to_owned),
            metrics: sim.plc.metrics(),
            phase: snapshot.phase(),
            phase_active: snapshot.phase_active(),
            state: sim.state.clone(),
            signals,
            controls: sim.plant.controls().clone(),
            faults: sim.plant.faults().clone(),
            snapshot,
            diagnostics: sim.diagnostics(),
            force_table: sim.force_table(),
            alarms: sim.alarm_snapshot(),
        }
    }

    pub fn read(&self, address: Address) -> Result<Value> {
        Ok(self.snapshot.read(address)?)
    }

    pub fn physical(&self, address: Address) -> Result<Value> {
        Ok(self.snapshot.physical(address)?)
    }

    pub fn effective(&self, address: Address) -> Result<Value> {
        Ok(self.snapshot.effective(address)?)
    }

    pub fn forced(&self, address: Address) -> Option<Value> {
        self.snapshot.forced(address)
    }

    pub fn active_forces(&self) -> Vec<(Address, Value)> {
        self.snapshot.active_forces()
    }

    /// Diagnostic events carried by this frame, oldest first.
    pub fn diagnostic_events(&self) -> impl Iterator<Item = &super::CpuEvent> {
        self.diagnostics.iter()
    }

    /// Global force table rows carried by this frame.
    pub fn force_entries(&self) -> &[ForceEntry] {
        &self.force_table
    }

    pub fn forced_count(&self) -> usize {
        self.active_forces().len()
    }

    pub fn signal(&self, port: &str) -> Result<Value> {
        self.signals
            .get(port)
            .copied()
            .ok_or_else(|| Error::Invalid(format!("Porta desconhecida: {port}")))
    }
}

/// UI-side handle of the dedicated desktop runtime.
pub struct RuntimeHandle {
    commands: Sender<RuntimeCommand>,
    events: Receiver<RuntimeEvent>,
    buffer: Arc<TripleBuffer<FrameSnapshot>>,
    latest: Mutex<Arc<FrameSnapshot>>,
    join: Option<JoinHandle<()>>,
}

impl RuntimeHandle {
    /// Validates the project and starts the engine thread in STOP, with
    /// normal-speed automatic pacing ready for [`RuntimeCommand::SetMode`].
    pub fn spawn(project: &Project) -> Result<Self> {
        Self::spawn_backend(Box::new(EmbeddedRustBackend::new(project)?))
    }

    /// Starts the engine thread around an already prepared simulation.
    pub fn spawn_simulation(sim: Simulation) -> Result<Self> {
        Self::spawn_backend(Box::new(EmbeddedRustBackend::from_simulation(sim)))
    }

    /// Starts the engine thread around an explicit backend implementation.
    pub fn spawn_backend(backend: Box<dyn PlcRuntimeBackend>) -> Result<Self> {
        let initial = Arc::new(backend.frame(0));
        let buffer = Arc::new(TripleBuffer::new());
        let (commands, command_rx) = bounded(COMMAND_CAPACITY);
        let (event_tx, events) = bounded(EVENT_CAPACITY);
        let worker = Worker::new(backend, event_tx, Arc::clone(&buffer));
        let join = thread::Builder::new()
            .name("clp-runtime".into())
            .spawn(move || worker.run(&command_rx))
            .map_err(|error| {
                Error::Invalid(format!(
                    "Não foi possível iniciar a thread do motor: {error}"
                ))
            })?;
        Ok(Self {
            commands,
            events,
            buffer,
            latest: Mutex::new(initial),
            join: Some(join),
        })
    }

    /// Queues one command without waiting for the engine thread.
    pub fn send(&self, command: RuntimeCommand) -> std::result::Result<(), RuntimeError> {
        self.commands
            .send(command)
            .map_err(|_| RuntimeError::Closed)
    }

    /// Newest published frame, without waiting for a scan.
    pub fn latest(&self) -> Arc<FrameSnapshot> {
        let mut latest = lock(&self.latest);
        if let Some(frame) = self.buffer.read_latest() {
            *latest = frame;
        }
        Arc::clone(&latest)
    }

    /// All queued errors and breakpoints since the last call.
    pub fn drain_events(&self) -> Vec<RuntimeEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            events.push(event);
        }
        events
    }
}

impl Drop for RuntimeHandle {
    fn drop(&mut self) {
        let _ = self.commands.send(RuntimeCommand::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

struct Worker {
    backend: Box<dyn PlcRuntimeBackend>,
    speed: Speed,
    halted: bool,
    due: Option<Instant>,
    sequence: u64,
    events: Sender<RuntimeEvent>,
    buffer: Arc<TripleBuffer<FrameSnapshot>>,
}

impl Worker {
    fn new(
        backend: Box<dyn PlcRuntimeBackend>,
        events: Sender<RuntimeEvent>,
        buffer: Arc<TripleBuffer<FrameSnapshot>>,
    ) -> Self {
        Self {
            backend,
            speed: Speed::Normal,
            halted: false,
            due: None,
            sequence: 0,
            events,
            buffer,
        }
    }

    fn run(mut self, commands: &Receiver<RuntimeCommand>) {
        loop {
            loop {
                match commands.try_recv() {
                    Ok(command) => {
                        if !self.dispatch(command) {
                            return;
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            }
            self.advance();
            if self.auto_active() {
                let wait = match self.speed {
                    Speed::Max => MAX_SPEED_PAUSE,
                    _ => self.due.map_or(Duration::ZERO, |due| {
                        due.saturating_duration_since(Instant::now())
                    }),
                };
                if wait.is_zero() {
                    continue;
                }
                match commands.recv_timeout(wait) {
                    Ok(command) => {
                        if !self.dispatch(command) {
                            return;
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else {
                match commands.recv() {
                    Ok(command) => {
                        if !self.dispatch(command) {
                            return;
                        }
                    }
                    Err(_) => return,
                }
            }
        }
    }

    fn publish(&mut self) {
        self.sequence = self.sequence.saturating_add(1);
        let frame = self.backend.frame(self.sequence);
        self.buffer.publish(self.sequence, frame);
    }

    fn emit(&self, event: RuntimeEvent) {
        let _ = self.events.try_send(event);
    }

    fn error(&self, message: String) {
        self.emit(RuntimeEvent::Error(message));
    }

    fn report(&self, result: Result<()>) {
        if let Err(error) = result {
            self.error(error.to_string());
        }
    }

    fn auto_active(&self) -> bool {
        !self.halted
            && self.speed != Speed::Paused
            && self.backend.mode() == Mode::Run
            && !self.backend.paused()
            && !self.backend.phase_active()
            && self.backend.powered()
    }

    fn scan_once(&mut self, single_step: bool) -> bool {
        match self.backend.tick(single_step) {
            Ok(Outcome::Complete) => true,
            Ok(Outcome::Idle) => false,
            Ok(Outcome::Breakpoint(rung)) => {
                self.halted = true;
                self.emit(RuntimeEvent::Breakpoint(rung));
                false
            }
            Err(error) => {
                self.error(error.to_string());
                false
            }
        }
    }

    fn advance(&mut self) {
        if !self.auto_active() {
            self.due = None;
            return;
        }
        match self.speed {
            Speed::Max => {
                self.due = None;
                for _ in 0..MAX_SCANS_PER_BURST {
                    if !self.auto_active() || !self.scan_once(false) {
                        break;
                    }
                }
                self.publish();
            }
            Speed::Paused => self.due = None,
            _ => {
                let now = Instant::now();
                let due = *self.due.get_or_insert(now);
                if now < due {
                    return;
                }
                self.scan_once(false);
                self.publish();
                if self.auto_active() {
                    let interval = scan_interval(self.backend.period_ms(), self.speed);
                    let next = due
                        .checked_add(interval)
                        .filter(|next| *next > now)
                        .or_else(|| now.checked_add(interval));
                    self.due = Some(next.unwrap_or(now));
                } else {
                    self.due = None;
                }
            }
        }
    }

    fn dispatch(&mut self, command: RuntimeCommand) -> bool {
        match command {
            RuntimeCommand::Shutdown => return false,
            RuntimeCommand::SetMode(mode) => {
                match self.backend.set_mode(mode) {
                    Ok(()) if mode == Mode::Run => self.halted = false,
                    Ok(()) => {}
                    Err(error) => self.error(error.to_string()),
                }
                self.due = None;
            }
            RuntimeCommand::Pause => {
                self.backend.pause();
                self.due = None;
            }
            RuntimeCommand::SetSpeed(speed) => {
                self.speed = speed;
                self.due = None;
            }
            RuntimeCommand::Step => {
                self.halted = false;
                self.due = None;
                self.scan_once(true);
            }
            RuntimeCommand::StepPhase => {
                self.halted = false;
                self.due = None;
                match self.backend.step_phase() {
                    Ok(PhaseOutcome::Breakpoint(rung)) => {
                        self.halted = true;
                        self.emit(RuntimeEvent::Breakpoint(rung));
                    }
                    Ok(PhaseOutcome::Phase(_) | PhaseOutcome::Idle) => {}
                    Err(error) => self.error(error.to_string()),
                }
            }
            RuntimeCommand::Force(address, value) => {
                if let Err(error) = self.backend.force(address, value) {
                    self.error(error.to_string());
                }
            }
            RuntimeCommand::ForceWithReason(address, value, reason) => {
                if let Err(error) = self.backend.force_with_reason(address, value, &reason) {
                    self.error(error.to_string());
                }
            }
            RuntimeCommand::SetForceEnabled(address, enabled) => {
                if let Err(error) = self.backend.set_force_enabled(address, enabled) {
                    self.error(error.to_string());
                }
            }
            RuntimeCommand::SetAllForcesEnabled(enabled) => {
                if let Err(error) = self.backend.set_all_forces_enabled(enabled) {
                    self.error(error.to_string());
                }
            }
            RuntimeCommand::SetForceReason(address, reason) => {
                if let Err(error) = self.backend.set_force_reason(address, &reason) {
                    self.error(error.to_string());
                }
            }
            RuntimeCommand::ClearForces => {
                if let Err(error) = self.backend.clear_forces() {
                    self.error(error.to_string());
                }
            }
            RuntimeCommand::Input(address, value) => {
                if let Err(error) = self.backend.input(address, value) {
                    self.error(error.to_string());
                }
            }
            RuntimeCommand::SetControl(name, value) => {
                if let Err(error) = self.backend.set_control(&name, value) {
                    self.error(error.to_string());
                }
            }
            RuntimeCommand::Inject { name, fault } => {
                if let Err(error) = self.backend.inject(&name, fault) {
                    self.error(error.to_string());
                }
            }
            RuntimeCommand::Event(event) => {
                if let Err(error) = self.backend.event(&event) {
                    self.error(error.to_string());
                }
            }
            RuntimeCommand::ScheduledEvent(event) => {
                if let Err(error) = self.backend.scheduled_event(&event) {
                    self.error(error.to_string());
                }
            }
            RuntimeCommand::Restart { cold } => {
                self.halted = false;
                self.due = None;
                let result = self.backend.restart(cold);
                self.report(result);
            }
            RuntimeCommand::HotSwap(project) => {
                let result = self.backend.hot_swap(&project);
                self.report(result);
            }
            RuntimeCommand::Download(project) => {
                let result = self.backend.download(&project);
                if result.is_ok() {
                    self.halted = false;
                    self.due = None;
                }
                self.report(result);
            }
            RuntimeCommand::AckAlarm(name) => {
                let result = self.backend.ack_alarm(&name);
                self.report(result.map(|_| ()));
            }
            RuntimeCommand::AckAllAlarms => {
                let result = self.backend.ack_all_alarms();
                self.report(result.map(|_| ()));
            }
            RuntimeCommand::SetBreakpoints(breakpoints) => {
                let result = self.backend.set_breakpoints(breakpoints);
                self.report(result);
            }
        }
        self.publish();
        true
    }
}

fn scan_interval(period_ms: u64, speed: Speed) -> Duration {
    let period_ns = u128::from(period_ms) * 1_000_000;
    let tenths = u128::from(speed.tenths().unwrap_or(10).max(1));
    let nanos = (period_ns * 10 / tenths).max(1);
    Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
}

const SLOT_FREE: u64 = 0;
const SLOT_WRITING: u64 = 1;
const SLOT_READY: u64 = 2;
const SLOT_READING: u64 = 3;
const STATE_MASK: u64 = 3;

fn slot_status(generation: u64, state: u64) -> u64 {
    (generation << 2) | state
}

fn slot_generation(status: u64) -> u64 {
    status >> 2
}

fn slot_state(status: u64) -> u64 {
    status & STATE_MASK
}

struct Slot<T> {
    status: AtomicU64,
    frame: Mutex<Option<Arc<T>>>,
}

/// Three-slot latest-value buffer. Each slot is owned by one side at a time
/// through its atomic state, so the mutex around the payload is never
/// contended: the publisher writes freed or unread slots, and the reader takes
/// only the newest ready one, discarding older unread frames. The state and
/// generation share one atomic word so freeing a stale frame can never discard
/// a newer publication that recycled the same slot.
struct TripleBuffer<T> {
    slots: [Slot<T>; 3],
}

impl<T> TripleBuffer<T> {
    fn new() -> Self {
        Self {
            slots: std::array::from_fn(|_| Slot {
                status: AtomicU64::new(slot_status(0, SLOT_FREE)),
                frame: Mutex::new(None),
            }),
        }
    }

    fn publish(&self, sequence: u64, value: T) {
        let frame = Arc::new(value);
        loop {
            if let Some(index) = self.claim_slot() {
                let slot = &self.slots[index];
                *lock(&slot.frame) = Some(frame);
                slot.status
                    .store(slot_status(sequence, SLOT_READY), Ordering::Release);
                return;
            }
            thread::yield_now();
        }
    }

    fn claim_slot(&self) -> Option<usize> {
        for (index, slot) in self.slots.iter().enumerate() {
            let status = slot.status.load(Ordering::Acquire);
            if slot_state(status) == SLOT_FREE
                && slot
                    .status
                    .compare_exchange(
                        status,
                        slot_status(slot_generation(status), SLOT_WRITING),
                        Ordering::AcqRel,
                        Ordering::Acquire,
                    )
                    .is_ok()
            {
                return Some(index);
            }
        }
        let mut oldest: Option<(usize, u64, u64)> = None;
        for (index, slot) in self.slots.iter().enumerate() {
            let status = slot.status.load(Ordering::Acquire);
            if slot_state(status) == SLOT_READY {
                let generation = slot_generation(status);
                if oldest.is_none_or(|(_, best, _)| generation < best) {
                    oldest = Some((index, generation, status));
                }
            }
        }
        let (index, generation, status) = oldest?;
        self.slots[index]
            .status
            .compare_exchange(
                status,
                slot_status(generation, SLOT_WRITING),
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .ok()
            .map(|_| index)
    }

    fn read_latest(&self) -> Option<Arc<T>> {
        loop {
            let mut newest: Option<(usize, u64, u64)> = None;
            for (index, slot) in self.slots.iter().enumerate() {
                let status = slot.status.load(Ordering::Acquire);
                if slot_state(status) == SLOT_READY {
                    let generation = slot_generation(status);
                    if newest.is_none_or(|(_, best, _)| generation > best) {
                        newest = Some((index, generation, status));
                    }
                }
            }
            let (index, generation, status) = newest?;
            let slot = &self.slots[index];
            if slot
                .status
                .compare_exchange(
                    status,
                    slot_status(generation, SLOT_READING),
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_err()
            {
                continue;
            }
            let frame = lock(&slot.frame).take();
            slot.status
                .store(slot_status(generation, SLOT_FREE), Ordering::Release);
            for (other, stale) in self.slots.iter().enumerate() {
                if other == index {
                    continue;
                }
                let stale_status = stale.status.load(Ordering::Acquire);
                let stale_generation = slot_generation(stale_status);
                if slot_state(stale_status) == SLOT_READY && stale_generation < generation {
                    let _ = stale.status.compare_exchange(
                        stale_status,
                        slot_status(stale_generation, SLOT_FREE),
                        Ordering::AcqRel,
                        Ordering::Acquire,
                    );
                }
            }
            if frame.is_some() {
                return frame;
            }
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triple_buffer_keeps_only_the_newest_frame() {
        let buffer = TripleBuffer::new();
        buffer.publish(1, 10u64);
        buffer.publish(2, 20);
        buffer.publish(3, 30);
        assert_eq!(buffer.read_latest().as_deref(), Some(&30));
        assert_eq!(buffer.read_latest(), None);

        buffer.publish(4, 40);
        buffer.publish(5, 50);
        assert_eq!(buffer.read_latest().as_deref(), Some(&50));
        assert_eq!(buffer.read_latest(), None);
    }

    #[test]
    fn triple_buffer_never_loses_the_last_frame_under_concurrent_reads() {
        let buffer = Arc::new(TripleBuffer::new());
        let writer = {
            let buffer = Arc::clone(&buffer);
            thread::spawn(move || {
                for value in 1..=20_000_u64 {
                    buffer.publish(value, value);
                }
            })
        };
        let mut last = 0;
        for _ in 0..10_000_000 {
            if last == 20_000 {
                break;
            }
            if let Some(frame) = buffer.read_latest() {
                assert!(*frame >= last);
                last = *frame;
            } else {
                thread::yield_now();
            }
        }
        let _ = writer.join();
        assert_eq!(last, 20_000);
        assert_eq!(buffer.read_latest(), None);
    }
}
