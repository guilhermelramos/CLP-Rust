//! Virtual device shared by the CLI network servers. Each request sees a
//! single, committed simulation state and scans advance on a separate timer.
use anyhow::Result;
use clp_core::Mode;
use clp_scenario::{Event, Project, Simulation};
use std::{collections::VecDeque, sync::Mutex};

pub(crate) struct Device {
    pub(crate) sim: Mutex<Simulation>,
    pub(crate) writable: bool,
}

impl Device {
    pub(crate) fn new(project: &Project, writable: bool) -> Result<Self> {
        let mut sim = Simulation::new(project)?;
        for warning in &sim.warnings {
            eprintln!("Aviso: {warning}");
        }
        sim.mode(Mode::Run)?;
        Ok(Self {
            sim: Mutex::new(sim),
            writable,
        })
    }

    pub(crate) fn tick(&self, events: &mut VecDeque<Event>) -> Result<()> {
        let mut sim = self
            .sim
            .lock()
            .map_err(|_| anyhow::anyhow!("Simulação indisponível"))?;
        while let Some(event) = events.front()
            && event.at_ms <= sim.next_scan_ms
        {
            sim.scheduled_event(event)?;
            events.pop_front();
        }
        sim.tick(false)?;
        Ok(())
    }

    pub(crate) fn writable(&self) -> bool {
        self.writable
    }

    pub(crate) fn with_sim<T>(&self, f: impl FnOnce(&mut Simulation) -> T) -> Option<T> {
        let mut sim = self.sim.lock().ok()?;
        Some(f(&mut sim))
    }
}
