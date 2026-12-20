//! Deterministic PLC execution. No file, UI or wall-clock dependencies.
mod force;
mod instructions;
mod memory;
mod metrics;
mod pid_tune;
mod runtime;
mod snapshot;
pub use force::*;
pub use instructions::*;
pub use memory::Memory;
pub use metrics::*;
pub use pid_tune::*;
pub use runtime::*;
pub use snapshot::{Snapshot, SnapshotHistory};
mod datetime;
mod types;
pub use datetime::{DateTime, DateTimeError};
pub use types::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Program,
    Stop,
    Run,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Clock {
    pub now_ms: u64,
    pub scans: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Next,
    Jump(usize),
    Call(usize),
    Return,
}

pub trait ProcessImage {
    fn read(&self, address: Address) -> Result<Value, Error>;
    fn write(&mut self, address: Address, value: Value) -> Result<(), Error>;
    /// Base instant of the deterministic calendar clock in milliseconds since
    /// 1970-01-01 UTC. The current calendar time is this base plus the virtual
    /// `Clock::now_ms`. Process images without a calendar clock report the
    /// epoch.
    fn rtc_base_ms(&self) -> u64 {
        0
    }
    /// Sets the base instant of the calendar clock, so that the current instant
    /// becomes `base_ms + Clock::now_ms`. Custom process images may refuse.
    fn set_rtc_base_ms(&mut self, _base_ms: u64) -> Result<(), Error> {
        Err(Error::Invalid(
            "Relógio de data/hora não disponível neste processo".into(),
        ))
    }
}

pub struct Context<'a> {
    pub memory: &'a mut dyn ProcessImage,
    pub clock: Clock,
    pub period_ms: u64,
    pub resolution_ms: u64,
    pub flow: Flow,
}

pub trait Instruction: Send {
    fn execute(&mut self, ctx: &mut Context<'_>, power: bool) -> Result<bool, Error>;
    fn restart(&mut self, _cold: bool) {}
    /// Opaque state used by [`Plc::snapshot`]. Stateful custom instructions
    /// should return `Some` bytes and restore them; the default is stateless.
    fn snapshot(&self) -> Option<Vec<u8>> {
        None
    }
    /// Restores bytes previously returned by [`Instruction::snapshot`].
    fn restore(&mut self, _state: Option<&[u8]>) -> Result<(), Error> {
        Ok(())
    }
    /// Addresses written by this instruction. Timers and counters report
    /// their instance (`TimerQ`/`CounterQ`). Every other address operand is a
    /// read. Used by tooling such as the cross reference; never by the scan.
    fn writes(&self) -> Vec<Address> {
        Vec::new()
    }
    /// Rebases jump/call targets at or above `threshold` by `offset`.
    /// Used when two compiled programs are concatenated into one scan.
    fn shift_targets(&mut self, _threshold: usize, _offset: usize) {}
    /// Rewrites every jump/call target through `map`. Used by the POU linker
    /// to resolve placeholder call targets and rebase routines.
    fn remap_targets(&mut self, _map: &mut dyn FnMut(usize) -> usize) {}
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Watchdog excedido na rede {rung} ({limit_us} µs)")]
    Watchdog { rung: usize, limit_us: u64 },
    #[error("Endereço fora da área configurada: {0:?}")]
    Address(Address),
    #[error("Esperado {expected:?}, encontrado {actual:?}")]
    Type {
        expected: DataType,
        actual: DataType,
    },
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Arithmetic(String),
    #[error("Índice {index} fora dos limites do array (válidos: {low}..{high})")]
    ArrayIndex { index: i64, low: i32, high: i32 },
}
