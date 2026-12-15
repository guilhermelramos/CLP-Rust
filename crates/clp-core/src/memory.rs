use crate::{Address, Area, Error, Layout, ProcessImage, Value};

#[derive(Debug, Clone)]
struct Cell {
    image: Value,
    field: Value,
    forced: Option<Value>,
    retain: bool,
}

impl Cell {
    fn effective(&self) -> Value {
        self.forced.unwrap_or(self.image)
    }
}

/// Inputs are latched at the start of a scan. Outputs reach the field at commit.
#[derive(Debug, Clone)]
pub struct Memory {
    banks: [Vec<Cell>; Area::ALL.len()],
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
                        retain: false
                    };
                    layout.count(area)
                ]
            }),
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

    pub fn force(&mut self, a: Address, value: Option<Value>) -> Result<(), Error> {
        if !(a.area.is_input() || a.area.is_output()) {
            return Err(Error::Invalid("Somente E/S permitem forçamento".into()));
        }
        self.cell_mut(a)?.forced = value.map(|v| v.require(a.area.kind())).transpose()?;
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

    pub(crate) fn publish(&mut self, running: bool) {
        for area in [Area::Output, Area::AnalogOutput] {
            for cell in &mut self.banks[area as usize] {
                cell.field = if running {
                    cell.effective()
                } else {
                    area.kind().zero()
                };
            }
        }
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
            }
        }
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
