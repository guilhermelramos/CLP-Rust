//! Standard functions: type conversion, selection, limits, roots, powers and
//! single-bit access inside INT/DINT words.
use super::{Operand, Registry, arity};
use crate::{Address, Context, DataType, Error, Instruction, OVERFLOW, Value};
use std::cmp::Ordering;

pub(super) fn register(reg: &mut Registry) {
    for name in ["CONV", "ROUND", "TRUNC"] {
        reg.register(name, convert);
    }
    reg.register("LIMIT", limit);
    for name in ["MIN", "MAX"] {
        reg.register(name, extreme);
    }
    reg.register("SEL", select);
    reg.register("SQRT", sqrt);
    reg.register("EXPT", expt);
    for name in ["TEST_BIT", "SET_BIT", "RESET_BIT", "OUT_BIT"] {
        reg.register(name, bit);
    }
}

fn numeric_kind(kind: DataType) -> bool {
    matches!(
        kind,
        DataType::Int | DataType::DInt | DataType::Real | DataType::Time
    )
}

fn require_numeric(name: &str, operand: Operand) -> Result<DataType, Error> {
    let kind = operand.kind()?;
    if numeric_kind(kind) {
        Ok(kind)
    } else {
        Err(Error::Invalid(format!(
            "Tipo {kind:?} inválido para {name}"
        )))
    }
}

/// Exact source value: integers stay integers so INT/DINT/TIME conversions
/// never pass through floating point.
#[derive(Clone, Copy)]
enum Number {
    Integer(i128),
    Real(f64),
}

fn number(value: Value) -> Number {
    match value {
        Value::Bool(v) => Number::Integer(v.into()),
        Value::Int(v) => Number::Integer(v.into()),
        Value::DInt(v) => Number::Integer(v.into()),
        Value::Time(v) => Number::Integer(v.into()),
        Value::Real(v) => Number::Real(v.into()),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Rounding {
    /// IEC 60559 round half to even, as REAL_TO_INT and Siemens ROUND.
    Nearest,
    /// Toward zero, as TRUNC.
    Truncate,
}

/// Writes `value` converted to the type of `dest`, saturating at the target
/// range. Out-of-range or non-finite results set `$OVERFLOW`.
fn store(ctx: &mut Context<'_>, dest: Address, value: Number, mode: Rounding) -> Result<(), Error> {
    let kind = dest.area.kind();
    let (min, max): (i128, i128) = match kind {
        DataType::Int => (i16::MIN.into(), i16::MAX.into()),
        DataType::DInt => (i32::MIN.into(), i32::MAX.into()),
        DataType::Time => (0, u64::MAX.into()),
        DataType::Real => {
            let x = match value {
                Number::Integer(n) => n as f64,
                Number::Real(x) => x,
            };
            let max = f64::from(f32::MAX);
            let out = if x.is_nan() {
                ctx.memory.write(OVERFLOW, Value::Bool(true))?;
                0.0
            } else {
                if !(-max..=max).contains(&x) {
                    ctx.memory.write(OVERFLOW, Value::Bool(true))?;
                }
                x.clamp(-max, max)
            };
            return ctx.memory.write(dest, Value::Real(out as f32));
        }
        DataType::Bool => return Err(Error::Invalid("Destino BOOL inválido".into())),
    };
    let n = match value {
        Number::Integer(n) => n,
        Number::Real(x) if x.is_nan() => {
            ctx.memory.write(OVERFLOW, Value::Bool(true))?;
            0
        }
        Number::Real(x) => {
            let r = match mode {
                Rounding::Nearest => x.round_ties_even(),
                Rounding::Truncate => x.trunc(),
            };
            // `as` saturates; every target range fits well inside i128.
            r as i128
        }
    };
    if !(min..=max).contains(&n) {
        ctx.memory.write(OVERFLOW, Value::Bool(true))?;
    }
    let n = n.clamp(min, max);
    let out = match kind {
        DataType::Int => Value::Int(n as i16),
        DataType::DInt => Value::DInt(n as i32),
        _ => Value::Time(n as u64),
    };
    ctx.memory.write(dest, out)
}

fn order(a: Value, b: Value) -> Result<Ordering, Error> {
    Ok(match (a, b) {
        (Value::Bool(a), Value::Bool(b)) => a.cmp(&b),
        (Value::Int(a), Value::Int(b)) => a.cmp(&b),
        (Value::DInt(a), Value::DInt(b)) => a.cmp(&b),
        (Value::Time(a), Value::Time(b)) => a.cmp(&b),
        (Value::Real(a), Value::Real(b)) => a
            .partial_cmp(&b)
            .ok_or_else(|| Error::Invalid("REAL inválido".into()))?,
        _ => {
            return Err(Error::Type {
                expected: a.kind(),
                actual: b.kind(),
            });
        }
    })
}

struct Convert {
    source: Operand,
    dest: Operand,
    mode: Rounding,
    integral: bool,
}

fn convert(name: &str, args: &[Operand]) -> Result<Box<dyn Instruction>, Error> {
    let &[source, dest] = args else {
        return Err(arity(name, "valor e destino"));
    };
    let from = require_numeric(name, source)?;
    let to = require_numeric(name, dest)?;
    if name != "CONV" && from != DataType::Real {
        return Err(Error::Invalid(format!("{name} espera um valor REAL")));
    }
    if name != "CONV" && to == DataType::Time {
        return Err(Error::Invalid(format!("{name} grava INT, DINT ou REAL")));
    }
    Ok(Box::new(Convert {
        source,
        dest: dest.destination_operand(to)?,
        mode: if name == "TRUNC" {
            Rounding::Truncate
        } else {
            Rounding::Nearest
        },
        integral: name != "CONV",
    }))
}

impl Instruction for Convert {
    fn writes(&self) -> Vec<Address> {
        self.dest.addresses()
    }
    fn execute(&mut self, ctx: &mut Context<'_>, power: bool) -> Result<bool, Error> {
        if !power {
            return Ok(false);
        }
        let value = match number(self.source.read(ctx)?) {
            // ROUND and TRUNC into a REAL destination keep only the integral part.
            Number::Real(x) if self.integral => Number::Real(match self.mode {
                Rounding::Nearest => x.round_ties_even(),
                Rounding::Truncate => x.trunc(),
            }),
            other => other,
        };
        let dest = self.dest.resolve_address(ctx)?;
        store(ctx, dest, value, self.mode)?;
        Ok(true)
    }
}

struct Limit {
    low: Operand,
    input: Operand,
    high: Operand,
    dest: Operand,
}

fn limit(name: &str, args: &[Operand]) -> Result<Box<dyn Instruction>, Error> {
    let &[low, input, high, dest] = args else {
        return Err(arity(name, "mínimo, valor, máximo e destino"));
    };
    let kind = require_numeric(name, input)?;
    low.require(kind)?;
    high.require(kind)?;
    Ok(Box::new(Limit {
        low,
        input,
        high,
        dest: dest.destination_operand(kind)?,
    }))
}

impl Instruction for Limit {
    fn writes(&self) -> Vec<Address> {
        self.dest.addresses()
    }
    fn execute(&mut self, ctx: &mut Context<'_>, power: bool) -> Result<bool, Error> {
        if !power {
            return Ok(false);
        }
        let (low, x, high) = (
            self.low.read(ctx)?,
            self.input.read(ctx)?,
            self.high.read(ctx)?,
        );
        let dest = self.dest.resolve_address(ctx)?;
        if order(low, high)?.is_gt() {
            // Inverted limits: the value passes unchanged and ENO is off.
            ctx.memory.write(dest, x)?;
            return Ok(false);
        }
        let out = if order(x, low)?.is_lt() {
            low
        } else if order(x, high)?.is_gt() {
            high
        } else {
            x
        };
        ctx.memory.write(dest, out)?;
        Ok(true)
    }
}

struct Extreme {
    inputs: Vec<Operand>,
    dest: Operand,
    keep: Ordering,
}

fn extreme(name: &str, args: &[Operand]) -> Result<Box<dyn Instruction>, Error> {
    let Some((&dest, inputs)) = args.split_last() else {
        return Err(arity(name, "de 2 a 8 valores e destino"));
    };
    if !(2..=8).contains(&inputs.len()) {
        return Err(arity(name, "de 2 a 8 valores e destino"));
    }
    let kind = require_numeric(name, inputs[0])?;
    for input in inputs {
        input.require(kind)?;
    }
    Ok(Box::new(Extreme {
        inputs: inputs.to_vec(),
        dest: dest.destination_operand(kind)?,
        keep: if name == "MIN" {
            Ordering::Less
        } else {
            Ordering::Greater
        },
    }))
}

impl Instruction for Extreme {
    fn writes(&self) -> Vec<Address> {
        self.dest.addresses()
    }
    fn execute(&mut self, ctx: &mut Context<'_>, power: bool) -> Result<bool, Error> {
        if !power {
            return Ok(false);
        }
        let mut best: Option<Value> = None;
        for input in &self.inputs {
            let value = input.read(ctx)?;
            best = match best {
                Some(current) if order(value, current)? != self.keep => Some(current),
                _ => Some(value),
            };
        }
        if let Some(value) = best {
            let dest = self.dest.resolve_address(ctx)?;
            ctx.memory.write(dest, value)?;
        }
        Ok(true)
    }
}

struct Select {
    gate: Operand,
    first: Operand,
    second: Operand,
    dest: Operand,
}

fn select(name: &str, args: &[Operand]) -> Result<Box<dyn Instruction>, Error> {
    let &[gate, first, second, dest] = args else {
        return Err(arity(name, "seletor BOOL, valor 0, valor 1 e destino"));
    };
    gate.require(DataType::Bool)?;
    let kind = first.kind()?;
    second.require(kind)?;
    Ok(Box::new(Select {
        gate,
        first,
        second,
        dest: dest.destination_operand(kind)?,
    }))
}

impl Instruction for Select {
    fn writes(&self) -> Vec<Address> {
        self.dest.addresses()
    }
    fn execute(&mut self, ctx: &mut Context<'_>, power: bool) -> Result<bool, Error> {
        if !power {
            return Ok(false);
        }
        let chosen = if self.gate.read(ctx)?.as_bool()? {
            self.second
        } else {
            self.first
        };
        let value = chosen.read(ctx)?;
        let dest = self.dest.resolve_address(ctx)?;
        ctx.memory.write(dest, value)?;
        Ok(true)
    }
}

struct Power {
    base: Operand,
    exponent: Option<Operand>,
    dest: Operand,
}

fn real_source(name: &str, operand: Operand) -> Result<(), Error> {
    match require_numeric(name, operand)? {
        DataType::Time => Err(Error::Invalid(format!("{name} não aceita TIME"))),
        _ => Ok(()),
    }
}

fn sqrt(name: &str, args: &[Operand]) -> Result<Box<dyn Instruction>, Error> {
    let &[base, dest] = args else {
        return Err(arity(name, "valor e destino REAL"));
    };
    real_source(name, base)?;
    Ok(Box::new(Power {
        base,
        exponent: None,
        dest: dest.destination_operand(DataType::Real)?,
    }))
}

fn expt(name: &str, args: &[Operand]) -> Result<Box<dyn Instruction>, Error> {
    let &[base, exponent, dest] = args else {
        return Err(arity(name, "base, expoente e destino REAL"));
    };
    real_source(name, base)?;
    real_source(name, exponent)?;
    Ok(Box::new(Power {
        base,
        exponent: Some(exponent),
        dest: dest.destination_operand(DataType::Real)?,
    }))
}

impl Instruction for Power {
    fn writes(&self) -> Vec<Address> {
        self.dest.addresses()
    }
    fn execute(&mut self, ctx: &mut Context<'_>, power: bool) -> Result<bool, Error> {
        if !power {
            return Ok(false);
        }
        let base = self.base.read(ctx)?.as_number();
        let y = match self.exponent {
            // `sqrt` is correctly rounded by IEC 60559 on every platform.
            None if base < 0.0 => f64::NAN,
            None => base.sqrt(),
            // libm keeps `pow` bit-identical on Windows and Linux.
            Some(exponent) => libm::pow(base, exponent.read(ctx)?.as_number()),
        };
        let dest = self.dest.resolve_address(ctx)?;
        store(ctx, dest, Number::Real(y), Rounding::Nearest)?;
        Ok(true)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BitMode {
    Test,
    Set,
    Reset,
    Out,
}

struct Bit {
    word: Operand,
    index: Operand,
    width: u32,
    mode: BitMode,
}

fn bit(name: &str, args: &[Operand]) -> Result<Box<dyn Instruction>, Error> {
    let &[mut word, index] = args else {
        return Err(arity(name, "palavra INT/DINT e número do bit"));
    };
    let width = match word.kind()? {
        DataType::Int => 16,
        DataType::DInt => 32,
        kind => {
            return Err(Error::Invalid(format!(
                "{name} espera INT ou DINT, encontrado {kind:?}"
            )));
        }
    };
    let index_kind = index.kind()?;
    if !matches!(index_kind, DataType::Int | DataType::DInt) {
        return Err(Error::Type {
            expected: DataType::Int,
            actual: index_kind,
        });
    }
    if let Operand::Literal(value) = index {
        bit_index(value, width)?;
    }
    let mode = match name {
        "TEST_BIT" => BitMode::Test,
        "SET_BIT" => BitMode::Set,
        "RESET_BIT" => BitMode::Reset,
        _ => BitMode::Out,
    };
    if mode != BitMode::Test {
        word = word.destination_operand(word.kind()?)?;
    }
    Ok(Box::new(Bit {
        word,
        index,
        width,
        mode,
    }))
}

fn bit_index(value: Value, width: u32) -> Result<u32, Error> {
    let n = value.as_number();
    if (0.0..f64::from(width)).contains(&n) {
        Ok(n as u32)
    } else {
        Err(Error::Invalid(format!(
            "Bit {n} fora da palavra (0 a {})",
            width - 1
        )))
    }
}

impl Instruction for Bit {
    fn writes(&self) -> Vec<Address> {
        if self.mode == BitMode::Test {
            Vec::new()
        } else {
            self.word.addresses()
        }
    }
    fn execute(&mut self, ctx: &mut Context<'_>, power: bool) -> Result<bool, Error> {
        let write = match self.mode {
            BitMode::Test | BitMode::Set | BitMode::Reset if !power => return Ok(false),
            BitMode::Test => None,
            BitMode::Set => Some(true),
            BitMode::Reset => Some(false),
            BitMode::Out => Some(power),
        };
        let n = bit_index(self.index.read(ctx)?, self.width)?;
        let word = self.word.read(ctx)?;
        let bits = match word {
            Value::Int(v) => i64::from(v as u16),
            Value::DInt(v) => i64::from(v as u32),
            other => {
                return Err(Error::Type {
                    expected: DataType::Int,
                    actual: other.kind(),
                });
            }
        };
        let mask = 1_i64 << n;
        let Some(on) = write else {
            return Ok(bits & mask != 0);
        };
        let bits = if on { bits | mask } else { bits & !mask };
        let out = match word {
            Value::Int(_) => Value::Int(bits as u16 as i16),
            _ => Value::DInt(bits as u32 as i32),
        };
        let dest = self.word.resolve_address(ctx)?;
        ctx.memory.write(dest, out)?;
        Ok(power)
    }
}
