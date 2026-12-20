//! Complete PLC snapshots and periodic history for deterministic time travel.
use crate::runtime::StackFrame;
use crate::{
    Address, Clock, Error, Memory, Mode, Network, Node, Operation, Plc, ProcessImage, Program,
    ScanPhase, Value,
};
use std::collections::VecDeque;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum OperationState {
    Block(Option<Vec<u8>>),
    Parallel(Vec<Vec<NodeState>>),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NodeState {
    pub(crate) powered: bool,
    pub(crate) operation: OperationState,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NetworkState {
    pub(crate) powered: bool,
    pub(crate) visited: bool,
    pub(crate) nodes: Vec<NodeState>,
}

pub(crate) fn capture_network(network: &Network) -> NetworkState {
    NetworkState {
        powered: network.powered,
        visited: network.visited,
        nodes: network.nodes.iter().map(capture_node).collect(),
    }
}

fn capture_node(node: &Node) -> NodeState {
    let operation = match &node.operation {
        Operation::Block(block) => OperationState::Block(block.snapshot()),
        Operation::Parallel(paths) => OperationState::Parallel(
            paths
                .iter()
                .map(|path| path.iter().map(capture_node).collect())
                .collect(),
        ),
    };
    NodeState {
        powered: node.powered,
        operation,
    }
}

fn incompatible() -> Error {
    Error::Invalid("Snapshot incompatível com o programa".into())
}

fn validate_node(node: &Node, state: &NodeState) -> Result<(), Error> {
    match (&node.operation, &state.operation) {
        (Operation::Block(_), OperationState::Block(_)) => Ok(()),
        (Operation::Parallel(paths), OperationState::Parallel(saved)) => {
            if paths.len() != saved.len() {
                return Err(incompatible());
            }
            for (path, saved_path) in paths.iter().zip(saved) {
                if path.len() != saved_path.len() {
                    return Err(incompatible());
                }
                for (node, saved_node) in path.iter().zip(saved_path) {
                    validate_node(node, saved_node)?;
                }
            }
            Ok(())
        }
        _ => Err(incompatible()),
    }
}

pub(crate) fn validate_program(program: &Program, states: &[NetworkState]) -> Result<(), Error> {
    if program.networks.len() != states.len() {
        return Err(incompatible());
    }
    for (network, state) in program.networks.iter().zip(states) {
        if network.nodes.len() != state.nodes.len() {
            return Err(incompatible());
        }
        for (node, saved) in network.nodes.iter().zip(&state.nodes) {
            validate_node(node, saved)?;
        }
    }
    Ok(())
}

fn apply_node(node: &mut Node, state: &NodeState) -> Result<(), Error> {
    node.powered = state.powered;
    match (&mut node.operation, &state.operation) {
        (Operation::Block(block), OperationState::Block(bytes)) => {
            block.restore(bytes.as_deref())?
        }
        (Operation::Parallel(paths), OperationState::Parallel(saved)) => {
            for (path, saved_path) in paths.iter_mut().zip(saved) {
                for (node, saved_node) in path.iter_mut().zip(saved_path) {
                    apply_node(node, saved_node)?;
                }
            }
        }
        _ => return Err(incompatible()),
    }
    Ok(())
}

pub(crate) fn apply_program(program: &mut Program, states: &[NetworkState]) -> Result<(), Error> {
    for (network, state) in program.networks.iter_mut().zip(states) {
        network.powered = state.powered;
        network.visited = state.visited;
        for (node, saved) in network.nodes.iter_mut().zip(&state.nodes) {
            apply_node(node, saved)?;
        }
    }
    Ok(())
}

/// Complete execution state of a [`Plc`], including memory, timers, counters,
/// edge detectors, PID state, network power, clock, mode, suspension and
/// fault. Breakpoints and timing configuration are not part of the snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub(crate) memory: Memory,
    pub(crate) networks: Vec<NetworkState>,
    pub(crate) clock: Clock,
    pub(crate) mode: Mode,
    pub(crate) fault: Option<String>,
    pub(crate) paused: bool,
    pub(crate) first: bool,
    pub(crate) pc: usize,
    pub(crate) suspended: bool,
    pub(crate) phase_active: bool,
    pub(crate) step_paused: bool,
    pub(crate) last_phase: Option<ScanPhase>,
    pub(crate) stack: Vec<StackFrame>,
    pub(crate) cost: u64,
    pub(crate) last_cost_us: u64,
    pub(crate) generation: u64,
}

impl Snapshot {
    pub fn clock(&self) -> Clock {
        self.clock
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    pub fn phase(&self) -> Option<ScanPhase> {
        self.last_phase
    }

    pub fn phase_active(&self) -> bool {
        self.phase_active
    }

    pub fn fault(&self) -> Option<&str> {
        self.fault.as_deref()
    }

    pub fn memory(&self) -> &Memory {
        &self.memory
    }

    pub fn read(&self, address: Address) -> Result<Value, Error> {
        self.memory.read(address)
    }

    pub fn physical(&self, address: Address) -> Result<Value, Error> {
        self.memory.physical(address)
    }

    pub fn effective(&self, address: Address) -> Result<Value, Error> {
        self.memory.effective(address)
    }

    pub fn forced(&self, address: Address) -> Option<Value> {
        self.memory.forced(address)
    }

    pub fn active_forces(&self) -> Vec<(Address, Value)> {
        self.memory.active_forces()
    }
}

/// Bounded ring of snapshots captured at scans that are multiples of `every`.
/// Capture is deterministic and ignores repeated or out-of-order scans; going
/// back in time with [`Plc::restore`] discards future entries at the next
/// matching capture. A [`Plc::restart`] starts a new generation, so the next
/// capture discards every snapshot from the previous run.
#[derive(Debug, Clone)]
pub struct SnapshotHistory {
    every: u64,
    capacity: usize,
    entries: VecDeque<Snapshot>,
}

impl SnapshotHistory {
    pub fn new(every: u64, capacity: usize) -> Result<Self, Error> {
        if every == 0 || capacity == 0 {
            return Err(Error::Invalid(
                "Intervalo e capacidade do histórico devem ser positivos".into(),
            ));
        }
        Ok(Self {
            every,
            capacity,
            entries: VecDeque::new(),
        })
    }

    pub fn every(&self) -> u64 {
        self.every
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Captures the current state when the scan count is a multiple of
    /// `every` and that scan is not already the latest snapshot.
    pub fn capture(&mut self, plc: &Plc) -> bool {
        if self
            .entries
            .back()
            .is_some_and(|snapshot| snapshot.generation != plc.generation())
        {
            self.entries.clear();
        }
        let scan = plc.clock.scans;
        if !scan.is_multiple_of(self.every) {
            return false;
        }
        if let Some(last) = self.entries.back() {
            if last.clock.scans == scan {
                return false;
            }
            while self
                .entries
                .back()
                .is_some_and(|snapshot| snapshot.clock.scans > scan)
            {
                self.entries.pop_back();
            }
            if self
                .entries
                .back()
                .is_some_and(|snapshot| snapshot.clock.scans == scan)
            {
                return false;
            }
        }
        if self.entries.len() == self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back(plc.snapshot());
        true
    }

    pub fn at_scan(&self, scan: u64) -> Option<&Snapshot> {
        self.entries.iter().find(|s| s.clock.scans == scan)
    }

    pub fn latest(&self) -> Option<&Snapshot> {
        self.entries.back()
    }

    pub fn snapshots(&self) -> impl Iterator<Item = &Snapshot> {
        self.entries.iter()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
