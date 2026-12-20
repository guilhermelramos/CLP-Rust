use crate::force::ForceLayer;
use crate::{Address, Area, Clock, Error, Layout, ProcessImage, Value};

#[derive(Debug, Clone, PartialEq)]
struct Cell {
    image: Value,
    field: Value,
    retain: bool,
    /// Effective value seen by the last observation.
    seen: Value,
    /// Virtual instant at which `seen` last changed.
    changed: Option<Clock>,
}

impl Cell {
    fn observe(&mut self, clock: Clock, value: Value) {
        if value != self.seen {
            self.seen = value;
            self.changed = Some(clock);
        }
    }
}

/// Inputs are latched from the physical field at the start of a scan. Outputs
/// reach the field at commit. Forces live in a separate [`ForceLayer`] with
/// masks for input and output cells:
///
/// field -> input force -> IR -> output force -> field
///
/// Every cell remembers the virtual instant at which its effective value
/// (the value after forcing only where the scan applies it) last changed.
/// Changes made by the program are observed once per completed scan, so a
/// value that toggles and returns within the same scan is not reported.
/// Forcing is observed at once, with the instant of the last completed scan.
#[derive(Debug, Clone, PartialEq)]
pub struct Memory {
    banks: [Vec<Cell>; Area::ALL.len()],
    forces: ForceLayer,
    now: Clock,
    /// Whether outputs are being published by a running scan (`false` in STOP/PROGRAM).
    running: bool,
    /// UTC epoch milliseconds at virtual `Clock::now_ms == 0`; zero means
    /// 1970-01-01T00:00:00 UTC until the program calls `SET_RTC`.
    rtc_base_ms: u64,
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
                        retain: false,
                        seen: zero,
                        changed: None,
                    };
                    layout.count(area)
                ]
            }),
            forces: ForceLayer::new(layout),
            now: Clock::default(),
            running: false,
            rtc_base_ms: 0,
        }
    }

    /// UTC epoch milliseconds corresponding to virtual instant zero. Zero is
    /// the fixed epoch 1970-01-01T00:00:00 UTC.
    pub fn rtc_base(&self) -> u64 {
        self.rtc_base_ms
    }

    /// Sets the UTC epoch milliseconds corresponding to virtual instant zero.
    pub fn set_rtc_base(&mut self, base_ms: u64) {
        self.rtc_base_ms = base_ms;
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
        let forces = &self.forces;
        for (area_index, cells) in self.banks.iter_mut().enumerate() {
            let area = Area::ALL[area_index];
            for (index, cell) in cells.iter_mut().enumerate() {
                let effective = forces
                    .forced(Address::new(area, index))
                    .unwrap_or(cell.image);
                cell.observe(clock, effective);
            }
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

    /// The force layer of this process image.
    pub fn forces(&self) -> &ForceLayer {
        &self.forces
    }

    /// Number of cells currently allocated for `area`.
    pub(crate) fn capacity(&self, area: Area) -> usize {
        self.banks[area as usize].len()
    }

    /// Whether `a` points inside an allocated cell bank.
    pub(crate) fn contains(&self, a: Address) -> bool {
        a.index < self.capacity(a.area)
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

    /// Physical value at the field/terminal side of an I/O cell; for cells
    /// without a field (markers, words, system bits) this is the image value.
    /// Forcing never changes the physical input field of a sensor.
    pub fn physical(&self, a: Address) -> Result<Value, Error> {
        let cell = self.cell(a)?;
        Ok(if a.area.is_input() || a.area.is_output() {
            cell.field
        } else {
            cell.image
        })
    }

    /// Effective value seen by the program and monitoring: input and output
    /// forces applied to the image. This is the value read by external
    /// callers of [`ProcessImage::read`]; the scan itself uses [`Memory::logic_read`]
    /// so output forces stay after the IR.
    pub fn effective(&self, a: Address) -> Result<Value, Error> {
        let cell = self.cell(a)?;
        Ok(self.forces.forced(a).unwrap_or(cell.image))
    }

    /// Process image value without any force applied.
    pub fn image(&self, a: Address) -> Result<Value, Error> {
        Ok(self.cell(a)?.image)
    }

    /// Value read by the IR during a scan: input forces apply before the
    /// program, output forces only affect the published field afterwards.
    pub(crate) fn logic_read(&self, a: Address) -> Result<Value, Error> {
        let cell = self.cell(a)?;
        if a.area.is_input() {
            Ok(self.forces.forced(a).unwrap_or(cell.image))
        } else {
            Ok(cell.image)
        }
    }

    /// Physical field value of an input or output cell.
    pub fn field(&self, a: Address) -> Result<Value, Error> {
        if !(a.area.is_input() || a.area.is_output()) {
            return Err(Error::Invalid("Endereço sem sinal de campo".into()));
        }
        Ok(self.cell(a)?.field)
    }

    /// Lists every active force in [`crate::FORCE_AREAS`] order and index order.
    pub fn active_forces(&self) -> Vec<(Address, Value)> {
        self.forces.active()
    }

    /// Forces or releases an I/O cell, keeping the force in the separate
    /// [`ForceLayer`]. While the PLC is stopped, an output cell publishes its
    /// forced value (or zero after release) immediately, so the field and the
    /// plant follow a force applied or removed in STOP.
    pub fn force(&mut self, a: Address, value: Option<Value>) -> Result<(), Error> {
        self.forces.force(a, value)?;
        let forced = self.forces.forced(a);
        let now = self.now;
        let running = self.running;
        let effective = forced.unwrap_or(self.cell(a)?.image);
        let cell = self.cell_mut(a)?;
        cell.observe(now, effective);
        if a.area.is_output() && !running {
            cell.field = forced.unwrap_or_else(|| a.area.kind().zero());
        }
        Ok(())
    }

    /// Releases every active force and republishes outputs. Effective changes
    /// are stamped at the current virtual instant.
    pub fn clear_forces(&mut self) {
        if self.forces.is_empty() {
            return;
        }
        self.forces.clear_all();
        let now = self.now;
        let running = self.running;
        self.observe(now);
        self.publish(running);
    }

    pub fn forced(&self, a: Address) -> Option<Value> {
        self.forces.forced(a)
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

    /// Copies the physical input fields into the input image. External
    /// runtime backends call this after refreshing the virtual field and
    /// before reading input values to exchange with a remote PLC.
    pub fn latch_inputs(&mut self) {
        self.capture();
    }

    /// Publishes outputs to the field, applying output forces and driving
    /// non-forced outputs to zero when `running` is false.
    pub fn publish_outputs(&mut self, running: bool) {
        self.publish(running);
    }

    /// Stamps effective changes at the given virtual clock instant.
    pub fn stamp_changes(&mut self, clock: Clock) {
        self.observe(clock);
    }

    pub(crate) fn capture(&mut self) {
        for area in [Area::Input, Area::AnalogInput] {
            for cell in &mut self.banks[area as usize] {
                cell.image = cell.field;
            }
        }
    }

    /// Publishes outputs to the field. In RUN every output shows output force
    /// or its image value; outside RUN non-forced outputs go to zero, while
    /// forced outputs still send their forced value to the field and the plant.
    pub(crate) fn publish(&mut self, running: bool) {
        self.running = running;
        let forces = &self.forces;
        for area in [Area::Output, Area::AnalogOutput] {
            for (index, cell) in self.banks[area as usize].iter_mut().enumerate() {
                let forced = forces.forced(Address::new(area, index));
                cell.field = if running {
                    forced.unwrap_or(cell.image)
                } else {
                    forced.unwrap_or_else(|| area.kind().zero())
                };
            }
        }
    }

    /// Warm start after STOP: every non-retentive cell outside the input areas goes back to zero.
    /// Inputs mirror the field and are read again on the next scan, so they are left alone, and so
    /// are forced values and the clock.
    pub(crate) fn warm_start(&mut self) {
        let forces = &self.forces;
        let banks = &mut self.banks;
        for (area_index, cells) in banks.iter_mut().enumerate() {
            let area = Area::ALL[area_index];
            if area.is_input() {
                continue;
            }
            for (index, cell) in cells.iter_mut().enumerate() {
                if !cell.retain {
                    cell.image = area.kind().zero();
                }
                cell.seen = forces
                    .forced(Address::new(area, index))
                    .unwrap_or(cell.image);
                cell.changed = None;
            }
        }
        self.publish(false);
    }

    pub(crate) fn reset(&mut self, cold: bool) {
        if cold {
            self.forces.clear_all();
        }
        let forces = &self.forces;
        let banks = &mut self.banks;
        for (area_index, cells) in banks.iter_mut().enumerate() {
            let area = Area::ALL[area_index];
            for (index, cell) in cells.iter_mut().enumerate() {
                if cold || !cell.retain {
                    cell.image = area.kind().zero();
                }
                cell.seen = forces
                    .forced(Address::new(area, index))
                    .unwrap_or(cell.image);
                cell.changed = None;
            }
        }
        self.now = Clock::default();
        self.rtc_base_ms = 0;
        self.publish(false);
    }
}

impl ProcessImage for Memory {
    fn read(&self, a: Address) -> Result<Value, Error> {
        self.effective(a)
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

    fn rtc_base_ms(&self) -> u64 {
        self.rtc_base_ms
    }

    fn set_rtc_base_ms(&mut self, base_ms: u64) -> Result<(), Error> {
        self.rtc_base_ms = base_ms;
        Ok(())
    }
}
