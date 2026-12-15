mod analog;
mod control;
mod functions;
mod numeric;
mod sequential;
mod state;
use crate::{Address, Context, DataType, Error, Instruction, Value};
use state::{Reader, Writer, invalid_state};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Operand {
    Literal(Value),
    Ref(Address),
    Target(usize),
}

impl Operand {
    pub fn kind(self) -> Result<DataType, Error> {
        match self {
            Self::Literal(v) => Ok(v.kind()),
            Self::Ref(a) => Ok(a.area.kind()),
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
    pub fn read(self, ctx: &Context<'_>) -> Result<Value, Error> {
        match self {
            Self::Literal(v) => Ok(v),
            Self::Ref(a) => ctx.memory.read(a),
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
        numeric::register(&mut reg);
        control::register(&mut reg);
        functions::register(&mut reg);
        for name in ["NO", "NC", "P", "N", "COIL", "NOT_COIL", "SET", "RESET"] {
            reg.register(name, discrete);
        }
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
    address: Address,
    mode: Coil,
}

impl Instruction for Write {
    fn writes(&self) -> Vec<Address> {
        vec![self.address]
    }
    fn execute(&mut self, ctx: &mut Context<'_>, power: bool) -> Result<bool, Error> {
        let bit = match self.mode {
            Coil::Normal => power,
            Coil::Negated => !power,
            Coil::Set if power => true,
            Coil::Reset if power => false,
            _ => return Ok(power),
        };
        ctx.memory.write(self.address, Value::Bool(bit))?;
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
            let address = source.destination(DataType::Bool)?;
            let mode = match name {
                "COIL" => Coil::Normal,
                "NOT_COIL" => Coil::Negated,
                "SET" => Coil::Set,
                "RESET" => Coil::Reset,
                _ => return Err(Error::Invalid(name.into())),
            };
            return Ok(Box::new(Write { address, mode }));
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
