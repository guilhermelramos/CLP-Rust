use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum DataType {
    Bool,
    Int,
    DInt,
    Real,
    Time,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Value {
    Bool(bool),
    Int(i16),
    DInt(i32),
    Real(f32),
    Time(u64),
}

impl Value {
    pub fn kind(self) -> DataType {
        match self {
            Self::Bool(_) => DataType::Bool,
            Self::Int(_) => DataType::Int,
            Self::DInt(_) => DataType::DInt,
            Self::Real(_) => DataType::Real,
            Self::Time(_) => DataType::Time,
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool(v) => write!(f, "{v}"),
            Self::Int(v) => write!(f, "{v}"),
            Self::DInt(v) => write!(f, "{v}"),
            Self::Real(v) => write!(f, "{v}"),
            Self::Time(v) => write!(f, "{v}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Area {
    Input,
    Output,
    Marker,
    AnalogInput,
    AnalogOutput,
    Word,
    DWord,
    Real,
    Time,
    TimerQ,
    TimerIn,
    TimerPt,
    TimerEt,
    CounterQ,
    CounterCv,
    CounterDown,
    System,
}

impl Area {
    pub fn kind(self) -> DataType {
        match self {
            Self::Word | Self::CounterCv => DataType::Int,
            Self::DWord => DataType::DInt,
            Self::Real | Self::AnalogInput | Self::AnalogOutput => DataType::Real,
            Self::Time | Self::TimerPt | Self::TimerEt => DataType::Time,
            _ => DataType::Bool,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Address {
    pub area: Area,
    pub index: usize,
}

impl Address {
    pub const fn new(area: Area, index: usize) -> Self {
        Self { area, index }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub inputs: usize,
    pub outputs: usize,
    pub analog_inputs: usize,
    pub analog_outputs: usize,
    pub markers: usize,
    pub words: usize,
    pub dwords: usize,
    pub reals: usize,
    pub times: usize,
    pub timers: usize,
    pub counters: usize,
}

impl DataType {
    pub fn zero(self) -> Value {
        match self {
            Self::Bool => Value::Bool(false),
            Self::Int => Value::Int(0),
            Self::DInt => Value::DInt(0),
            Self::Real => Value::Real(0.0),
            Self::Time => Value::Time(0),
        }
    }
}

impl Value {
    pub fn require(self, kind: DataType) -> Result<Self, crate::Error> {
        if self.kind() != kind {
            return Err(crate::Error::Type {
                expected: kind,
                actual: self.kind(),
            });
        }
        if matches!(self, Self::Real(v) if !v.is_finite()) {
            return Err(crate::Error::Invalid("REAL precisa ser finito".into()));
        }
        Ok(self)
    }

    pub fn as_bool(self) -> Result<bool, crate::Error> {
        match self {
            Self::Bool(v) => Ok(v),
            _ => Err(crate::Error::Type {
                expected: DataType::Bool,
                actual: self.kind(),
            }),
        }
    }

    pub fn as_number(self) -> f64 {
        match self {
            Self::Bool(v) => u8::from(v) as f64,
            Self::Int(v) => v.into(),
            Self::DInt(v) => v.into(),
            Self::Real(v) => v.into(),
            Self::Time(v) => v as f64,
        }
    }
}

impl Area {
    pub const ALL: [Self; 17] = [
        Self::Input,
        Self::Output,
        Self::Marker,
        Self::AnalogInput,
        Self::AnalogOutput,
        Self::Word,
        Self::DWord,
        Self::Real,
        Self::Time,
        Self::TimerQ,
        Self::TimerIn,
        Self::TimerPt,
        Self::TimerEt,
        Self::CounterQ,
        Self::CounterCv,
        Self::CounterDown,
        Self::System,
    ];
    pub fn is_input(self) -> bool {
        matches!(self, Self::Input | Self::AnalogInput)
    }
    pub fn is_output(self) -> bool {
        matches!(self, Self::Output | Self::AnalogOutput)
    }
    pub fn writable(self) -> bool {
        matches!(
            self,
            Self::Output
                | Self::AnalogOutput
                | Self::Marker
                | Self::Word
                | Self::DWord
                | Self::Real
                | Self::Time
        )
    }
}

pub const SYSTEM_BITS: [&str; 8] = [
    "$FIRST",
    "$ON",
    "$OFF",
    "$CLK10",
    "$CLK2",
    "$CLK1",
    "$OVERFLOW",
    "$DIV0",
];
pub const OVERFLOW: Address = Address::new(Area::System, 6);
pub const DIV_ZERO: Address = Address::new(Area::System, 7);

impl Layout {
    pub fn count(&self, area: Area) -> usize {
        match area {
            Area::Input => self.inputs,
            Area::Output => self.outputs,
            Area::Marker => self.markers,
            Area::AnalogInput => self.analog_inputs,
            Area::AnalogOutput => self.analog_outputs,
            Area::Word => self.words,
            Area::DWord => self.dwords,
            Area::Real => self.reals,
            Area::Time => self.times,
            Area::TimerQ | Area::TimerIn | Area::TimerPt | Area::TimerEt => self.timers,
            Area::CounterQ | Area::CounterCv | Area::CounterDown => self.counters,
            Area::System => SYSTEM_BITS.len(),
        }
    }
    pub fn contains(&self, address: Address) -> bool {
        address.index < self.count(address.area)
    }

    pub fn addresses(&self) -> impl Iterator<Item = Address> + '_ {
        Area::ALL
            .into_iter()
            .flat_map(|area| (0..self.count(area)).map(move |index| Address::new(area, index)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn types_are_distinct() {
        assert_eq!(Area::Word.kind(), Value::Int(-2).kind());
        assert_eq!(Area::TimerEt.kind(), Value::Time(5).kind());
        assert_ne!(Area::DWord.kind(), Area::Real.kind());
        assert_eq!(Value::Real(1.25).to_string(), "1.25");
    }
}
