//! Cross reference: which rungs read or write each address.
use clp_core::{Address, Area};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Access {
    Read,
    Write,
}

/// One use of an address. `rung` is the 0-based index of the rung in the
/// [`Diagram`](crate::Diagram), the same number used by breakpoints. Rungs
/// inside a function block definition are reported where they are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Reference {
    pub rung: usize,
    pub access: Access,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CrossReference {
    map: BTreeMap<Address, BTreeSet<Reference>>,
}

/// Timer and counter fields (`T0.ET`, `C0.CV`...) share the entry of their
/// instance, so a tooltip on any field finds the rung that runs the block.
pub fn instance(address: Address) -> Address {
    let area = match address.area {
        Area::TimerIn | Area::TimerPt | Area::TimerEt => Area::TimerQ,
        Area::CounterCv | Area::CounterDown => Area::CounterQ,
        area => area,
    };
    Address::new(area, address.index)
}

impl CrossReference {
    pub(crate) fn insert(&mut self, address: Address, rung: usize, access: Access) {
        self.map
            .entry(instance(address))
            .or_default()
            .insert(Reference { rung, access });
    }

    /// Every use of `address`, ordered by rung and then by access.
    pub fn get(&self, address: Address) -> impl Iterator<Item = Reference> + '_ {
        self.map
            .get(&instance(address))
            .into_iter()
            .flatten()
            .copied()
    }

    /// Distinct rungs, in order, that use `address` with `access`.
    pub fn rungs(&self, address: Address, access: Access) -> Vec<usize> {
        self.get(address)
            .filter(|r| r.access == access)
            .map(|r| r.rung)
            .collect()
    }

    pub fn writers(&self, address: Address) -> Vec<usize> {
        self.rungs(address, Access::Write)
    }

    pub fn readers(&self, address: Address) -> Vec<usize> {
        self.rungs(address, Access::Read)
    }

    /// Addresses (instances for timers and counters) used by `rung`.
    pub fn in_rung(&self, rung: usize) -> impl Iterator<Item = (Address, Access)> + '_ {
        self.map.iter().flat_map(move |(&address, uses)| {
            uses.iter()
                .filter(move |r| r.rung == rung)
                .map(move |r| (address, r.access))
        })
    }

    pub fn iter(&self) -> impl Iterator<Item = (Address, &BTreeSet<Reference>)> {
        self.map.iter().map(|(&a, uses)| (a, uses))
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}
