mod analog;
mod control;
mod datetime;
mod functions;
mod numeric;
mod sequential;
mod state;
use crate::{Address, Context, DataType, Error, Instruction, Value};
use state::{Reader, Writer, invalid_state};
use std::collections::BTreeMap;

/// How an array element is selected: a constant index or a runtime INT/DINT word.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ArrayIndex {
    Const(i64),
    Ref(Address),
}

/// A statically declared array mapped onto consecutive cells of one memory bank.
/// `base` is the address of the `low` element.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArrayAccess {
    pub base: Address,
    pub low: i32,
    pub high: i32,
    pub index: ArrayIndex,
}

impl ArrayAccess {
    pub fn len(&self) -> usize {
        usize::try_from(i64::from(self.high) - i64::from(self.low) + 1).unwrap_or(0)
    }
    pub fn is_empty(&self) -> bool {
        self.high < self.low
    }
    fn address_at(&self, index: i64) -> Result<Address, Error> {
        if index < i64::from(self.low) || index > i64::from(self.high) {
            return Err(Error::ArrayIndex {
                index,
                low: self.low,
                high: self.high,
            });
        }
        let offset =
            usize::try_from(index - i64::from(self.low)).map_err(|_| Error::ArrayIndex {
                index,
                low: self.low,
                high: self.high,
            })?;
        let at = self
            .base
            .index
            .checked_add(offset)
            .ok_or(Error::ArrayIndex {
                index,
                low: self.low,
                high: self.high,
            })?;
        Ok(Address::new(self.base.area, at))
    }
    pub fn resolve(&self, ctx: &Context<'_>) -> Result<Address, Error> {
        let index = match self.index {
            ArrayIndex::Const(index) => index,
            ArrayIndex::Ref(register) => match ctx.memory.read(register)? {
                Value::Int(v) => i64::from(v),
                Value::DInt(v) => i64::from(v),
                other => {
                    return Err(Error::Type {
                        expected: DataType::Int,
                        actual: other.kind(),
                    });
                }
            },
        };
        self.address_at(index)
    }
    /// In-bounds constant access gives one element; variable access covers the
    /// whole range for cross-reference and diagnostics.
    pub fn possible_addresses(&self) -> Vec<Address> {
        match self.index {
            ArrayIndex::Const(index) => self.address_at(index).into_iter().collect(),
            ArrayIndex::Ref(_) => {
                let len = self.len();
                (0..len)
                    .filter_map(|offset| {
                        self.base
                            .index
                            .checked_add(offset)
                            .map(|index| Address::new(self.base.area, index))
                    })
                    .collect()
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Operand {
    Literal(Value),
    Ref(Address),
    Target(usize),
    Array(ArrayAccess),
}

impl Operand {
    pub fn kind(self) -> Result<DataType, Error> {
        match self {
            Self::Literal(v) => Ok(v.kind()),
            Self::Ref(a) => Ok(a.area.kind()),
            Self::Array(a) => Ok(a.base.area.kind()),
            Self::Target(_) => Err(Error::Invalid("Esperado valor ou endereço".into())),
        }
    }
    pub fn require(self, kind: DataType) -> Result<Self, Error> {
        let actual = self.kind()?;
        if actual != kind {
            return Err(Error::Type {
                expected: kind,
                actual,
            });
        }
        Ok(self)
    }
    /// A static address operand. Array elements are rejected here because
    /// their address may depend on the runtime index.
    pub fn address(self) -> Result<Address, Error> {
        match self {
            Self::Ref(a) => Ok(a),
            _ => Err(Error::Invalid("Esperado um endereço".into())),
        }
    }
    pub fn destination(self, kind: DataType) -> Result<Address, Error> {
        let a = self.require(kind)?.address()?;
        if !a.area.writable() {
            return Err(Error::Invalid(format!("{a:?} é somente leitura")));
        }
        Ok(a)
    }
    /// Validate a writable destination and keep it as an operand so a later
    /// execution can resolve a variable array index.
    pub fn destination_operand(self, kind: DataType) -> Result<Self, Error> {
        let actual = self.kind()?;
        if actual != kind {
            return Err(Error::Type {
                expected: kind,
                actual,
            });
        }
        match self {
            Self::Ref(a) if a.area.writable() => Ok(self),
            Self::Array(access) if access.base.area.writable() => Ok(self),
            Self::Ref(_) | Self::Array(_) => Err(Error::Invalid("Endereço somente leitura".into())),
            _ => Err(Error::Invalid("Esperado um endereço".into())),
        }
    }
    pub fn resolve_address(self, ctx: &Context<'_>) -> Result<Address, Error> {
        match self {
            Self::Ref(a) => Ok(a),
            Self::Array(access) => access.resolve(ctx),
            _ => Err(Error::Invalid("Esperado um endereço".into())),
        }
    }
    /// Addresses this operand can read or write, in order. Used by the cross
    /// reference; a constant access points to one element and a variable one
    /// covers the whole declared range.
    pub fn addresses(self) -> Vec<Address> {
        match self {
            Self::Ref(a) => vec![a],
            Self::Array(access) => access.possible_addresses(),
            _ => Vec::new(),
        }
    }
    pub fn index_register(self) -> Option<Address> {
        match self {
            Self::Array(access) => match access.index {
                ArrayIndex::Ref(register) => Some(register),
                ArrayIndex::Const(_) => None,
            },
            _ => None,
        }
    }
    pub fn read(self, ctx: &Context<'_>) -> Result<Value, Error> {
        match self {
            Self::Literal(v) => Ok(v),
            Self::Ref(a) => ctx.memory.read(a),
            Self::Array(access) => {
                let address = access.resolve(ctx)?;
                ctx.memory.read(address)
            }
            Self::Target(_) => Err(Error::Invalid("Rótulo usado como valor".into())),
        }
    }
}

pub type Factory = fn(&str, &[Operand]) -> Result<Box<dyn Instruction>, Error>;

#[derive(Default)]
pub struct Registry {
    factories: BTreeMap<String, Factory>,
}

impl Registry {
    pub fn standard() -> Self {
        let mut reg = Self::default();
        sequential::register(&mut reg);
        analog::register(&mut reg);
        datetime::register(&mut reg);
        numeric::register(&mut reg);
        control::register(&mut reg);
        functions::register(&mut reg);
        for name in ["NO", "NC", "P", "N", "COIL", "NOT_COIL", "SET", "RESET"] {
            reg.register(name, discrete);
        }
        reg
    }
    /// Standard set where arithmetic operations abort with [`Error::Arithmetic`]
    /// on division/modulo by zero and overflow instead of only flagging the
    /// system bits. Used by Structured Text so arithmetic errors fault the PLC.
    pub fn standard_with_arithmetic_faults() -> Self {
        let mut reg = Self::standard();
        numeric::register_faulting(&mut reg);
        reg
    }
    pub fn register(&mut self, name: &str, factory: Factory) {
        self.factories.insert(name.to_ascii_uppercase(), factory);
    }
    pub fn create(&self, name: &str, args: &[Operand]) -> Result<Box<dyn Instruction>, Error> {
        let factory = self
            .factories
            .get(name)
            .ok_or_else(|| Error::Invalid(format!("Instrução desconhecida: {name}")))?;
        factory(name, args)
    }
}

fn arity(name: &str, expected: &str) -> Error {
    Error::Invalid(format!("{name} espera {expected}"))
}

enum Contact {
    Open,
    Closed,
    Rising,
    Falling,
}
struct Read {
    source: Operand,
    mode: Contact,
    previous: bool,
}

impl Instruction for Read {
    fn execute(&mut self, ctx: &mut Context<'_>, power: bool) -> Result<bool, Error> {
        let bit = self.source.read(ctx)?.as_bool()?;
        let on = match self.mode {
            Contact::Open => bit,
            Contact::Closed => !bit,
            Contact::Rising => bit && !self.previous,
            Contact::Falling => !bit && self.previous,
        };
        self.previous = bit;
        Ok(power && on)
    }
    fn restart(&mut self, _cold: bool) {
        self.previous = false;
    }
    fn snapshot(&self) -> Option<Vec<u8>> {
        let mut writer = Writer::new();
        writer.bool(self.previous);
        Some(writer.finish())
    }
    fn restore(&mut self, state: Option<&[u8]>) -> Result<(), Error> {
        let mut reader = Reader::new(state.ok_or_else(invalid_state)?);
        let previous = reader.bool()?;
        reader.finish()?;
        self.previous = previous;
        Ok(())
    }
}

enum Coil {
    Normal,
    Negated,
    Set,
    Reset,
}
struct Write {
    dest: Operand,
    mode: Coil,
}

impl Instruction for Write {
    fn writes(&self) -> Vec<Address> {
        self.dest.addresses()
    }
    fn execute(&mut self, ctx: &mut Context<'_>, power: bool) -> Result<bool, Error> {
        let bit = match self.mode {
            Coil::Normal => power,
            Coil::Negated => !power,
            Coil::Set if power => true,
            Coil::Reset if power => false,
            _ => return Ok(power),
        };
        let address = self.dest.resolve_address(ctx)?;
        ctx.memory.write(address, Value::Bool(bit))?;
        Ok(power)
    }
}

fn discrete(name: &str, args: &[Operand]) -> Result<Box<dyn Instruction>, Error> {
    let &[arg] = args else {
        return Err(arity(name, "1 operando BOOL"));
    };
    let source = arg.require(DataType::Bool)?;
    let mode = match name {
        "NO" => Contact::Open,
        "NC" => Contact::Closed,
        "P" => Contact::Rising,
        "N" => Contact::Falling,
        _ => {
            let dest = source.destination_operand(DataType::Bool)?;
            let mode = match name {
                "COIL" => Coil::Normal,
                "NOT_COIL" => Coil::Negated,
                "SET" => Coil::Set,
                "RESET" => Coil::Reset,
                _ => return Err(Error::Invalid(name.into())),
            };
            return Ok(Box::new(Write { dest, mode }));
        }
    };
    Ok(Box::new(Read {
        source,
        mode,
        previous: false,
    }))
}

#[cfg(test)]
mod tests;
