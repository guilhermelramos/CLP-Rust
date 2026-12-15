use clp_core::{Address, Area, ProcessImage, Value};
use clp_scenario::Simulation;
use tokio_modbus::{
    ExceptionCode::{self, *},
    Request, Response,
};

type Result<T> = std::result::Result<T, ExceptionCode>;
const COILS: &[Area] = &[Area::Output, Area::Input, Area::Marker];
const DISCRETE: &[Area] = &[Area::Input];
const HOLDING: &[Area] = &[
    Area::Word,
    Area::DWord,
    Area::Real,
    Area::AnalogOutput,
    Area::AnalogInput,
    Area::Time,
];
const INPUT: &[Area] = &[Area::AnalogInput, Area::CounterCv, Area::TimerEt];
const BANK_SIZE: usize = 1000;

/// A request must fit in a single bank, even for a custom large profile.
struct Span {
    area: Area,
    offset: usize,
    width: usize,
}

impl Span {
    fn new(
        sim: &Simulation,
        table: &[Area],
        start: u16,
        count: usize,
        limit: usize,
    ) -> Result<Self> {
        if count == 0 || count > limit {
            return Err(IllegalDataValue);
        }
        let start = usize::from(start);
        let area = *table.get(start / BANK_SIZE).ok_or(IllegalDataAddress)?;
        let offset = start % BANK_SIZE;
        let width = match area {
            Area::DWord | Area::Real | Area::AnalogInput | Area::AnalogOutput => 2,
            Area::Time | Area::TimerEt => 4,
            _ => 1,
        };
        if offset + count > BANK_SIZE.min(sim.profile.memory.count(area) * width) {
            return Err(IllegalDataAddress);
        }
        Ok(Self {
            area,
            offset,
            width,
        })
    }

    fn addr(&self, relative: usize) -> Address {
        Address::new(self.area, (self.offset + relative) / self.width)
    }

    fn read(&self, sim: &Simulation, relative: usize) -> Result<Value> {
        let a = self.addr(relative);
        let memory = &sim.plc.memory;
        if self.area.is_output() {
            return memory.field(a).map_err(|_| IllegalDataAddress);
        }
        if self.area.is_input() && memory.forced(a).is_none() {
            return memory.field(a).map_err(|_| IllegalDataAddress);
        }
        memory.read(a).map_err(|_| IllegalDataAddress)
    }

    fn bits(sim: &Simulation, table: &[Area], start: u16, count: u16) -> Result<Vec<bool>> {
        let count = usize::from(count);
        let span = Self::new(sim, table, start, count, 2000)?;
        (0..count)
            .map(|i| {
                span.read(sim, i)?
                    .as_bool()
                    .map_err(|_| ServerDeviceFailure)
            })
            .collect()
    }

    fn words(sim: &Simulation, table: &[Area], start: u16, count: u16) -> Result<Vec<u16>> {
        let count = usize::from(count);
        let span = Self::new(sim, table, start, count, 125)?;
        (0..count)
            .map(|i| {
                let bits = match span.read(sim, i)? {
                    Value::Int(n) => u64::from(n as u16),
                    Value::DInt(n) => u64::from(n as u32),
                    Value::Real(n) => u64::from(n.to_bits()),
                    Value::Time(n) => n,
                    Value::Bool(_) => return Err(ServerDeviceFailure),
                };
                let word = (span.offset + i) % span.width;
                Ok((bits >> (16 * (span.width - 1 - word))) as u16)
            })
            .collect()
    }

    // Check the complete request before changing any controls or memory.
    fn write(&self, sim: &mut Simulation, values: &[Value]) -> Result<()> {
        if self.area.is_output() {
            return Err(IllegalDataAddress);
        }
        if !sim.plant.powered() {
            return Err(ServerDeviceBusy);
        }
        for (index, &value) in values.iter().enumerate() {
            value
                .require(self.area.kind())
                .map_err(|_| IllegalDataValue)?;
            let a = self.addr(index * self.width);
            if self.area.is_input()
                && sim
                    .links
                    .iter()
                    .any(|(name, &addr)| addr == a && !sim.plant.controls().contains_key(name))
            {
                return Err(IllegalDataAddress);
            }
        }
        for (index, &value) in values.iter().enumerate() {
            let a = self.addr(index * self.width);
            if self.area.is_input() {
                sim.input(a, value).map_err(|_| ServerDeviceFailure)?;
            } else {
                sim.plc
                    .memory
                    .write(a, value)
                    .map_err(|_| ServerDeviceFailure)?;
            }
        }
        Ok(())
    }

    fn write_bits(sim: &mut Simulation, start: u16, bits: &[bool]) -> Result<()> {
        let span = Self::new(sim, COILS, start, bits.len(), 1968)?;
        let values = bits.iter().copied().map(Value::Bool).collect::<Vec<_>>();
        span.write(sim, &values)
    }

    fn write_words(sim: &mut Simulation, start: u16, words: &[u16]) -> Result<()> {
        let span = Self::new(sim, HOLDING, start, words.len(), 123)?;
        if !span.offset.is_multiple_of(span.width) || !words.len().is_multiple_of(span.width) {
            return Err(IllegalDataValue);
        }
        let values = words
            .chunks_exact(span.width)
            .map(|chunk| {
                let bits = chunk
                    .iter()
                    .fold(0_u64, |acc, &word| acc << 16 | u64::from(word));
                Ok(match span.area {
                    Area::Word => Value::Int(bits as i16),
                    Area::DWord => Value::DInt(bits as i32),
                    Area::Real | Area::AnalogInput => Value::Real(f32::from_bits(bits as u32)),
                    Area::Time => Value::Time(bits),
                    _ => return Err(IllegalDataAddress),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        span.write(sim, &values)
    }
}

pub(super) fn handle(sim: &mut Simulation, write: bool, request: Request<'_>) -> Result<Response> {
    match request {
        Request::ReadCoils(a, n) => Span::bits(sim, COILS, a, n).map(Response::ReadCoils),
        Request::ReadDiscreteInputs(a, n) => {
            Span::bits(sim, DISCRETE, a, n).map(Response::ReadDiscreteInputs)
        }
        Request::ReadInputRegisters(a, n) => {
            Span::words(sim, INPUT, a, n).map(Response::ReadInputRegisters)
        }
        Request::ReadHoldingRegisters(a, n) => {
            Span::words(sim, HOLDING, a, n).map(Response::ReadHoldingRegisters)
        }
        Request::WriteSingleCoil(a, v) if write => {
            Span::write_bits(sim, a, &[v])?;
            Ok(Response::WriteSingleCoil(a, v))
        }
        Request::WriteMultipleCoils(a, values) if write => {
            Span::write_bits(sim, a, &values)?;
            Ok(Response::WriteMultipleCoils(a, values.len() as u16))
        }
        Request::WriteSingleRegister(a, v) if write => {
            Span::write_words(sim, a, &[v])?;
            Ok(Response::WriteSingleRegister(a, v))
        }
        Request::WriteMultipleRegisters(a, values) if write => {
            Span::write_words(sim, a, &values)?;
            Ok(Response::WriteMultipleRegisters(a, values.len() as u16))
        }
        _ => Err(IllegalFunction),
    }
}
