use crate::{Address, Area, Error, Layout, Value};

/// I/O areas that accept forcing, in the stable order used by [`ForceLayer::active`].
pub const FORCE_AREAS: [Area; 4] = [
    Area::Input,
    Area::AnalogInput,
    Area::Output,
    Area::AnalogOutput,
];

#[derive(Debug, Clone, PartialEq)]
struct Bank {
    area: Area,
    /// One mask bit per cell: true when `values[index]` overrides the image.
    mask: Vec<bool>,
    values: Vec<Value>,
}

impl Bank {
    fn new(area: Area, count: usize) -> Self {
        Self {
            area,
            mask: vec![false; count],
            values: vec![area.kind().zero(); count],
        }
    }

    fn forced(&self, index: usize) -> Option<Value> {
        (self.mask.get(index) == Some(&true)).then(|| self.values[index])
    }

    fn clear(&mut self) {
        self.mask.fill(false);
        self.values.fill(self.area.kind().zero());
    }
}

/// Forced values kept apart from the process image and the physical field.
///
/// Each of the four I/O areas has its own mask and value bank. Input forces
/// override what the program reads; output forces override what reaches the
/// field after the program runs. A force remains until released or until a
/// cold restart clears the layer.
#[derive(Debug, Clone, PartialEq)]
pub struct ForceLayer {
    banks: [Bank; 4],
}

impl ForceLayer {
    pub fn new(layout: &Layout) -> Self {
        Self {
            banks: FORCE_AREAS.map(|area| Bank::new(area, layout.count(area))),
        }
    }

    fn bank(&self, area: Area) -> Option<&Bank> {
        FORCE_AREAS
            .iter()
            .position(|&candidate| candidate == area)
            .map(|index| &self.banks[index])
    }

    fn bank_mut(&mut self, area: Area) -> Option<&mut Bank> {
        FORCE_AREAS
            .iter()
            .position(|&candidate| candidate == area)
            .map(|index| &mut self.banks[index])
    }

    /// Forces an I/O address, or releases it with `None`. Non-I/O areas and
    /// values of the wrong type are rejected without changing the layer.
    pub fn force(&mut self, a: Address, value: Option<Value>) -> Result<(), Error> {
        if !(a.area.is_input() || a.area.is_output()) {
            return Err(Error::Invalid("Somente E/S permitem forçamento".into()));
        }
        let bank = self.bank_mut(a.area).ok_or(Error::Address(a))?;
        let Some(mask) = bank.mask.get_mut(a.index) else {
            return Err(Error::Address(a));
        };
        match value {
            Some(value) => {
                let value = value.require(a.area.kind())?;
                bank.values[a.index] = value;
                *mask = true;
            }
            None => {
                bank.values[a.index] = a.area.kind().zero();
                *mask = false;
            }
        }
        Ok(())
    }

    /// Forced value of `a`, or `None` when no force is active there.
    pub fn forced(&self, a: Address) -> Option<Value> {
        self.bank(a.area)?.forced(a.index)
    }

    /// Whether any force is active.
    pub fn is_empty(&self) -> bool {
        self.banks
            .iter()
            .all(|bank| !bank.mask.iter().any(|&bit| bit))
    }

    /// All active forces in [`FORCE_AREAS`] order and index order.
    pub fn active(&self) -> Vec<(Address, Value)> {
        let mut active = Vec::new();
        for bank in &self.banks {
            for (index, &forced) in bank.mask.iter().enumerate() {
                if forced {
                    active.push((Address::new(bank.area, index), bank.values[index]));
                }
            }
        }
        active
    }

    /// Releases every force, restoring the masks and value banks to zero.
    pub fn clear_all(&mut self) {
        for bank in &mut self.banks {
            bank.clear();
        }
    }
}
