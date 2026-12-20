//! Runtime execution backend abstraction and the default embedded engine.
use super::{FrameSnapshot, Result};
use crate::{Error, Event, Project, Simulation};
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
    /// Force with an explicit reason; backends without metadata ignore the reason.
    fn force_with_reason(
        &mut self,
        address: Address,
        value: Option<Value>,
        _reason: &str,
    ) -> Result<()> {
        self.force(address, value)
    }
    fn clear_forces(&mut self) -> Result<()>;
    /// Enable or disable one force-table row without removing it.
    fn set_force_enabled(&mut self, _address: Address, _enabled: bool) -> Result<()> {
        Err(Error::Invalid(
            "Backend não suporta tabela global de forçamentos".into(),
        ))
    }
    /// Enable or disable every force-table row.
    fn set_all_forces_enabled(&mut self, _enabled: bool) -> Result<()> {
        Err(Error::Invalid(
            "Backend não suporta tabela global de forçamentos".into(),
        ))
    }
    /// Replace the reason of one force-table row.
    fn set_force_reason(&mut self, _address: Address, _reason: &str) -> Result<()> {
        Err(Error::Invalid(
            "Backend não suporta tabela global de forçamentos".into(),
        ))
    }
    fn input(&mut self, address: Address, value: Value) -> Result<()>;
    fn set_control(&mut self, name: &str, value: Value) -> Result<()>;
    fn inject(&mut self, name: &str, fault: Option<Fault>) -> Result<()>;
    fn event(&mut self, event: &Event) -> Result<()>;
    fn scheduled_event(&mut self, event: &Event) -> Result<()>;
    fn restart(&mut self, cold: bool) -> Result<()>;
    fn hot_swap(&mut self, project: &Project) -> Result<()>;
    /// Download a full project into the PLC (refused in RUN).
    fn download(&mut self, _project: &Project) -> Result<()> {
        Err(Error::Invalid(
            "Backend não suporta download de projeto".into(),
        ))
    }
    /// Acknowledge one alarm by name; returns whether an acknowledgment was recorded.
    fn ack_alarm(&mut self, _name: &str) -> Result<bool> {
        Err(Error::Invalid(
            "Backend não suporta reconhecimento de alarmes".into(),
        ))
    }
    /// Acknowledge every pending alarm; returns how many were acknowledged.
    fn ack_all_alarms(&mut self) -> Result<usize> {
        Err(Error::Invalid(
            "Backend não suporta reconhecimento de alarmes".into(),
        ))
    }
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
        self.sim.pause();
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

    fn force_with_reason(
        &mut self,
        address: Address,
        value: Option<Value>,
        reason: &str,
    ) -> Result<()> {
        self.sim.force_with_reason(address, value, reason)
    }

    fn clear_forces(&mut self) -> Result<()> {
        self.sim.clear_forces()
    }

    fn set_force_enabled(&mut self, address: Address, enabled: bool) -> Result<()> {
        self.sim.set_force_enabled(address, enabled)
    }

    fn set_all_forces_enabled(&mut self, enabled: bool) -> Result<()> {
        self.sim.set_all_forces_enabled(enabled)
    }

    fn set_force_reason(&mut self, address: Address, reason: &str) -> Result<()> {
        self.sim.set_force_reason(address, reason)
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

    fn download(&mut self, project: &Project) -> Result<()> {
        self.sim.download(project)
    }

    fn ack_alarm(&mut self, name: &str) -> Result<bool> {
        self.sim.ack_alarm(name)
    }

    fn ack_all_alarms(&mut self) -> Result<usize> {
        Ok(self.sim.ack_all_alarms())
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
