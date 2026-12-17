use super::state::{Reader, Writer, invalid_state};
use super::{Operand, Registry, arity};
use crate::{Address, Context, DIV_ZERO, DataType, Error, Instruction, OVERFLOW, Value};

pub(super) fn register(reg: &mut Registry) {
    for name in ["NORM_X", "SCALE_X"] {
        reg.register(name, scale);
    }
    reg.register("PID", pid);
}

fn numeric(ctx: &Context<'_>, arg: Operand) -> Result<f64, Error> {
    Ok(arg.read(ctx)?.as_number())
}

struct Scale {
    low: Operand,
    high: Operand,
    input: Operand,
    output: Operand,
    normalize: bool,
}

fn scale(name: &str, args: &[Operand]) -> Result<Box<dyn Instruction>, Error> {
    let &[low, input, high, dest] = args else {
        return Err(arity(name, "mínimo, valor, máximo e destino"));
    };
    let normalize = name == "NORM_X";
    let kind = low.kind()?;
    if !matches!(kind, DataType::Real | DataType::Int | DataType::DInt) {
        return Err(Error::Invalid("Escala exige limites numéricos".into()));
    }
    high.require(kind)?;
    input.require(if normalize { kind } else { DataType::Real })?;
    let output = dest.destination_operand(if normalize { DataType::Real } else { kind })?;
    Ok(Box::new(Scale {
        low,
        high,
        input,
        output,
        normalize,
    }))
}

impl Instruction for Scale {
    fn writes(&self) -> Vec<Address> {
        self.output.addresses()
    }
    fn execute(&mut self, ctx: &mut Context<'_>, power: bool) -> Result<bool, Error> {
        if !power {
            return Ok(false);
        }
        let (low, high, x) = (
            numeric(ctx, self.low)?,
            numeric(ctx, self.high)?,
            numeric(ctx, self.input)?,
        );
        let output = self.output.resolve_address(ctx)?;
        let kind = output.area.kind();
        if low >= high {
            // Invalid range: ENO off and zero output, never a value from an inverted range.
            if self.normalize && low == high {
                ctx.memory.write(DIV_ZERO, Value::Bool(true))?;
            }
            ctx.memory.write(output, kind.zero())?;
            return Ok(false);
        }
        let y = if !self.normalize {
            low + x * (high - low)
        } else {
            (x - low) / (high - low)
        };
        let (min, max) = match kind {
            DataType::Int => (i16::MIN as f64, i16::MAX as f64),
            DataType::DInt => (i32::MIN as f64, i32::MAX as f64),
            _ => (f32::MIN as f64, f32::MAX as f64),
        };
        let val = match kind {
            DataType::Int => {
                let rounded = y.round();
                if rounded < min || rounded > max {
                    ctx.memory.write(OVERFLOW, Value::Bool(true))?;
                }
                Value::Int(rounded as i16)
            }
            DataType::DInt => {
                let rounded = y.round();
                if rounded < min || rounded > max {
                    ctx.memory.write(OVERFLOW, Value::Bool(true))?;
                }
                Value::DInt(rounded as i32)
            }
            _ => {
                if y < min || y > max {
                    ctx.memory.write(OVERFLOW, Value::Bool(true))?;
                }
                Value::Real(y.clamp(min, max) as f32)
            }
        };
        ctx.memory.write(output, val)?;
        Ok(true)
    }
}

struct Pid {
    terms: [Operand; 5],
    auto: Operand,
    manual: Operand,
    output: Operand,
    low: Operand,
    high: Operand,
    integral: f64,
    last: Option<(u64, f64)>,
    was_manual: bool,
}

fn pid(name: &str, args: &[Operand]) -> Result<Box<dyn Instruction>, Error> {
    let [sp, pv, kp, ki, kd, auto, manual, out, limits @ ..] = args else {
        return Err(arity(
            name,
            "SP, PV, Kp, Ki, Kd, automático, manual, saída [, mín, máx]",
        ));
    };
    let (low, high) = match limits {
        [] => (
            Operand::Literal(Value::Real(0.0)),
            Operand::Literal(Value::Real(100.0)),
        ),
        &[low, high] => (low, high),
        _ => return Err(arity(name, "8 ou 10 operandos")),
    };
    for &arg in [sp, pv, kp, ki, kd, manual, &low, &high] {
        arg.require(DataType::Real)?;
    }
    auto.require(DataType::Bool)?;
    if let (Operand::Literal(Value::Real(a)), Operand::Literal(Value::Real(b))) = (low, high)
        && a >= b
    {
        return Err(Error::Invalid("PID exige mínimo menor que máximo".into()));
    }
    Ok(Box::new(Pid {
        terms: [*sp, *pv, *kp, *ki, *kd],
        auto: *auto,
        manual: *manual,
        output: out.destination_operand(DataType::Real)?,
        low,
        high,
        integral: 0.0,
        last: None,
        was_manual: false,
    }))
}

impl Instruction for Pid {
    fn writes(&self) -> Vec<Address> {
        self.output.addresses()
    }
    fn execute(&mut self, ctx: &mut Context<'_>, power: bool) -> Result<bool, Error> {
        let output = self.output.resolve_address(ctx)?;
        if !power {
            self.last = None;
            if self.was_manual {
                // The manual output is gone (now forced to zero), so its tracking
                // integral must not be used for bumpless transfer on re-enable.
                self.was_manual = false;
                self.integral = 0.0;
            }
            ctx.memory.write(output, Value::Real(0.0))?;
            return Ok(false);
        }
        let mut values = [0.0; 5];
        for (v, arg) in values.iter_mut().zip(self.terms) {
            *v = numeric(ctx, arg)?;
        }
        let [sp, pv, kp, ki, kd] = values;
        let (low, high) = (numeric(ctx, self.low)?, numeric(ctx, self.high)?);
        if low >= high {
            return Err(Error::Invalid("Limites do PID invertidos".into()));
        }
        let auto = self.auto.read(ctx)?.as_bool()?;
        let now = ctx.clock.now_ms;
        let dt = self
            .last
            .map_or(ctx.period_ms, |(then, _)| now.saturating_sub(then)) as f64
            * 0.001;
        let error = sp - pv;
        let p = kp * error;
        // Derivative on measurement avoids a kick on setpoint changes.
        let d = if let Some((_, previous)) = self.last
            && dt > 0.0
        {
            -kd * (pv - previous) / dt
        } else {
            0.0
        };
        let y = if !auto {
            let u = numeric(ctx, self.manual)?.clamp(low, high);
            self.integral = u - p;
            u
        } else if self.was_manual {
            let u = ctx.memory.read(output)?.as_number().clamp(low, high);
            self.integral = u - p - d;
            u
        } else {
            let increment = ki * error * dt;
            // Integrate up to the limit. Reject only the excess so an integral-only
            // controller can still reach either stop in one large time step.
            let current = p + self.integral + d;
            self.integral += increment.clamp((low - current).min(0.0), (high - current).max(0.0));
            (p + self.integral + d).clamp(low, high)
        };
        self.last = Some((now, pv));
        self.was_manual = !auto;
        ctx.memory.write(output, Value::Real(y as f32))?;
        Ok(true)
    }
    fn restart(&mut self, _cold: bool) {
        self.integral = 0.0;
        self.last = None;
        self.was_manual = false;
    }
    fn snapshot(&self) -> Option<Vec<u8>> {
        let mut writer = Writer::new();
        writer.f64(self.integral);
        writer.opt_sample(self.last);
        writer.bool(self.was_manual);
        Some(writer.finish())
    }
    fn restore(&mut self, state: Option<&[u8]>) -> Result<(), Error> {
        let mut reader = Reader::new(state.ok_or_else(invalid_state)?);
        let integral = reader.f64()?;
        let last = reader.opt_sample()?;
        let was_manual = reader.bool()?;
        reader.finish()?;
        self.integral = integral;
        self.last = last;
        self.was_manual = was_manual;
        Ok(())
    }
}
