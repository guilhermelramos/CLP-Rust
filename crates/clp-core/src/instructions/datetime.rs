//! Deterministic calendar clock instructions: read (`RTC`) and set (`SET_RTC`).
use super::{Operand, Registry, arity};
use crate::{Address, Context, DataType, DateTime, Error, Instruction, Value};

pub(super) fn register(reg: &mut Registry) {
    reg.register("RTC", read_rtc);
    reg.register("SET_RTC", set_rtc);
}

fn integer_kind(operand: Operand, name: &str) -> Result<DataType, Error> {
    let kind = operand.kind()?;
    if matches!(kind, DataType::Int | DataType::DInt) {
        Ok(kind)
    } else {
        Err(Error::Invalid(format!(
            "{name} espera operandos INT ou DINT"
        )))
    }
}

struct ReadRtc {
    /// Year, month, day, hour, minute, second and weekday destinations.
    fields: Vec<(Operand, DataType)>,
    /// Optional TIME destination receiving milliseconds since 1970-01-01 UTC.
    timestamp: Option<(Operand, DataType)>,
}

fn read_rtc(name: &str, args: &[Operand]) -> Result<Box<dyn Instruction>, Error> {
    if !(7..=8).contains(&args.len()) {
        return Err(arity(
            name,
            "sete destinos de data/hora e timestamp opcional",
        ));
    }
    let mut fields = Vec::with_capacity(7);
    for &arg in &args[..7] {
        let kind = integer_kind(arg, name)?;
        fields.push((arg.destination_operand(kind)?, kind));
    }
    let timestamp = match args.get(7) {
        Some(&arg) => {
            let dest = arg.destination_operand(DataType::Time)?;
            Some((dest, DataType::Time))
        }
        None => None,
    };
    Ok(Box::new(ReadRtc { fields, timestamp }))
}

impl Instruction for ReadRtc {
    fn writes(&self) -> Vec<Address> {
        self.fields
            .iter()
            .map(|(operand, _)| operand)
            .chain(self.timestamp.iter().map(|(operand, _)| operand))
            .flat_map(|operand| operand.addresses())
            .collect()
    }

    fn execute(&mut self, ctx: &mut Context<'_>, power: bool) -> Result<bool, Error> {
        if !power {
            return Ok(false);
        }
        let now_ms = ctx.memory.rtc_base_ms().saturating_add(ctx.clock.now_ms);
        let now = DateTime::from_epoch_ms(now_ms);
        let values = [
            i64::from(now.year),
            i64::from(now.month),
            i64::from(now.day),
            i64::from(now.hour),
            i64::from(now.minute),
            i64::from(now.second),
            i64::from(now.weekday()),
        ];
        for (&(operand, kind), value) in self.fields.iter().zip(values) {
            let address = operand.resolve_address(ctx)?;
            let stored = match kind {
                DataType::Int => Value::Int(i16::try_from(value).unwrap_or(if value < 0 {
                    i16::MIN
                } else {
                    i16::MAX
                })),
                _ => Value::DInt(i32::try_from(value).unwrap_or(if value < 0 {
                    i32::MIN
                } else {
                    i32::MAX
                })),
            };
            ctx.memory.write(address, stored)?;
        }
        if let Some((timestamp, kind)) = self.timestamp {
            let address = timestamp.resolve_address(ctx)?;
            let stored = match kind {
                DataType::Time => Value::Time(now_ms),
                _ => return Err(Error::Invalid("RTC espera destino TIME".into())),
            };
            ctx.memory.write(address, stored)?;
        }
        Ok(true)
    }
}

struct SetRtc {
    fields: [Operand; 6],
}

fn set_rtc(name: &str, args: &[Operand]) -> Result<Box<dyn Instruction>, Error> {
    let [year, month, day, hour, minute, second] = args else {
        return Err(arity(name, "ano, mês, dia, hora, minuto e segundo"));
    };
    let fields = [year, month, day, hour, minute, second].map(|arg| *arg);
    for &arg in &fields {
        integer_kind(arg, name)?;
    }
    Ok(Box::new(SetRtc { fields }))
}

fn integer(value: Value, name: &str) -> Result<i32, Error> {
    match value {
        Value::Int(v) => Ok(i32::from(v)),
        Value::DInt(v) => Ok(v),
        other => Err(Error::Invalid(format!(
            "{name} espera operandos INT ou DINT, não {:?}",
            other.kind()
        ))),
    }
}

impl Instruction for SetRtc {
    fn execute(&mut self, ctx: &mut Context<'_>, power: bool) -> Result<bool, Error> {
        if !power {
            return Ok(false);
        }
        let mut values = [0_i32; 6];
        for (slot, field) in values.iter_mut().zip(self.fields) {
            *slot = integer(field.read(ctx)?, "SET_RTC")?;
        }
        let time = DateTime::from_fields(
            values[0], values[1], values[2], values[3], values[4], values[5], 0,
        )
        .map_err(|error| Error::Invalid(format!("SET_RTC: {error}")))?;
        let epoch_ms = time
            .to_epoch_ms()
            .map_err(|error| Error::Invalid(format!("SET_RTC: {error}")))?;
        let base = epoch_ms.saturating_sub(ctx.clock.now_ms);
        ctx.memory.set_rtc_base_ms(base)?;
        Ok(true)
    }
}
