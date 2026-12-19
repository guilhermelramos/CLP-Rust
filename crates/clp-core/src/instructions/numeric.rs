use super::{Operand, Registry, arity};
use crate::{Address, Context, DIV_ZERO, DataType, Error, Instruction, OVERFLOW, Value};
use std::cmp::Ordering;

const COMPARISONS: &[&str] = &["EQ", "NE", "GT", "GE", "LT", "LE"];

pub(super) fn register(reg: &mut Registry) {
    for name in COMPARISONS {
        reg.register(name, compare);
    }
    for &(name, _) in OPERATIONS {
        reg.register(name, calculate);
    }
}

/// Re-registers arithmetic operations with scan-aborting error handling.
pub(super) fn register_faulting(reg: &mut Registry) {
    for &(name, _) in OPERATIONS {
        reg.register(name, calculate_faulting);
    }
}

struct Compare {
    lhs: Operand,
    rhs: Operand,
    accept: fn(Ordering) -> bool,
}

fn compare(name: &str, args: &[Operand]) -> Result<Box<dyn Instruction>, Error> {
    let &[lhs, rhs] = args else {
        return Err(arity(name, "dois valores do mesmo tipo"));
    };
    rhs.require(lhs.kind()?)?;
    if lhs.kind()? == DataType::Bool && !matches!(name, "EQ" | "NE") {
        return Err(Error::Invalid("BOOL admite somente EQ e NE".into()));
    }
    let accept: fn(Ordering) -> bool = match name {
        "EQ" => Ordering::is_eq,
        "NE" => Ordering::is_ne,
        "GT" => Ordering::is_gt,
        "GE" => Ordering::is_ge,
        "LT" => Ordering::is_lt,
        _ => Ordering::is_le,
    };
    Ok(Box::new(Compare { lhs, rhs, accept }))
}

impl Instruction for Compare {
    fn execute(&mut self, ctx: &mut Context<'_>, power: bool) -> Result<bool, Error> {
        if !power {
            return Ok(false);
        }
        let (lhs, rhs) = (self.lhs.read(ctx)?, self.rhs.read(ctx)?);
        let order = match (lhs, rhs) {
            (Value::Bool(a), Value::Bool(b)) => a.cmp(&b),
            (Value::Int(a), Value::Int(b)) => a.cmp(&b),
            (Value::DInt(a), Value::DInt(b)) => a.cmp(&b),
            (Value::Time(a), Value::Time(b)) => a.cmp(&b),
            (Value::Real(a), Value::Real(b)) => a
                .partial_cmp(&b)
                .ok_or_else(|| Error::Invalid("REAL inválido".into()))?,
            _ => {
                return Err(Error::Type {
                    expected: lhs.kind(),
                    actual: rhs.kind(),
                });
            }
        };
        Ok((self.accept)(order))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Neg,
    Abs,
    Move,
    And,
    Or,
    Xor,
    Not,
    Shl,
    Shr,
    Rol,
    Ror,
}
use Op::*;

impl Op {
    fn name(self) -> &'static str {
        match self {
            Add => "ADD",
            Sub => "SUB",
            Mul => "MUL",
            Div => "DIV",
            Mod => "MOD",
            Neg => "NEG",
            Abs => "ABS",
            Move => "MOVE",
            And => "AND",
            Or => "OR",
            Xor => "XOR",
            Not => "NOT",
            Shl => "SHL",
            Shr => "SHR",
            Rol => "ROL",
            Ror => "ROR",
        }
    }
}

const OPERATIONS: &[(&str, Op)] = &[
    ("ADD", Add),
    ("SUB", Sub),
    ("MUL", Mul),
    ("DIV", Div),
    ("MOD", Mod),
    ("NEG", Neg),
    ("ABS", Abs),
    ("MOVE", Move),
    ("AND", And),
    ("OR", Or),
    ("XOR", Xor),
    ("NOT", Not),
    ("SHL", Shl),
    ("SHR", Shr),
    ("ROL", Rol),
    ("ROR", Ror),
];

struct Calculate {
    op: Op,
    lhs: Operand,
    rhs: Operand,
    dest: Operand,
    /// Report division/modulo by zero and overflow as [`Error::Arithmetic`].
    fault: bool,
}

fn calculate(name: &str, args: &[Operand]) -> Result<Box<dyn Instruction>, Error> {
    build_calculate(name, args, false)
}

fn calculate_faulting(name: &str, args: &[Operand]) -> Result<Box<dyn Instruction>, Error> {
    build_calculate(name, args, true)
}

fn build_calculate(
    name: &str,
    args: &[Operand],
    fault: bool,
) -> Result<Box<dyn Instruction>, Error> {
    let &(_, op) = OPERATIONS
        .iter()
        .find(|&&(s, _)| s == name)
        .ok_or_else(|| Error::Invalid(name.into()))?;
    let unary = matches!(op, Move | Neg | Abs | Not);
    let (lhs, rhs, out) = match *args {
        [a, d] if unary => (a, a, d),
        [a, b, d] if !unary => (a, b, d),
        _ => {
            return Err(arity(
                name,
                if unary {
                    "valor e destino"
                } else {
                    "dois valores e destino"
                },
            ));
        }
    };
    let kind = lhs.kind()?;
    if op != Move
        && !matches!(kind, DataType::Int | DataType::DInt)
        && !(kind == DataType::Real && matches!(op, Add | Sub | Mul | Div | Neg | Abs))
    {
        return Err(Error::Invalid(format!(
            "Tipo {kind:?} inválido para {name}"
        )));
    }
    let shift = matches!(op, Shl | Shr | Rol | Ror);
    rhs.require(if shift { DataType::Int } else { kind })?;
    if shift && matches!(rhs,Operand::Literal(Value::Int(n)) if n<0) {
        return Err(Error::Invalid("Deslocamento negativo".into()));
    }
    Ok(Box::new(Calculate {
        op,
        lhs,
        rhs,
        dest: out.destination_operand(kind)?,
        fault,
    }))
}

impl Instruction for Calculate {
    fn writes(&self) -> Vec<Address> {
        self.dest.addresses()
    }
    fn execute(&mut self, ctx: &mut Context<'_>, power: bool) -> Result<bool, Error> {
        if !power {
            return Ok(false);
        }
        let a = self.lhs.read(ctx)?;
        let b = self.rhs.read(ctx)?;
        let value = if self.op == Move {
            a
        } else if matches!(self.op, Div | Mod) && b.as_number() == 0.0 {
            ctx.memory.write(DIV_ZERO, Value::Bool(true))?;
            if self.fault {
                return Err(Error::Arithmetic(format!(
                    "Divisão por zero em {} (divisor igual a zero)",
                    self.op.name()
                )));
            }
            a.kind().zero()
        } else {
            match (a, b) {
                (Value::Real(a), Value::Real(b)) => {
                    let x = match self.op {
                        Add => a + b,
                        Sub => a - b,
                        Mul => a * b,
                        Div => a / b,
                        Neg => -a,
                        Abs => a.abs(),
                        _ => return Err(Error::Invalid("Operação REAL inválida".into())),
                    };
                    if !x.is_finite() {
                        ctx.memory.write(OVERFLOW, Value::Bool(true))?;
                        if self.fault {
                            return Err(Error::Arithmetic(format!(
                                "Estouro aritmético em {} (resultado fora da faixa de REAL)",
                                self.op.name()
                            )));
                        }
                    }
                    Value::Real(x.clamp(f32::MIN, f32::MAX))
                }
                (Value::Int(a), Value::Int(b)) => self.integer(ctx, a.into(), b.into(), 16)?,
                (Value::DInt(a), Value::DInt(b)) => self.integer(ctx, a.into(), b.into(), 32)?,
                (Value::DInt(a), Value::Int(b)) => self.integer(ctx, a.into(), b.into(), 32)?,
                _ => {
                    return Err(Error::Type {
                        expected: a.kind(),
                        actual: b.kind(),
                    });
                }
            }
        };
        let dest = self.dest.resolve_address(ctx)?;
        ctx.memory.write(dest, value)?;
        Ok(true)
    }
}

impl Calculate {
    // i64 covers the exact product of any two signed DINTs, including MIN * MIN.
    fn integer(&self, ctx: &mut Context<'_>, a: i64, b: i64, width: u32) -> Result<Value, Error> {
        let max = (1_i64 << (width - 1)) - 1;
        let min = -max - 1;
        let n = match self.op {
            Add => a + b,
            Sub => a - b,
            Mul => a * b,
            Div => a / b,
            Mod => a % b,
            Neg => -a,
            Abs => a.abs(),
            And => a & b,
            Or => a | b,
            Xor => a ^ b,
            Not => !a,
            Move => a,
            Shl | Shr | Rol | Ror => {
                if b < 0 {
                    ctx.memory.write(OVERFLOW, Value::Bool(true))?;
                    if self.fault {
                        return Err(Error::Arithmetic(format!(
                            "Estouro aritmético em {} (deslocamento negativo)",
                            self.op.name()
                        )));
                    }
                    return Ok(self.dest.kind()?.zero());
                }
                let mask = (1_u64 << width) - 1;
                let bits = a as u64 & mask;
                let n = b as u32;
                let r = n % width;
                let word = match self.op {
                    Shl if n < width => bits << n,
                    Shr if n < width => bits >> n,
                    Rol => (bits << r) | (bits >> (width - r)),
                    Ror => (bits >> r) | (bits << (width - r)),
                    _ => 0,
                } & mask;
                return Ok(if width == 16 {
                    Value::Int(word as i16)
                } else {
                    Value::DInt(word as i32)
                });
            }
        };
        if !(min..=max).contains(&n) {
            ctx.memory.write(OVERFLOW, Value::Bool(true))?;
            if self.fault {
                let kind = if width == 16 { "INT" } else { "DINT" };
                return Err(Error::Arithmetic(format!(
                    "Estouro aritmético em {} (resultado fora da faixa de {kind})",
                    self.op.name()
                )));
            }
        }
        let n = n.clamp(min, max);
        Ok(if width == 16 {
            Value::Int(n as i16)
        } else {
            Value::DInt(n as i32)
        })
    }
}
