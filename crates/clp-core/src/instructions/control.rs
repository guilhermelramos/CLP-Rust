use super::{Operand, Registry, arity};
use crate::{Context, Error, Flow, Instruction};

pub(super) fn register(reg: &mut Registry) {
    for name in ["JMP", "CALL", "RET", "LABEL"] {
        reg.register(name, control);
    }
}

fn control(name: &str, args: &[Operand]) -> Result<Box<dyn Instruction>, Error> {
    let flow = match (name, args) {
        ("JMP", &[Operand::Target(pc)]) => Flow::Jump(pc),
        ("CALL", &[Operand::Target(pc)]) => Flow::Call(pc),
        ("RET", []) => Flow::Return,
        ("LABEL", []) => Flow::Next,
        _ => return Err(arity(name, "um destino válido ou RET()")),
    };
    Ok(Box::new(Branch(flow)))
}

struct Branch(Flow);

impl Instruction for Branch {
    fn execute(&mut self, ctx: &mut Context<'_>, power: bool) -> Result<bool, Error> {
        if power {
            ctx.flow = self.0;
        }
        Ok(power)
    }
}
