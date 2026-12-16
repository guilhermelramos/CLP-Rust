use crate::{Address, Area, Clock, Error, Layout, ProcessImage, Value};

#[derive(Debug, Clone, PartialEq)]
struct Cell {
    image: Value,
    field: Value,
    forced: Option<Value>,
    retain: bool,
    /// Effective value seen by the last observation.
    seen: Value,
    /// Virtual instant at which `seen` last changed.
    changed: Option<Clock>,
}

impl Cell {
    fn effective(&self) -> Value {
        self.forced.unwrap_or(self.image)
    }

    fn observe(&mut self, clock: Clock) {
        let value = self.effective();
        if value != self.seen {
            self.seen = value;
            self.changed = Some(clock);
        }
    }
}

/// Inputs are latched at the start of a scan. Outputs reach the field at commit.
///
/// Every cell remembers the virtual instant at which its effective value (the
/// value contacts read, forcing included) last changed. Changes made by the
/// program are observed once per completed scan, so a value that toggles and
/// returns within the same scan is not reported. Forcing is observed at once,
/// with the instant of the last completed scan.
#[derive(Debug, Clone, PartialEq)]
pub struct Memory {
    banks: [Vec<Cell>; Area::ALL.len()],
    now: Clock,
    /// Whether outputs are being published by a running scan (`false` in STOP/PROGRAM).
    running: bool,
}

impl Memory {
    pub fn new(layout: &Layout) -> Self {
        Self {
            banks: std::array::from_fn(|bank| {
                let area = Area::ALL[bank];
                let zero = area.kind().zero();
                vec![
                    Cell {
                        image: zero,
                        field: zero,
                        forced: None,
                        retain: false,
                        seen: zero,
                        changed: None,
                    };
                    layout.count(area)
                ]
            }),
            now: Clock::default(),
            running: false,
        }
    }

    /// Virtual instant at which the effective value of `a` last changed, or
    /// `None` when it has not changed since the last restart.
    pub fn last_change(&self, a: Address) -> Option<Clock> {
        self.cell(a).ok()?.changed
    }

    /// Addresses whose effective value changed at or after scan count `scans`,
    /// in address order, with the instant of the change.
    pub fn changes_since(&self, scans: u64) -> impl Iterator<Item = (Address, Clock)> + '_ {
        Area::ALL.into_iter().flat_map(move |area| {
            self.banks[area as usize]
                .iter()
                .enumerate()
                .filter_map(move |(index, cell)| {
                    cell.changed
                        .filter(|c| c.scans >= scans)
                        .map(|c| (Address::new(area, index), c))
                })
        })
    }

    /// Stamps every cell whose effective value differs from the last
    /// observation with `clock`.
    pub(crate) fn observe(&mut self, clock: Clock) {
        self.now = clock;
        for cell in self.banks.iter_mut().flatten() {
            cell.observe(clock);
        }
    }

    fn cell(&self, a: Address) -> Result<&Cell, Error> {
        self.banks[a.area as usize]
            .get(a.index)
            .ok_or(Error::Address(a))
    }

    fn cell_mut(&mut self, a: Address) -> Result<&mut Cell, Error> {
        self.banks[a.area as usize]
            .get_mut(a.index)
            .ok_or(Error::Address(a))
    }

    pub fn set_input(&mut self, a: Address, value: Value) -> Result<(), Error> {
        if !a.area.is_input() {
            return Err(Error::Invalid(
                "Só é possível ligar sensores a entradas".into(),
            ));
        }
        self.cell_mut(a)?.field = value.require(a.area.kind())?;
        Ok(())
    }

    pub fn field(&self, a: Address) -> Result<Value, Error> {
        if !(a.area.is_input() || a.area.is_output()) {
            return Err(Error::Invalid("Endereço sem sinal de campo".into()));
        }
        Ok(self.cell(a)?.field)
    }

    /// Forces or releases an I/O cell. While the PLC is stopped, an output
    /// cell publishes its forced value (or zero after release) immediately, so
    /// the field and the plant follow a force applied or removed in STOP.
    pub fn force(&mut self, a: Address, value: Option<Value>) -> Result<(), Error> {
        if !(a.area.is_input() || a.area.is_output()) {
            return Err(Error::Invalid("Somente E/S permitem forçamento".into()));
        }
        let now = self.now;
        let running = self.running;
        let cell = self.cell_mut(a)?;
        cell.forced = value.map(|v| v.require(a.area.kind())).transpose()?;
        cell.observe(now);
        if a.area.is_output() && !running {
            cell.field = cell.forced.unwrap_or_else(|| a.area.kind().zero());
        }
        Ok(())
    }

    pub fn forced(&self, a: Address) -> Option<Value> {
        self.cell(a).ok()?.forced
    }

    pub fn retain(&mut self, a: Address, enabled: bool) -> Result<(), Error> {
        if a.area.is_input() || a.area.is_output() || a.area == Area::System {
            return Err(Error::Invalid(
                "E/S e bits de sistema não são retentivos".into(),
            ));
        }
        let fields: &[Area] = match a.area {
            Area::TimerQ | Area::TimerIn | Area::TimerPt | Area::TimerEt => {
                &[Area::TimerQ, Area::TimerIn, Area::TimerPt, Area::TimerEt]
            }
            Area::CounterQ | Area::CounterCv | Area::CounterDown => {
                &[Area::CounterQ, Area::CounterCv, Area::CounterDown]
            }
            _ => std::slice::from_ref(&a.area),
        };
        for &field in fields {
            self.cell_mut(Address::new(field, a.index))?.retain = enabled;
        }
        Ok(())
    }

    pub(crate) fn capture(&mut self) {
        for area in [Area::Input, Area::AnalogInput] {
            for cell in &mut self.banks[area as usize] {
                cell.image = cell.field;
            }
        }
    }

    /// Publishes outputs to the field. In RUN every output shows its effective
    /// value; outside RUN non-forced outputs go to zero, while forced outputs
    /// still send their forced value to the field and to the plant.
    pub(crate) fn publish(&mut self, running: bool) {
        self.running = running;
        for area in [Area::Output, Area::AnalogOutput] {
            for cell in &mut self.banks[area as usize] {
                cell.field = if running {
                    cell.effective()
                } else {
                    cell.forced.unwrap_or_else(|| area.kind().zero())
                };
            }
        }
    }

    /// Warm start after STOP: every non-retentive cell outside the input areas goes back to zero.
    /// Inputs mirror the field and are read again on the next scan, so they are left alone, and so
    /// are the forced values and the clock.
    pub(crate) fn warm_start(&mut self) {
        for area in Area::ALL {
            if area.is_input() {
                continue;
            }
            for cell in &mut self.banks[area as usize] {
                if !cell.retain {
                    cell.image = area.kind().zero();
                }
                cell.seen = cell.effective();
                cell.changed = None;
            }
        }
        self.publish(false);
    }

    pub(crate) fn reset(&mut self, cold: bool) {
        for area in Area::ALL {
            for cell in &mut self.banks[area as usize] {
                if cold || !cell.retain {
                    cell.image = area.kind().zero();
                }
                if cold {
                    cell.forced = None;
                }
                cell.seen = cell.effective();
                cell.changed = None;
            }
        }
        self.now = Clock::default();
        self.publish(false);
    }
}

impl ProcessImage for Memory {
    fn read(&self, a: Address) -> Result<Value, Error> {
        Ok(self.cell(a)?.effective())
    }

    fn write(&mut self, a: Address, value: Value) -> Result<(), Error> {
        if a.area.is_input() {
            return Err(Error::Invalid(
                "O programa não pode escrever em uma entrada".into(),
            ));
        }
        self.cell_mut(a)?.image = value.require(a.area.kind())?;
        Ok(())
    }
}
