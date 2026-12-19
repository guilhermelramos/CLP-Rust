//! Runtime execution backend abstraction and the default embedded engine.
use super::{FrameSnapshot, Result};
use crate::{Event, Project, Simulation};
use clp_core::{Address, Mode, Outcome, PhaseOutcome, Value};
use clp_plant::Fault;
use std::collections::BTreeSet;

/// Execution engine behind the desktop runtime thread.
///
/// The worker owns one backend and drives it through the same paced commands
/// exposed to the UI. [`EmbeddedRustBackend`] runs the built-in deterministic
/// PLC in-process; optional backends may exchange the virtual field with an
/// external controller instead.
pub trait PlcRuntimeBackend: Send {
    fn mode(&self) -> Mode;
    fn set_mode(&mut self, mode: Mode) -> Result<()>;
    fn pause(&mut self);
    fn paused(&self) -> bool;
    fn phase_active(&self) -> bool;
    fn powered(&self) -> bool;
    fn period_ms(&self) -> u64;

    /// Advance one scan, or one single-step scan when `single_step` is true.
    fn tick(&mut self, single_step: bool) -> Result<Outcome>;
    /// Advance one observable phase of a scan.
    fn step_phase(&mut self) -> Result<PhaseOutcome>;

    fn force(&mut self, address: Address, value: Option<Value>) -> Result<()>;
    fn clear_forces(&mut self) -> Result<()>;
    fn input(&mut self, address: Address, value: Value) -> Result<()>;
    fn set_control(&mut self, name: &str, value: Value) -> Result<()>;
    fn inject(&mut self, name: &str, fault: Option<Fault>) -> Result<()>;
    fn event(&mut self, event: &Event) -> Result<()>;
    fn scheduled_event(&mut self, event: &Event) -> Result<()>;
    fn restart(&mut self, cold: bool) -> Result<()>;
    fn hot_swap(&mut self, project: &Project) -> Result<()>;
    fn set_breakpoints(&mut self, breakpoints: BTreeSet<usize>) -> Result<()>;
    /// Capture the current engine, plant and process image as a frame.
    fn frame(&self, sequence: u64) -> FrameSnapshot;
}

/// Default backend: the built-in Rust engine running in-process.
///
/// It keeps headless execution and step-by-step behavior, including phase
/// stepping and breakpoints, identical to [`Simulation`].
pub struct EmbeddedRustBackend {
    sim: Simulation,
}

impl EmbeddedRustBackend {
    pub fn new(project: &Project) -> Result<Self> {
        Ok(Self {
            sim: Simulation::new(project)?,
        })
    }

    pub fn from_simulation(sim: Simulation) -> Self {
        Self { sim }
    }

    pub fn simulation(&self) -> &Simulation {
        &self.sim
    }

    pub fn into_simulation(self) -> Simulation {
        self.sim
    }
}

impl PlcRuntimeBackend for EmbeddedRustBackend {
    fn mode(&self) -> Mode {
        self.sim.plc.mode()
    }

    fn set_mode(&mut self, mode: Mode) -> Result<()> {
        self.sim.mode(mode)
    }

    fn pause(&mut self) {
        self.sim.plc.pause();
    }

    fn paused(&self) -> bool {
        self.sim.plc.paused()
    }

    fn phase_active(&self) -> bool {
        self.sim.plc.phase_active()
    }

    fn powered(&self) -> bool {
        self.sim.plant.powered()
    }

    fn period_ms(&self) -> u64 {
        self.sim.plc.timing.period_ms
    }

    fn tick(&mut self, single_step: bool) -> Result<Outcome> {
        self.sim.tick(single_step)
    }

    fn step_phase(&mut self) -> Result<PhaseOutcome> {
        self.sim.step_phase()
    }

    fn force(&mut self, address: Address, value: Option<Value>) -> Result<()> {
        self.sim.force(address, value)
    }

    fn clear_forces(&mut self) -> Result<()> {
        self.sim.clear_forces()
    }

    fn input(&mut self, address: Address, value: Value) -> Result<()> {
        self.sim.input(address, value)
    }

    fn set_control(&mut self, name: &str, value: Value) -> Result<()> {
        self.sim.set_control(name, value)
    }

    fn inject(&mut self, name: &str, fault: Option<Fault>) -> Result<()> {
        self.sim.inject(name, fault)
    }

    fn event(&mut self, event: &Event) -> Result<()> {
        self.sim.event(event)
    }

    fn scheduled_event(&mut self, event: &Event) -> Result<()> {
        self.sim.scheduled_event(event)
    }

    fn restart(&mut self, cold: bool) -> Result<()> {
        self.sim.restart(cold)
    }

    fn hot_swap(&mut self, project: &Project) -> Result<()> {
        self.sim.hot_swap(project)
    }

    fn set_breakpoints(&mut self, breakpoints: BTreeSet<usize>) -> Result<()> {
        self.sim.plc.breakpoints = breakpoints;
        Ok(())
    }

    fn frame(&self, sequence: u64) -> FrameSnapshot {
        FrameSnapshot::capture(&self.sim, sequence)
    }
}

/// Shared helper for backends that do not implement a command.
#[cfg(feature = "modbus-backend")]
pub(super) fn unsupported<T>(command: &str) -> Result<T> {
    Err(super::Error::Invalid(format!(
        "O backend externo não suporta {command}"
    )))
}
