use clp_core::{Address, FORCE_AREAS, Value};
use std::collections::BTreeMap;

/// One row of the global force table.
///
/// The row keeps the forced value, whether it is currently applied to the I/O
/// layer, the virtual PLC instant when it was last set or enabled, and a short
/// reason (manual note, fault hunt, scenario, ...). Disabling a row releases
/// only its effect; the row stays in the table until removed or cleared.
#[derive(Debug, Clone, PartialEq)]
pub struct ForceEntry {
    pub address: Address,
    pub value: Value,
    pub enabled: bool,
    /// Virtual PLC clock instant (ms) of the last set or enable operation.
    pub at_ms: u64,
    pub reason: String,
}

/// Global force table stored beside the core [`clp_core::ForceLayer`].
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct ForceTable {
    entries: BTreeMap<Address, ForceEntry>,
}

impl ForceTable {
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn get(&self, address: Address) -> Option<&ForceEntry> {
        self.entries.get(&address)
    }

    pub(crate) fn get_mut(&mut self, address: Address) -> Option<&mut ForceEntry> {
        self.entries.get_mut(&address)
    }

    pub(crate) fn insert(&mut self, entry: ForceEntry) {
        self.entries.insert(entry.address, entry);
    }

    pub(crate) fn remove(&mut self, address: Address) -> Option<ForceEntry> {
        self.entries.remove(&address)
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }

    /// Rows in [`FORCE_AREAS`] order and index order, independent of insertion order.
    pub(crate) fn entries(&self) -> Vec<ForceEntry> {
        let mut entries: Vec<ForceEntry> = self.entries.values().cloned().collect();
        entries.sort_by_key(|entry| {
            let area = FORCE_AREAS
                .iter()
                .position(|candidate| *candidate == entry.address.area)
                .unwrap_or(FORCE_AREAS.len());
            (area, entry.address.index)
        });
        entries
    }
}
