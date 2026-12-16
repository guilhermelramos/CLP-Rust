use super::state::{Reader, Writer, invalid_state};
use super::{Operand, Registry, arity};
use crate::{Address, Area, Context, DataType, Error, Instruction, OVERFLOW, Value};

pub(super) fn register(reg: &mut Registry) {
    for name in ["TON", "TOF", "TP", "RTO", "TONR"] {
        reg.register(name, timer);
    }
    for name in ["CTU", "CTD", "CTUD"] {
        reg.register(name, counter);
    }
    for name in ["RS", "SR"] {
        reg.register(name, latch);
    }
}

const OFF: Operand = Operand::Literal(Value::Bool(false));

fn optional_bit(arg: Option<&Operand>) -> Result<Operand, Error> {
    arg.copied().unwrap_or(OFF).require(DataType::Bool)
}

fn instance_index(operand: Operand, kind: Area) -> Result<usize, Error> {
    let a = operand.address()?;
    if a.area != kind {
        return Err(Error::Invalid(format!("Esperada uma instância {kind:?}")));
    }
    Ok(a.index)
}

struct Latch {
    output: Operand,
    reset: Operand,
    set_dominant: bool,
}

fn latch(name: &str, args: &[Operand]) -> Result<Box<dyn Instruction>, Error> {
    let &[dest, reset] = args else {
        return Err(arity(name, "saída e reset"));
    };
    Ok(Box::new(Latch {
        output: dest.destination_operand(DataType::Bool)?,
        reset: reset.require(DataType::Bool)?,
        set_dominant: name == "SR",
    }))
}

impl Instruction for Latch {
    fn writes(&self) -> Vec<Address> {
        self.output.addresses()
    }
    fn execute(&mut self, ctx: &mut Context<'_>, power: bool) -> Result<bool, Error> {
        let reset = self.reset.read(ctx)?.as_bool()?;
        let output = self.output.resolve_address(ctx)?;
        if power || reset {
            ctx.memory
                .write(output, Value::Bool(power && (self.set_dominant || !reset)))?;
        }
        ctx.memory.read(output)?.as_bool()
    }
}

#[derive(Clone, Copy)]
enum Delay {
    On,
    Off,
    Pulse,
    Retentive,
}

struct Timer {
    mode: Delay,
    index: usize,
    preset: Operand,
    reset: Operand,
    previous: bool,
    started: Option<u64>,
    saved: u64,
    restore: bool,
    /// TP expired with IN still high: ET follows the current PT until IN falls.
    pulse_done: bool,
}

fn timer(name: &str, args: &[Operand]) -> Result<Box<dyn Instruction>, Error> {
    let [instance, preset, ..] = args else {
        return Err(arity(name, "timer, PT e reset opcional"));
    };
    if args.len() > 3 {
        return Err(arity(name, "timer, PT e reset opcional"));
    }
    let mode = match name {
        "TON" => Delay::On,
        "TOF" => Delay::Off,
        "TP" => Delay::Pulse,
        _ => Delay::Retentive,
    };
    Ok(Box::new(Timer {
        mode,
        index: instance_index(*instance, Area::TimerQ)?,
        preset: preset.require(DataType::Time)?,
        reset: optional_bit(args.get(2))?,
        previous: false,
        started: None,
        saved: 0,
        restore: false,
        pulse_done: false,
    }))
}

impl Timer {
    fn tick(&mut self, input: bool, now: u64, pt: u64) -> (bool, u64) {
        match self.mode {
            Delay::On if input => {
                let elapsed = now.saturating_sub(*self.started.get_or_insert(now));
                (elapsed >= pt, elapsed.min(pt))
            }
            Delay::On => {
                self.started = None;
                (false, 0)
            }
            Delay::Off if input => {
                self.started = None;
                self.saved = 0;
                (true, 0)
            }
            Delay::Off => {
                if self.previous {
                    self.started = Some(now);
                }
                if let Some(start) = self.started {
                    let elapsed = now.saturating_sub(start);
                    if elapsed < pt {
                        return (true, elapsed);
                    }
                    // Changing PT after expiry must not energize Q again.
                    self.started = None;
                    self.saved = pt;
                }
                (false, self.saved.min(pt))
            }
            Delay::Pulse => {
                // Finish an expired pulse before sampling a new rising edge, so an
                // edge after expiry starts a new pulse instead of being lost.
                if let Some(start) = self.started {
                    let elapsed = now.saturating_sub(start);
                    if elapsed < pt {
                        return (true, elapsed);
                    }
                    self.started = None;
                    // With IN still high, ET shows the current PT until IN falls
                    // (IEC 61131-3). A rising edge in this same scan starts a new pulse.
                    self.pulse_done = input && self.previous;
                    self.saved = if input { pt } else { 0 };
                }
                if input && !self.previous {
                    self.pulse_done = false;
                    self.started = Some(now);
                    self.saved = 0;
                    if pt == 0 {
                        self.started = None;
                        return (false, 0);
                    }
                    return (true, 0);
                }
                if input {
                    if self.pulse_done {
                        (false, pt)
                    } else {
                        (false, self.saved.min(pt))
                    }
                } else {
                    self.pulse_done = false;
                    self.saved = 0;
                    (false, 0)
                }
            }
            Delay::Retentive => {
                if input {
                    self.started.get_or_insert(now);
                } else if let Some(start) = self.started.take() {
                    self.saved = self.saved.saturating_add(now.saturating_sub(start));
                }
                let elapsed = self
                    .saved
                    .saturating_add(self.started.map_or(0, |t| now.saturating_sub(t)));
                (elapsed >= pt, elapsed.min(pt))
            }
        }
    }
}

impl Instruction for Timer {
    fn writes(&self) -> Vec<Address> {
        vec![Address::new(Area::TimerQ, self.index)]
    }
    fn execute(&mut self, ctx: &mut Context<'_>, power: bool) -> Result<bool, Error> {
        let Value::Time(pt) = self.preset.read(ctx)? else {
            return Err(Error::Invalid("PT precisa ser TIME".into()));
        };
        let reset = self.reset.read(ctx)?.as_bool()?;
        let ticks = ctx
            .clock
            .now_ms
            .checked_div(ctx.resolution_ms)
            .ok_or_else(|| Error::Invalid("Resolução de timer inválida".into()))?;
        let now = ticks * ctx.resolution_ms;
        if self.restore
            && matches!(self.mode, Delay::Retentive)
            && let Value::Time(et) = ctx.memory.read(Address::new(Area::TimerEt, self.index))?
        {
            self.saved = et;
        }
        self.restore = false;
        let (q, et) = if reset {
            self.started = None;
            self.saved = 0;
            self.pulse_done = false;
            (false, 0)
        } else {
            self.tick(power, now, pt)
        };
        // Releasing Reset with IN still high must not fabricate a rising edge.
        self.previous = power;
        for (field, value) in [
            (Area::TimerIn, Value::Bool(power)),
            (Area::TimerPt, Value::Time(pt)),
            (Area::TimerQ, Value::Bool(q)),
            (Area::TimerEt, Value::Time(et)),
        ] {
            ctx.memory.write(Address::new(field, self.index), value)?;
        }
        Ok(q)
    }
    fn restart(&mut self, cold: bool) {
        self.previous = false;
        self.saved = 0;
        self.started = None;
        self.pulse_done = false;
        self.restore = !cold;
    }
    fn snapshot(&self) -> Option<Vec<u8>> {
        let mut writer = Writer::new();
        writer.bool(self.previous);
        writer.opt_u64(self.started);
        writer.u64(self.saved);
        writer.bool(self.restore);
        writer.bool(self.pulse_done);
        Some(writer.finish())
    }
    fn restore(&mut self, state: Option<&[u8]>) -> Result<(), Error> {
        let mut reader = Reader::new(state.ok_or_else(invalid_state)?);
        let previous = reader.bool()?;
        let started = reader.opt_u64()?;
        let saved = reader.u64()?;
        let restore = reader.bool()?;
        let pulse_done = reader.bool()?;
        reader.finish()?;
        self.previous = previous;
        self.started = started;
        self.saved = saved;
        self.restore = restore;
        self.pulse_done = pulse_done;
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    Up,
    Down,
    Both,
}

struct Counter {
    index: usize,
    mode: Direction,
    preset: Operand,
    down: Operand,
    reset: Operand,
    load: Operand,
    last_up: bool,
    last_down: bool,
}

fn counter(name: &str, args: &[Operand]) -> Result<Box<dyn Instruction>, Error> {
    let [instance, preset, ..] = args else {
        return Err(arity(name, "contador e PV"));
    };
    let (mode, down, reset, load) = match name {
        "CTU" if args.len() <= 3 => (Direction::Up, OFF, optional_bit(args.get(2))?, OFF),
        "CTD" if args.len() <= 3 => (Direction::Down, OFF, OFF, optional_bit(args.get(2))?),
        "CTUD" if (3..=5).contains(&args.len()) => (
            Direction::Both,
            optional_bit(args.get(2))?,
            optional_bit(args.get(3))?,
            optional_bit(args.get(4))?,
        ),
        _ => {
            return Err(arity(
                name,
                if name == "CTUD" {
                    "C, PV, CD [, R [, LD]]"
                } else {
                    "C, PV [, R ou LD]"
                },
            ));
        }
    };
    Ok(Box::new(Counter {
        index: instance_index(*instance, Area::CounterQ)?,
        preset: preset.require(DataType::Int)?,
        mode,
        down,
        reset,
        load,
        last_up: false,
        last_down: false,
    }))
}

impl Instruction for Counter {
    fn writes(&self) -> Vec<Address> {
        vec![Address::new(Area::CounterQ, self.index)]
    }
    fn execute(&mut self, ctx: &mut Context<'_>, power: bool) -> Result<bool, Error> {
        let up = self.mode != Direction::Down && power;
        let down = if self.mode == Direction::Down {
            power
        } else {
            self.down.read(ctx)?.as_bool()?
        };
        let rising_up = up && !self.last_up;
        let rising_down = down && !self.last_down;
        self.last_up = up;
        self.last_down = down;
        let cv_addr = Address::new(Area::CounterCv, self.index);
        let (Value::Int(mut cv), Value::Int(pv)) =
            (ctx.memory.read(cv_addr)?, self.preset.read(ctx)?)
        else {
            return Err(Error::Invalid("CV e PV precisam ser INT".into()));
        };
        if self.reset.read(ctx)?.as_bool()? {
            cv = 0;
        } else if self.load.read(ctx)?.as_bool()? {
            cv = pv;
        } else if rising_up != rising_down {
            let step = if rising_up { 1 } else { -1 };
            if cv.checked_add(step).is_none() {
                ctx.memory.write(OVERFLOW, Value::Bool(true))?;
            }
            cv = cv.saturating_add(step);
        }
        let q = if self.mode == Direction::Down {
            cv <= 0
        } else {
            cv >= pv
        };
        ctx.memory.write(cv_addr, Value::Int(cv))?;
        ctx.memory
            .write(Address::new(Area::CounterQ, self.index), Value::Bool(q))?;
        ctx.memory.write(
            Address::new(Area::CounterDown, self.index),
            Value::Bool(cv <= 0),
        )?;
        Ok(q)
    }
    fn restart(&mut self, _cold: bool) {
        self.last_up = false;
        self.last_down = false;
    }
    fn snapshot(&self) -> Option<Vec<u8>> {
        let mut writer = Writer::new();
        writer.bool(self.last_up);
        writer.bool(self.last_down);
        Some(writer.finish())
    }
    fn restore(&mut self, state: Option<&[u8]>) -> Result<(), Error> {
        let mut reader = Reader::new(state.ok_or_else(invalid_state)?);
        let last_up = reader.bool()?;
        let last_down = reader.bool()?;
        reader.finish()?;
        self.last_up = last_up;
        self.last_down = last_down;
        Ok(())
    }
}
