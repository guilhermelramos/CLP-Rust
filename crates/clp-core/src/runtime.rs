use crate::snapshot::{apply_program, capture_network, validate_program};
use crate::{
    Address, Area, Clock, Context, DateTime, DateTimeError, Error, Flow, Instruction, Layout,
    Memory, Mode, ProcessImage, ScanMetrics, Snapshot, Value, WallClock,
};
use std::collections::BTreeSet;

pub enum Operation {
    Block(Box<dyn Instruction>),
    Parallel(Vec<Vec<Node>>),
}

pub struct Node {
    pub operation: Operation,
    pub powered: bool,
}

impl Node {
    pub fn new(operation: Operation) -> Self {
        Self {
            operation,
            powered: false,
        }
    }
    fn reset(&mut self, cold: bool) {
        self.powered = false;
        match &mut self.operation {
            Operation::Block(block) => block.restart(cold),
            Operation::Parallel(paths) => {
                for child in paths.iter_mut().flatten() {
                    child.reset(cold);
                }
            }
        }
    }
}

pub struct Network {
    pub nodes: Vec<Node>,
    pub source: usize,
    pub powered: bool,
    pub visited: bool,
}

/// A callable routine recorded in a compiled [`Program`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Routine {
    /// First network index of the routine.
    pub entry: usize,
    /// Display name (SUBROUTINE name, FB instance or POU name).
    pub name: String,
    /// Implementation shim (for example a POU call wrapper) merged into its
    /// caller in debugger frames instead of appearing as a frame of its own.
    pub transparent: bool,
}

impl Routine {
    pub fn new(entry: usize, name: impl Into<String>) -> Self {
        Self {
            entry,
            name: name.into(),
            transparent: false,
        }
    }

    pub fn transparent(entry: usize, name: impl Into<String>) -> Self {
        Self {
            entry,
            name: name.into(),
            transparent: true,
        }
    }
}

/// One active frame of the current scan, as seen by a debugger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallFrame {
    /// Routine name; `None` for the main program or an unnamed routine.
    pub routine: Option<String>,
    /// Routine entry network index; `None` for the main program.
    pub entry: Option<usize>,
    /// Source rung of the `CALL` network that entered this routine.
    pub call_source: Option<usize>,
    /// Source rung where the caller resumes when this routine returns.
    pub return_source: Option<usize>,
    /// Source rung where this frame is stopped (the CALL site for a waiting
    /// caller, or the current network of the innermost frame).
    pub source: Option<usize>,
}

#[derive(Default)]
pub struct Program {
    pub networks: Vec<Network>,
    pub main_len: usize,
    /// Named routines in this program, sorted by entry network index.
    pub routines: Vec<Routine>,
}

fn shift_node_targets(node: &mut Node, threshold: usize, offset: usize) {
    match &mut node.operation {
        Operation::Block(block) => block.shift_targets(threshold, offset),
        Operation::Parallel(paths) => {
            for path in paths {
                for child in path {
                    shift_node_targets(child, threshold, offset);
                }
            }
        }
    }
}

fn remap_node_targets(node: &mut Node, map: &mut dyn FnMut(usize) -> usize) {
    match &mut node.operation {
        Operation::Block(block) => block.remap_targets(map),
        Operation::Parallel(paths) => {
            for path in paths {
                for child in path {
                    remap_node_targets(child, map);
                }
            }
        }
    }
}

impl Program {
    pub fn routine(&self, entry: usize) -> Option<&Routine> {
        self.routines.iter().find(|routine| routine.entry == entry)
    }

    /// Rewrites all jump/call targets in every network through `map`, and
    /// rebases routine entries with the same mapping.
    pub fn remap_targets(&mut self, mut map: impl FnMut(usize) -> usize) {
        for network in &mut self.networks {
            for node in &mut network.nodes {
                remap_node_targets(node, &mut map);
            }
        }
        for routine in &mut self.routines {
            routine.entry = map(routine.entry);
        }
        self.routines.sort_by_key(|routine| routine.entry);
    }

    /// Appends `later`'s main networks to run right after this program's main
    /// networks in the same scan. Both programs' subroutines stay out of the
    /// main path (later's are placed before this program's), and jump/call
    /// targets are rebased so both programs keep their control flow. Network
    /// `source` numbers of `later` are renumbered after the highest existing
    /// `source`, keeping breakpoints and phase reports unambiguous.
    pub fn append_main(&mut self, mut later: Program) {
        let first_main = self.main_len;
        let first_total = self.networks.len();
        let later_total = later.networks.len();
        if later_total > 0 {
            for network in &mut self.networks {
                for node in &mut network.nodes {
                    shift_node_targets(node, first_main, later_total);
                }
            }
        }
        if first_main > 0 {
            for network in &mut later.networks {
                for node in &mut network.nodes {
                    shift_node_targets(node, 0, first_main);
                }
            }
        }
        let next_source = self
            .networks
            .iter()
            .map(|network| network.source)
            .max()
            .map_or(0, |source| source.saturating_add(1));
        for (index, network) in later.networks.iter_mut().enumerate() {
            network.source = next_source.saturating_add(index);
        }
        let mut networks = Vec::with_capacity(first_total + later_total);
        networks.extend(self.networks.drain(..first_main));
        networks.extend(later.networks);
        networks.append(&mut self.networks);
        self.networks = networks;
        self.main_len = first_main.saturating_add(later.main_len);
        for routine in &mut self.routines {
            if routine.entry >= first_main {
                routine.entry = routine.entry.saturating_add(later_total);
            }
        }
        for mut routine in std::mem::take(&mut later.routines) {
            routine.entry = routine.entry.saturating_add(first_main);
            self.routines.push(routine);
        }
        self.routines.sort_by_key(|routine| routine.entry);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    pub period_ms: u64,
    pub resolution_ms: u64,
    pub watchdog_us: u64,
}

impl Timing {
    fn validate(self) -> Result<(), Error> {
        if self.period_ms == 0 || self.resolution_ms == 0 || self.watchdog_us == 0 {
            return Err(Error::Invalid("Os tempos devem ser positivos".into()));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speed {
    Paused,
    Slow,
    Normal,
    Fast,
    Max,
}

impl Speed {
    /// Tenths of real-time speed. Unlimited mode has a per-frame budget in the UI.
    pub fn tenths(self) -> Option<u32> {
        match self {
            Self::Paused => Some(0),
            Self::Slow => Some(1),
            Self::Normal => Some(10),
            Self::Fast => Some(100),
            Self::Max => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Idle,
    Breakpoint(usize),
    Complete,
}

/// Observable phase of one scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanPhase {
    /// Inputs latched into the image and system bits updated.
    ReadInputs,
    /// Network for the 0-based source rung finished executing.
    ExecuteRung(usize),
    /// Outputs published, clock advanced and change stamps observed.
    WriteOutputs,
}

/// Result of [`Plc::step_phase`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhaseOutcome {
    /// PLC is not in RUN; nothing changed.
    Idle,
    /// A scan phase finished; call again to continue.
    Phase(ScanPhase),
    /// A breakpoint stopped the scan before the 0-based source rung.
    Breakpoint(usize),
}

/// Kind of debug step executed from a pause inside a scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepKind {
    /// Execute one network, entering a called routine (including hidden wrappers).
    Into,
    /// Execute one network, running any called routine to completion.
    Over,
    /// Run to the end of the current routine and stop in its visible caller.
    Out,
}

/// Result of [`Plc::step_debug`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepOutcome {
    /// No scan is paused inside the PLC; nothing changed.
    Idle,
    /// Stopped before the 0-based source network.
    Paused(usize),
    /// The step finished the scan; outputs are published and the clock advanced.
    Complete,
}

/// One entry of the active call stack. Only return PCs and the caller/entry
/// networks are stored; routine names live once in [`Program::routines`], so a
/// scan without calls never allocates and the hot path copies a small struct.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StackFrame {
    pub(crate) entry: usize,
    pub(crate) call_pc: usize,
    pub(crate) return_pc: usize,
}

enum NetworkStep {
    Executed(usize),
    Breakpoint(usize),
}

/// Execution is resumable at network boundaries. No input resampling or time
/// advancement occurs while a scan is suspended.
pub struct Plc {
    layout: Layout,
    pub memory: Memory,
    pub program: Program,
    pub clock: Clock,
    pub timing: Timing,
    pub breakpoints: BTreeSet<usize>,
    pub last_cost_us: u64,
    mode: Mode,
    fault: Option<String>,
    paused: bool,
    first: bool,
    pc: usize,
    suspended: bool,
    phase_active: bool,
    step_paused: bool,
    last_phase: Option<ScanPhase>,
    stack: Vec<StackFrame>,
    cost: u64,
    generation: u64,
    pub metrics: ScanMetrics,
    wall_clock: Option<WallClock>,
    previous_scan_us: Option<u64>,
    scan_timing_us: u64,
}

#[cfg(not(target_arch = "wasm32"))]
fn native_wall_clock() -> Option<WallClock> {
    let base = std::time::Instant::now();
    Some(Box::new(move || {
        u64::try_from(base.elapsed().as_micros()).unwrap_or(u64::MAX)
    }))
}

#[cfg(target_arch = "wasm32")]
fn native_wall_clock() -> Option<WallClock> {
    None
}

fn layout_with_internal(layout: &Layout, program: &Program) -> Layout {
    fn visit(node: &Node, timers: &mut usize, counters: &mut usize) {
        match &node.operation {
            Operation::Block(block) => {
                for address in block.writes() {
                    match address.area {
                        Area::TimerQ | Area::TimerIn | Area::TimerPt | Area::TimerEt => {
                            *timers = (*timers).max(address.index.saturating_add(1));
                        }
                        Area::CounterQ | Area::CounterCv | Area::CounterDown => {
                            *counters = (*counters).max(address.index.saturating_add(1));
                        }
                        _ => {}
                    }
                }
            }
            Operation::Parallel(paths) => {
                for path in paths {
                    for child in path {
                        visit(child, timers, counters);
                    }
                }
            }
        }
    }
    let mut expanded = layout.clone();
    for network in &program.networks {
        for node in &network.nodes {
            visit(node, &mut expanded.timers, &mut expanded.counters);
        }
    }
    expanded
}

impl Plc {
    pub fn new(layout: &Layout, program: Program, timing: Timing) -> Result<Self, Error> {
        timing.validate()?;
        let expanded = layout_with_internal(layout, &program);
        Ok(Self {
            layout: layout.clone(),
            memory: Memory::new(&expanded),
            program,
            timing,
            clock: Clock::default(),
            breakpoints: BTreeSet::new(),
            mode: Mode::Stop,
            fault: None,
            paused: false,
            first: true,
            pc: 0,
            suspended: false,
            phase_active: false,
            step_paused: false,
            last_phase: None,
            stack: Vec::new(),
            cost: 0,
            last_cost_us: 0,
            generation: 0,
            metrics: ScanMetrics::default(),
            wall_clock: native_wall_clock(),
            previous_scan_us: None,
            scan_timing_us: 0,
        })
    }

    /// Current real scan measurements. The deterministic [`Snapshot`] does
    /// not carry them.
    pub fn metrics(&self) -> ScanMetrics {
        self.metrics
    }

    /// Whether a wall clock is configured for real scan measurements.
    pub fn metrics_enabled(&self) -> bool {
        self.wall_clock.is_some()
    }

    /// Current instant of the deterministic calendar clock in milliseconds
    /// since 1970-01-01T00:00:00 UTC. It advances with the virtual scan clock,
    /// starting at that fixed epoch until [`Plc::set_rtc_ms`] or `SET_RTC`.
    pub fn rtc_ms(&self) -> u64 {
        self.memory.rtc_base().saturating_add(self.clock.now_ms)
    }

    /// Current UTC calendar time from the virtual real-time clock.
    pub fn rtc_datetime(&self) -> DateTime {
        DateTime::from_epoch_ms(self.rtc_ms())
    }

    /// Sets the calendar clock so its current instant is `epoch_ms` (UTC
    /// milliseconds since 1970-01-01T00:00:00). It does not change the virtual
    /// elapsed clock used by timers and scan history. Instants earlier than
    /// the elapsed virtual time clamp to the fixed epoch plus elapsed time.
    pub fn set_rtc_ms(&mut self, epoch_ms: u64) {
        let base = epoch_ms.saturating_sub(self.clock.now_ms);
        self.memory.set_rtc_base(base);
    }

    /// Sets the calendar clock from validated UTC fields.
    pub fn set_rtc(&mut self, time: DateTime) -> Result<(), DateTimeError> {
        let epoch_ms = time.to_epoch_ms()?;
        self.set_rtc_ms(epoch_ms);
        Ok(())
    }

    /// Replaces or disables the wall clock used only for [`ScanMetrics`].
    /// Passing a browser-compatible clock enables measurement on wasm.
    pub fn set_wall_clock(&mut self, clock: Option<WallClock>) {
        self.wall_clock = clock;
        self.previous_scan_us = None;
        self.scan_timing_us = 0;
    }

    /// Clears the accumulated real scan measurements and any partial scan timing.
    pub fn reset_metrics(&mut self) {
        self.metrics = ScanMetrics::default();
        self.previous_scan_us = None;
        self.scan_timing_us = 0;
    }

    fn timing_start(&self) -> Option<u64> {
        self.wall_clock.as_ref().map(|clock| clock())
    }

    fn add_scan_timing(&mut self, started: Option<u64>) {
        let (Some(started), Some(clock)) = (started, self.wall_clock.as_ref()) else {
            return;
        };
        let elapsed = clock().saturating_sub(started);
        self.scan_timing_us = self.scan_timing_us.saturating_add(elapsed);
    }

    fn record_scan_metrics(&mut self) {
        if self.wall_clock.is_none() {
            return;
        }
        let elapsed = std::mem::take(&mut self.scan_timing_us);
        let period_us = self.timing.period_ms.saturating_mul(1_000);
        self.metrics.last_scan_us = elapsed;
        self.metrics.max_scan_us = self.metrics.max_scan_us.max(elapsed);
        self.metrics.jitter_us = self
            .previous_scan_us
            .map_or(0, |previous| elapsed.abs_diff(previous));
        self.previous_scan_us = Some(elapsed);
        if elapsed > period_us {
            self.metrics.overrun_count = self.metrics.overrun_count.saturating_add(1);
        }
    }

    fn finish_scan_timing(&mut self, started: Option<u64>, outcome: &Result<Outcome, Error>) {
        self.add_scan_timing(started);
        if matches!(outcome, Ok(Outcome::Complete) | Err(_)) {
            self.record_scan_metrics();
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }
    pub fn active_forces(&self) -> Vec<(Address, Value)> {
        self.memory.active_forces()
    }
    pub fn clear_forces(&mut self) {
        self.memory.clear_forces();
    }
    pub fn fault(&self) -> Option<&str> {
        self.fault.as_deref()
    }
    pub fn paused(&self) -> bool {
        self.paused
    }
    pub fn pause(&mut self) {
        self.paused = true;
    }
    pub fn breakpoint(&self) -> Option<usize> {
        if !self.suspended {
            return None;
        }
        self.program.networks.get(self.pc).map(|n| n.source)
    }

    /// Active call frames of the paused scan, from the main program down to
    /// the innermost routine. Returns an empty vector between scans (or when
    /// the scan is neither suspended at a breakpoint, stepping by phases nor
    /// paused by a debug step), so calling it has no per-scan allocation cost.
    /// Transparent compiler shims (POU call wrappers) are merged into their
    /// visible caller.
    pub fn call_stack(&self) -> Vec<CallFrame> {
        if !self.suspended && !self.phase_active && !self.step_paused {
            return Vec::new();
        }
        let source = |pc: usize| self.program.networks.get(pc).map(|n| n.source);
        let routine_end = |entry: usize| {
            self.program
                .routines
                .iter()
                .map(|routine| routine.entry)
                .filter(|&candidate| candidate > entry)
                .min()
                .unwrap_or(self.program.networks.len())
        };
        let visible_raw: Vec<Option<usize>> = std::iter::once(None)
            .chain(self.stack.iter().enumerate().filter_map(|(index, frame)| {
                let transparent = self
                    .program
                    .routine(frame.entry)
                    .is_some_and(|routine| routine.transparent);
                (!transparent).then_some(Some(index))
            }))
            .collect();

        let frame_bounds = |raw: Option<usize>| match raw {
            None => (0, self.program.main_len),
            Some(index) => {
                let entry = self.stack[index].entry;
                (entry, routine_end(entry))
            }
        };
        let mut frames = Vec::with_capacity(visible_raw.len());
        for (visible, &raw) in visible_raw.iter().enumerate() {
            let previous = if visible == 0 {
                None
            } else {
                visible_raw[visible - 1]
            };
            let Some(&raw_index) = raw.as_ref() else {
                frames.push(CallFrame {
                    routine: None,
                    entry: None,
                    call_source: None,
                    return_source: None,
                    source: None,
                });
                continue;
            };
            let first_raw = previous.map_or(0, |index| index + 1);
            let Some(frame) = self.stack.get(first_raw) else {
                continue;
            };
            let routine = self.program.routine(self.stack[raw_index].entry);
            let call_source = source(frame.call_pc);
            let (caller_start, caller_end) = frame_bounds(previous);
            let return_source = (frame.return_pc >= caller_start && frame.return_pc < caller_end)
                .then(|| source(frame.return_pc))
                .flatten();
            frames.push(CallFrame {
                routine: routine.map(|routine| routine.name.clone()),
                entry: Some(self.stack[raw_index].entry),
                call_source,
                return_source,
                source: None,
            });
        }

        let top_raw = self.stack.len().checked_sub(1);
        for index in 0..frames.len() {
            if index + 1 < frames.len() {
                frames[index].source = frames[index + 1].call_source;
            } else {
                // Transparent wrappers on top of the last visible frame still
                // belong to it, so use the current raw frame's bounds/source.
                let (start, end) = frame_bounds(top_raw);
                let in_bounds = self.pc >= start && self.pc < end;
                frames[index].source = in_bounds.then(|| source(self.pc)).flatten();
            }
        }
        frames
    }
    /// Last phase completed by [`Plc::step_phase`], or `None` after a normal
    /// scan, restart or mode change.
    pub fn phase(&self) -> Option<ScanPhase> {
        self.last_phase
    }
    /// Whether a phase-stepped scan has read inputs and still awaits more
    /// phases before writing outputs.
    pub fn phase_active(&self) -> bool {
        self.phase_active
    }
    /// Whether the paused scan is waiting at a network boundary produced by
    /// [`Plc::step_debug`].
    pub fn step_paused(&self) -> bool {
        self.step_paused
    }
    /// Whether the PLC is in RUN with a scan paused for debug stepping
    /// (breakpoint, phase or a previous debug step).
    pub fn can_debug_step(&self) -> bool {
        self.mode == Mode::Run && (self.suspended || self.phase_active || self.step_paused)
    }

    pub fn set_mode(&mut self, mode: Mode) -> Result<(), Error> {
        if mode == Mode::Run
            && let Some(reason) = &self.fault
        {
            return Err(Error::Invalid(format!(
                "Reinicie o CLP após a falha: {reason}"
            )));
        }
        if mode != Mode::Run {
            self.suspended = false;
            self.phase_active = false;
            self.step_paused = false;
            self.last_phase = None;
            self.stack.clear();
            self.scan_timing_us = 0;
            self.memory.publish(false);
        } else if self.mode != Mode::Run {
            self.first = true;
            self.scan_timing_us = 0;
        }
        self.mode = mode;
        self.paused = false;
        Ok(())
    }

    /// Captures the complete execution state: memory, instruction state,
    /// network power, clock, mode, suspension and fault.
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            memory: self.memory.clone(),
            networks: self.program.networks.iter().map(capture_network).collect(),
            clock: self.clock,
            mode: self.mode,
            fault: self.fault.clone(),
            paused: self.paused,
            first: self.first,
            pc: self.pc,
            suspended: self.suspended,
            phase_active: self.phase_active,
            step_paused: self.step_paused,
            last_phase: self.last_phase,
            stack: self.stack.clone(),
            cost: self.cost,
            last_cost_us: self.last_cost_us,
            generation: self.generation,
        }
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// Restores a snapshot captured from a PLC with the same compiled
    /// program. Breakpoints and timing configuration stay unchanged.
    pub fn restore(&mut self, snapshot: &Snapshot) -> Result<(), Error> {
        validate_program(&self.program, &snapshot.networks)?;
        apply_program(&mut self.program, &snapshot.networks)?;
        self.memory = snapshot.memory.clone();
        self.clock = snapshot.clock;
        self.mode = snapshot.mode;
        self.fault = snapshot.fault.clone();
        self.paused = snapshot.paused;
        self.first = snapshot.first;
        self.pc = snapshot.pc;
        self.suspended = snapshot.suspended;
        self.phase_active = snapshot.phase_active;
        self.step_paused = snapshot.step_paused;
        self.last_phase = snapshot.last_phase;
        self.stack = snapshot.stack.clone();
        self.cost = snapshot.cost;
        self.last_cost_us = snapshot.last_cost_us;
        self.generation = snapshot.generation;
        self.scan_timing_us = 0;
        Ok(())
    }

    pub fn restart(&mut self, cold: bool) {
        self.generation = self.generation.wrapping_add(1);
        self.mode = Mode::Stop;
        self.paused = false;
        self.suspended = false;
        self.phase_active = false;
        self.step_paused = false;
        self.last_phase = None;
        self.first = true;
        self.fault = None;
        self.clock = Clock::default();
        self.last_cost_us = 0;
        self.stack.clear();
        self.reset_metrics();
        self.memory.reset(cold);
        for network in &mut self.program.networks {
            network.powered = false;
            network.visited = false;
            for node in &mut network.nodes {
                node.reset(cold);
            }
        }
    }

    /// The state change of a STOP to RUN transition, the industrial warm start: memory that is
    /// not retentive goes back to zero and so does the internal state of every instruction (a
    /// running timer, the edge memory of a contact, the integral of a PID), while retentive memory
    /// and its timers and counters stay, and so do the inputs, which mirror the field. Unlike [`Plc::restart`] it keeps the clock, the mode and
    /// the forced values, because the machine was only stopped, not powered off.
    pub fn warm_start(&mut self) {
        self.suspended = false;
        self.phase_active = false;
        self.step_paused = false;
        self.last_phase = None;
        self.first = true;
        self.stack.clear();
        self.scan_timing_us = 0;
        self.memory.warm_start();
        for network in &mut self.program.networks {
            network.powered = false;
            network.visited = false;
            for node in &mut network.nodes {
                node.reset(false);
            }
        }
    }

    /// Replaces the compiled program atomically between two scans in RUN,
    /// preserving the process image, forces, clock, mode, timing and pause
    /// state. A scan in progress (phases, breakpoint or debug step) or another
    /// mode is refused, as is a program that does not fit the current memory.
    pub fn hot_swap(&mut self, program: Program) -> Result<(), Error> {
        if self.mode != Mode::Run {
            return Err(Error::Invalid("Hot-swap só é permitido em RUN".into()));
        }
        if self.suspended || self.phase_active || self.step_paused {
            return Err(Error::Invalid(
                "Hot-swap só é permitido entre dois scans".into(),
            ));
        }
        let expanded = layout_with_internal(&self.layout, &program);
        let fits = Area::ALL
            .into_iter()
            .all(|area| expanded.count(area) <= self.memory.capacity(area))
            && program_writes_fit(&program, &self.memory);
        if !fits {
            return Err(Error::Invalid(
                "O novo programa não cabe na memória do CLP".into(),
            ));
        }
        self.program = program;
        self.pc = 0;
        self.stack.clear();
        self.suspended = false;
        self.phase_active = false;
        self.step_paused = false;
        self.last_phase = None;
        self.cost = 0;
        self.last_cost_us = 0;
        self.scan_timing_us = 0;
        self.generation = self.generation.wrapping_add(1);
        for network in &mut self.program.networks {
            network.powered = false;
            network.visited = false;
            for node in &mut network.nodes {
                node.reset(false);
            }
        }
        Ok(())
    }

    pub fn scan(&mut self) -> Result<Outcome, Error> {
        if self.mode != Mode::Run || self.paused {
            return Ok(Outcome::Idle);
        }
        let started = self.timing_start();
        let result = self.execute(false);
        self.finish_scan_timing(started, &result);
        result
    }

    pub fn step(&mut self) -> Result<Outcome, Error> {
        if self.mode == Mode::Program {
            return Err(Error::Invalid(
                "Saia do modo PROGRAM para dar um passo".into(),
            ));
        }
        self.set_mode(Mode::Run)?;
        let started = self.timing_start();
        let result = self.execute(true);
        self.paused = true;
        self.finish_scan_timing(started, &result);
        result
    }

    /// Advances one observable phase of a scan. The first call reads inputs,
    /// each following call executes one network, and the last call writes
    /// outputs and advances the clock. Between phases the PLC stays paused;
    /// an explicit step or mode change may also resume the same scan.
    pub fn step_phase(&mut self) -> Result<PhaseOutcome, Error> {
        let started = self.timing_start();
        let result = self.advance_phase();
        if let Err(error) = &result {
            self.last_cost_us = self.cost;
            self.fault = Some(error.to_string());
            self.mode = Mode::Stop;
            self.suspended = false;
            self.phase_active = false;
            self.step_paused = false;
            self.last_phase = None;
            self.stack.clear();
            self.memory.publish(false);
        }
        if !matches!(&result, Ok(PhaseOutcome::Idle)) {
            self.add_scan_timing(started);
            if matches!(
                &result,
                Ok(PhaseOutcome::Phase(ScanPhase::WriteOutputs)) | Err(_)
            ) {
                self.record_scan_metrics();
            }
        }
        result
    }

    /// Executes one debugger step from a scan paused by breakpoint, phase or
    /// a previous debug step. Returns `Idle` when the PLC is not in RUN or no
    /// scan is paused inside it. The step ignores breakpoints while moving,
    /// never triggers `Outcome::Breakpoint`, and preserves the call stack so
    /// [`Plc::call_stack`] reflects the paused network. Transparent POU
    /// wrappers are never stopping points.
    pub fn step_debug(&mut self, kind: StepKind) -> Result<StepOutcome, Error> {
        let started = self.timing_start();
        let result = self.step_debug_inner(kind);
        if let Err(error) = &result {
            self.last_cost_us = self.cost;
            self.fault = Some(error.to_string());
            self.mode = Mode::Stop;
            self.suspended = false;
            self.phase_active = false;
            self.step_paused = false;
            self.last_phase = None;
            self.stack.clear();
            self.memory.publish(false);
        }
        if !matches!(&result, Ok(StepOutcome::Idle)) {
            self.add_scan_timing(started);
            if matches!(&result, Ok(StepOutcome::Complete) | Err(_)) {
                self.record_scan_metrics();
            }
        }
        result
    }

    fn step_debug_inner(&mut self, kind: StepKind) -> Result<StepOutcome, Error> {
        if self.mode != Mode::Run || !(self.suspended || self.phase_active || self.step_paused) {
            return Ok(StepOutcome::Idle);
        }
        self.timing.validate()?;
        let start_depth = self.visible_depth();
        self.suspended = false;
        self.phase_active = false;
        self.step_paused = false;
        self.paused = true;
        self.last_phase = None;
        loop {
            if !self.has_pending_networks() {
                self.finish_scan();
                self.paused = true;
                return Ok(StepOutcome::Complete);
            }
            self.execute_network(true)?;
            if !self.has_pending_networks() {
                self.finish_scan();
                self.paused = true;
                return Ok(StepOutcome::Complete);
            }
            let visible = self.top_raw_visible();
            let depth = self.visible_depth();
            let stop = match kind {
                StepKind::Into => visible,
                StepKind::Over => visible && depth <= start_depth,
                StepKind::Out => start_depth > 0 && visible && depth < start_depth,
            };
            if stop {
                let source = self
                    .program
                    .networks
                    .get(self.pc)
                    .map(|network| network.source)
                    .ok_or_else(|| Error::Invalid("Desvio fora do programa".into()))?;
                self.step_paused = true;
                self.paused = true;
                return Ok(StepOutcome::Paused(source));
            }
        }
    }

    fn is_transparent_entry(&self, entry: usize) -> bool {
        self.program
            .routine(entry)
            .is_some_and(|routine| routine.transparent)
    }

    fn visible_depth(&self) -> usize {
        self.stack
            .iter()
            .filter(|frame| !self.is_transparent_entry(frame.entry))
            .count()
    }

    fn top_raw_visible(&self) -> bool {
        match self.stack.last() {
            Some(frame) => !self.is_transparent_entry(frame.entry),
            None => true,
        }
    }

    fn advance_phase(&mut self) -> Result<PhaseOutcome, Error> {
        if self.mode != Mode::Run {
            return Ok(PhaseOutcome::Idle);
        }
        self.timing.validate()?;
        if !self.phase_active {
            if self.step_paused {
                self.step_paused = false;
                self.suspended = false;
                self.phase_active = true;
                self.paused = true;
            } else {
                self.paused = true;
                self.suspended = false;
                self.begin()?;
                self.phase_active = true;
                self.last_phase = Some(ScanPhase::ReadInputs);
                return Ok(PhaseOutcome::Phase(ScanPhase::ReadInputs));
            }
        }
        self.paused = true;
        if !self.has_pending_networks() {
            self.finish_scan();
            self.phase_active = false;
            self.suspended = false;
            self.step_paused = false;
            self.last_phase = Some(ScanPhase::WriteOutputs);
            return Ok(PhaseOutcome::Phase(ScanPhase::WriteOutputs));
        }
        match self.execute_network(false)? {
            NetworkStep::Breakpoint(source) => Ok(PhaseOutcome::Breakpoint(source)),
            NetworkStep::Executed(source) => {
                let phase = ScanPhase::ExecuteRung(source);
                self.last_phase = Some(phase);
                Ok(PhaseOutcome::Phase(phase))
            }
        }
    }

    fn execute(&mut self, stepping: bool) -> Result<Outcome, Error> {
        let result = self.run(stepping);
        if let Err(error) = &result {
            self.last_cost_us = self.cost;
            self.fault = Some(error.to_string());
            self.mode = Mode::Stop;
            self.suspended = false;
            self.phase_active = false;
            self.step_paused = false;
            self.last_phase = None;
            self.stack.clear();
            self.memory.publish(false);
        }
        result
    }

    fn begin(&mut self) -> Result<(), Error> {
        self.memory.capture();
        self.pc = 0;
        self.cost = 0;
        self.step_paused = false;
        self.stack.clear();
        for n in &mut self.program.networks {
            n.visited = false;
        }
        let t = self.clock.now_ms;
        for (index, v) in [
            self.first,
            true,
            false,
            t % 100 < 50,
            t % 500 < 250,
            t % 1000 < 500,
            false,
            false,
        ]
        .into_iter()
        .enumerate()
        {
            self.memory
                .write(Address::new(Area::System, index), Value::Bool(v))?;
        }
        Ok(())
    }

    fn has_pending_networks(&self) -> bool {
        !self.stack.is_empty() || self.pc < self.program.main_len
    }

    fn finish_scan(&mut self) {
        self.suspended = false;
        self.phase_active = false;
        self.step_paused = false;
        self.memory.publish(true);
        self.first = false;
        self.last_cost_us = self.cost;
        self.clock.scans = self.clock.scans.saturating_add(1);
        self.clock.now_ms = self.clock.now_ms.saturating_add(self.timing.period_ms);
        // Stamped with the clock at the end of the scan: the instant the
        // change becomes visible to the outside world.
        self.memory.observe(self.clock);
    }

    fn execute_network(&mut self, stepping: bool) -> Result<NetworkStep, Error> {
        let n = self
            .program
            .networks
            .get_mut(self.pc)
            .ok_or_else(|| Error::Invalid("Desvio fora do programa".into()))?;
        if !stepping && !self.suspended && self.breakpoints.contains(&n.source) {
            self.suspended = true;
            self.paused = true;
            return Ok(NetworkStep::Breakpoint(n.source));
        }
        self.suspended = false;
        // One microsecond per dispatch (including a network header).
        self.cost = self.cost.saturating_add(1);
        let mut image = ProgramImage(&mut self.memory);
        let mut ctx = Context {
            memory: &mut image,
            clock: self.clock,
            flow: Flow::Next,
            period_ms: self.timing.period_ms,
            resolution_ms: self.timing.resolution_ms,
        };
        n.powered = series(&mut n.nodes, &mut ctx, true, &mut self.cost)?;
        n.visited = true;
        if self.cost > self.timing.watchdog_us {
            return Err(Error::Watchdog {
                rung: n.source + 1,
                limit_us: self.timing.watchdog_us,
            });
        }
        let source = n.source;
        self.pc = match ctx.flow {
            Flow::Next => self.pc + 1,
            Flow::Jump(target) => target,
            Flow::Call(target) => {
                if self.stack.len() >= 128 {
                    return Err(Error::Invalid("Pilha de chamadas excedida".into()));
                }
                self.stack.push(StackFrame {
                    entry: target,
                    call_pc: self.pc,
                    return_pc: self.pc + 1,
                });
                target
            }
            Flow::Return => self
                .stack
                .pop()
                .map_or(self.program.main_len, |frame| frame.return_pc),
        };
        Ok(NetworkStep::Executed(source))
    }

    fn run(&mut self, stepping: bool) -> Result<Outcome, Error> {
        self.timing.validate()?;
        let resuming = self.suspended || self.phase_active || self.step_paused;
        self.phase_active = false;
        self.step_paused = false;
        self.last_phase = None;
        if !resuming {
            self.begin()?;
        }
        while self.has_pending_networks() {
            match self.execute_network(stepping)? {
                NetworkStep::Breakpoint(source) => return Ok(Outcome::Breakpoint(source)),
                NetworkStep::Executed(_) => {}
            }
        }
        self.finish_scan();
        Ok(Outcome::Complete)
    }
}

struct ProgramImage<'a>(&'a mut Memory);

impl ProcessImage for ProgramImage<'_> {
    fn read(&self, a: Address) -> Result<Value, Error> {
        self.0.logic_read(a)
    }
    fn write(&mut self, a: Address, value: Value) -> Result<(), Error> {
        ProcessImage::write(self.0, a, value)
    }
    fn rtc_base_ms(&self) -> u64 {
        self.0.rtc_base()
    }
    fn set_rtc_base_ms(&mut self, base_ms: u64) -> Result<(), Error> {
        self.0.set_rtc_base(base_ms);
        Ok(())
    }
}

fn program_writes_fit(program: &Program, memory: &Memory) -> bool {
    fn visit(node: &Node, memory: &Memory) -> bool {
        match &node.operation {
            Operation::Block(block) => block.writes().into_iter().all(|a| memory.contains(a)),
            Operation::Parallel(paths) => paths.iter().flatten().all(|child| visit(child, memory)),
        }
    }
    program
        .networks
        .iter()
        .all(|network| network.nodes.iter().all(|node| visit(node, memory)))
}

fn series(
    nodes: &mut [Node],
    ctx: &mut Context<'_>,
    mut power: bool,
    cost: &mut u64,
) -> Result<bool, Error> {
    for node in nodes {
        *cost = cost.saturating_add(1);
        power = match &mut node.operation {
            Operation::Block(block) => block.execute(ctx, power)?,
            Operation::Parallel(paths) => {
                let mut joined = false;
                for path in paths {
                    // No short circuit: edge detectors and timers in every path must update.
                    joined |= series(path, ctx, power, cost)?;
                }
                joined
            }
        };
        node.powered = power;
        if ctx.flow != Flow::Next {
            break;
        }
    }
    Ok(power)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Network, Node, Operand, Operation, Outcome, PhaseOutcome, Program, Registry, ScanPhase,
        Timing,
    };

    type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

    fn layout() -> Layout {
        Layout {
            inputs: 0,
            outputs: 0,
            analog_inputs: 0,
            analog_outputs: 0,
            markers: 0,
            words: 1,
            dwords: 0,
            reals: 0,
            times: 0,
            timers: 0,
            counters: 0,
        }
    }

    fn timing() -> Timing {
        Timing {
            period_ms: 10,
            resolution_ms: 1,
            watchdog_us: 100_000,
        }
    }

    fn bad_call_program() -> Result<Program> {
        let call = Registry::standard().create("CALL", &[Operand::Target(5)])?;
        Ok(Program {
            networks: vec![Network {
                nodes: vec![Node::new(Operation::Block(call))],
                source: 0,
                powered: false,
                visited: false,
            }],
            main_len: 1,
            routines: Vec::new(),
        })
    }

    #[test]
    fn fault_while_suspended_inside_call_clears_stack() -> Result {
        let mut plc = Plc::new(&layout(), bad_call_program()?, timing())?;
        plc.set_mode(Mode::Run)?;
        assert!(plc.scan().is_err());
        assert_eq!(plc.mode(), Mode::Stop);
        assert!(plc.stack.is_empty(), "fault must drop stale call frames");
        assert!(plc.snapshot().stack.is_empty());
        assert!(plc.call_stack().is_empty());
        Ok(())
    }

    #[test]
    fn phase_fault_clears_pushed_stack_frames() -> Result {
        let mut plc = Plc::new(&layout(), bad_call_program()?, timing())?;
        plc.set_mode(Mode::Run)?;
        assert!(matches!(
            plc.step_phase()?,
            PhaseOutcome::Phase(ScanPhase::ReadInputs)
        ));
        assert!(matches!(
            plc.step_phase()?,
            PhaseOutcome::Phase(ScanPhase::ExecuteRung(0))
        ));
        assert!(
            !plc.stack.is_empty(),
            "the CALL pushed a frame before the fault"
        );
        assert!(plc.step_phase().is_err());
        assert_eq!(plc.mode(), Mode::Stop);
        assert!(plc.stack.is_empty(), "phase fault must drop call frames");
        assert!(plc.snapshot().stack.is_empty());
        assert!(plc.call_stack().is_empty());
        Ok(())
    }

    #[test]
    fn successful_scan_leaves_no_frames() -> Result {
        let mut program = bad_call_program()?;
        program.networks[0].nodes.clear();
        let mut plc = Plc::new(&layout(), program, timing())?;
        plc.set_mode(Mode::Run)?;
        assert_eq!(plc.scan()?, Outcome::Complete);
        assert!(plc.stack.is_empty());
        Ok(())
    }

    #[test]
    fn debug_step_fault_clears_stack_and_pause() -> Result {
        let mut plc = Plc::new(&layout(), bad_call_program()?, timing())?;
        plc.breakpoints.insert(0);
        plc.set_mode(Mode::Run)?;
        assert_eq!(plc.scan()?, Outcome::Breakpoint(0));
        assert!(plc.step_debug(crate::StepKind::Into).is_err());
        assert_eq!(plc.mode(), Mode::Stop);
        assert!(plc.stack.is_empty());
        assert!(!plc.step_paused);
        assert!(plc.snapshot().stack.is_empty());
        assert!(plc.call_stack().is_empty());
        Ok(())
    }
}
