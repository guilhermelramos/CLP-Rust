use super::{Error, Result, Simulation, Variable};
use clp_core::Value;

pub(super) enum Expr {
    Atom(Term),
    Test(Term, Comparison, Term),
    Both(Box<Expr>, Box<Expr>),
    Either(Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
}

pub(super) enum Term {
    Literal(Value),
    Var(String, Variable),
}
impl Term {
    fn value(&self, s: &Simulation) -> Result<Value> {
        match self {
            Self::Literal(v) => Ok(*v),
            Self::Var(_, id) => s.observe(id),
        }
    }
    fn describe(&self, s: &Simulation, output: &mut Vec<String>) -> Result<()> {
        if let Self::Var(name, _) = self {
            let item = format!("{name}={}", self.value(s)?);
            if !output.contains(&item) {
                output.push(item);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub(super) enum Comparison {
    Eq,
    Ne,
    Gt,
    Ge,
    Lt,
    Le,
}
impl Comparison {
    fn apply(self, a: Value, b: Value) -> Result<bool> {
        use Comparison::*;
        let order = match (a, b) {
            (Value::Bool(x), Value::Bool(y)) if matches!(self, Eq | Ne) => x.cmp(&y),
            (Value::Bool(_), _) | (_, Value::Bool(_)) => {
                return Err(Error::Invalid(
                    "A comparação de BOOL exige outro BOOL e == ou !=".into(),
                ));
            }
            (Value::Time(x), Value::Time(y)) => x.cmp(&y),
            _ => a
                .as_number()
                .partial_cmp(&b.as_number())
                .ok_or_else(|| Error::Invalid("Número inválido na comparação".into()))?,
        };
        Ok(match self {
            Eq => order.is_eq(),
            Ne => order.is_ne(),
            Gt => order.is_gt(),
            Ge => order.is_ge(),
            Lt => order.is_lt(),
            Le => order.is_le(),
        })
    }
}

impl Expr {
    pub fn parse(text: &str, s: &Simulation) -> Result<Self> {
        let mut tokens = Vec::new();
        let mut rest = text.trim();
        const OPS: [&str; 11] = ["&&", "||", "==", "!=", ">=", "<=", ">", "<", "!", "(", ")"];
        while !rest.is_empty() {
            let size = if let Some(op) = OPS.iter().find(|op| rest.starts_with(**op)) {
                op.len()
            } else {
                rest.find(|c: char| c.is_whitespace() || "!<>=()&|".contains(c))
                    .unwrap_or(rest.len())
            };
            if size == 0 || tokens.len() > 256 {
                return Err(Error::Invalid(format!(
                    "Expressão inválida ou longa demais: {text}"
                )));
            }
            tokens.push(&rest[..size]);
            rest = rest[size..].trim_start();
        }
        let mut parser = Parser {
            tokens: &tokens,
            sim: s,
        };
        let expr = parser.or()?;
        if !parser.tokens.is_empty() {
            return Err(Error::Invalid(format!("Final inválido em '{text}'")));
        }
        expr.eval(s)?;
        Ok(expr)
    }

    pub fn eval(&self, s: &Simulation) -> Result<bool> {
        Ok(match self {
            Self::Atom(term) => term.value(s)?.as_bool()?,
            Self::Both(a, b) => a.eval(s)? & b.eval(s)?,
            Self::Either(a, b) => a.eval(s)? | b.eval(s)?,
            Self::Not(x) => !x.eval(s)?,
            Self::Test(a, op, b) => op.apply(a.value(s)?, b.value(s)?)?,
        })
    }

    pub fn describe(&self, s: &Simulation, output: &mut Vec<String>) -> Result<()> {
        match self {
            Self::Atom(term) => term.describe(s, output)?,
            Self::Test(a, _, b) => {
                a.describe(s, output)?;
                b.describe(s, output)?;
            }
            Self::Both(a, b) | Self::Either(a, b) => {
                a.describe(s, output)?;
                b.describe(s, output)?;
            }
            Self::Not(x) => x.describe(s, output)?,
        }
        Ok(())
    }
}

struct Parser<'a> {
    tokens: &'a [&'a str],
    sim: &'a Simulation,
}
impl Parser<'_> {
    fn take(&mut self, token: &str) -> bool {
        if self.tokens.first() == Some(&token) {
            self.tokens = &self.tokens[1..];
            true
        } else {
            false
        }
    }
    fn or(&mut self) -> Result<Expr> {
        let mut expr = self.and()?;
        while self.take("||") {
            expr = Expr::Either(Box::new(expr), Box::new(self.and()?));
        }
        Ok(expr)
    }
    fn and(&mut self) -> Result<Expr> {
        let mut expr = self.factor()?;
        while self.take("&&") {
            expr = Expr::Both(Box::new(expr), Box::new(self.factor()?));
        }
        Ok(expr)
    }
    fn factor(&mut self) -> Result<Expr> {
        if self.take("!") {
            return Ok(Expr::Not(Box::new(self.factor()?)));
        }
        if self.take("(") {
            let expr = self.or()?;
            if !self.take(")") {
                return Err(Error::Invalid("Falta ')' na asserção".into()));
            }
            return Ok(expr);
        }
        let lhs = self.term()?;
        for (token, op) in [
            ("==", Comparison::Eq),
            ("!=", Comparison::Ne),
            (">", Comparison::Gt),
            (">=", Comparison::Ge),
            ("<", Comparison::Lt),
            ("<=", Comparison::Le),
        ] {
            if self.take(token) {
                return Ok(Expr::Test(lhs, op, self.term()?));
            }
        }
        Ok(Expr::Atom(lhs))
    }
    fn term(&mut self) -> Result<Term> {
        let Some((&token, rest)) = self.tokens.split_first() else {
            return Err(Error::Invalid("Operando ausente na asserção".into()));
        };
        self.tokens = rest;
        if let Some(v) =
            clp_ladder::literal(token).or_else(|| token.parse::<i32>().ok().map(Value::DInt))
        {
            return Ok(Term::Literal(v));
        }
        Ok(Term::Var(token.into(), self.sim.variable(token)?))
    }
}
