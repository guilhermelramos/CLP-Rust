use super::{Error, Result, Simulation, Variable};
use clp_core::Value;

pub(super) enum Expr {
    Atom(Term),
    Test(Term, Comparison, Term),
    Both(Box<Expr>, Box<Expr>),
    Either(Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
}

#[derive(Clone, Copy)]
pub(super) enum AlarmField {
    Active,
    Unacknowledged,
    Pending,
    History,
}

impl AlarmField {
    fn parse(text: &str) -> Result<Self> {
        Ok(match text {
            "active" => Self::Active,
            "unacknowledged" => Self::Unacknowledged,
            "pending" => Self::Pending,
            "history" => Self::History,
            other => {
                return Err(Error::Invalid(format!(
                    "Campo de alarme desconhecido: '{other}' (use active, unacknowledged, pending ou history)"
                )));
            }
        })
    }
}

pub(super) enum AlarmQuery {
    All(AlarmField),
    Named(String, AlarmField),
}

impl AlarmQuery {
    fn value(&self, sim: &Simulation) -> Result<Value> {
        match self {
            Self::All(field) => {
                let counts = sim.alarm_counts();
                let count = match field {
                    AlarmField::Active => counts.active,
                    AlarmField::Unacknowledged => counts.unacknowledged,
                    AlarmField::Pending => counts.pending,
                    AlarmField::History => counts.history,
                };
                Ok(Value::DInt(i32::try_from(count).unwrap_or(i32::MAX)))
            }
            Self::Named(name, field) => {
                let state = sim.alarm_state(name)?;
                match field {
                    AlarmField::Active => Ok(Value::Bool(state.active)),
                    AlarmField::Unacknowledged => Ok(Value::Bool(state.unacknowledged)),
                    AlarmField::Pending => Ok(Value::Bool(state.pending())),
                    AlarmField::History => Ok(Value::DInt(
                        i32::try_from(state.history).unwrap_or(i32::MAX),
                    )),
                }
            }
        }
    }
}

pub(super) enum Term {
    Literal(Value),
    Var(String, Variable),
    Alarm(String, AlarmQuery),
}
impl Term {
    fn value(&self, s: &Simulation) -> Result<Value> {
        match self {
            Self::Literal(v) => Ok(*v),
            Self::Var(_, id) => s.observe(id),
            Self::Alarm(_, query) => query.value(s),
        }
    }
    fn describe(&self, s: &Simulation, output: &mut Vec<String>) -> Result<()> {
        match self {
            Self::Var(name, _) | Self::Alarm(name, _) => {
                let item = format!("{name}={}", self.value(s)?);
                if !output.contains(&item) {
                    output.push(item);
                }
            }
            Self::Literal(_) => {}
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

const EXPRESSION_OPS: [&str; 11] = ["&&", "||", "==", "!=", ">=", "<=", ">", "<", "!", "(", ")"];

fn is_expression_delimiter(ch: char) -> bool {
    ch.is_whitespace() || "!<>=()&|".contains(ch)
}

fn scan_operand(rest: &str) -> Result<usize> {
    let mut quote = false;
    let mut escaped = false;
    for (offset, ch) in rest.char_indices() {
        if quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                quote = false;
            }
            continue;
        }
        if ch == '"' {
            quote = true;
            continue;
        }
        if is_expression_delimiter(ch) {
            return Ok(offset);
        }
    }
    if quote {
        return Err(Error::Invalid(format!(
            "Aspas sem fechar na expressão: {rest}"
        )));
    }
    Ok(rest.len())
}

fn tokenize(text: &str) -> Result<Vec<&str>> {
    let mut tokens = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        if tokens.len() > 256 {
            return Err(Error::Invalid(format!(
                "Expressão inválida ou longa demais: {text}"
            )));
        }
        if let Some(op) = EXPRESSION_OPS.iter().find(|op| rest.starts_with(**op)) {
            tokens.push(&rest[..op.len()]);
            rest = rest[op.len()..].trim_start();
            continue;
        }
        let end = scan_operand(rest)?;
        if end == 0 {
            return Err(Error::Invalid(format!(
                "Expressão inválida ou longa demais: {text}"
            )));
        }
        tokens.push(&rest[..end]);
        rest = rest[end..].trim_start();
    }
    Ok(tokens)
}

pub(crate) fn is_alarm_probe_token(token: &str) -> bool {
    token.starts_with("alarms.") || token.starts_with("alarm[")
}

/// Rewrites each operand of an expression while keeping operators, whitespace
/// and quoted alarm names intact.
pub(crate) fn rewrite_operands(
    source: &str,
    mut rewrite: impl FnMut(&str) -> Result<String>,
) -> Result<String> {
    let mut output = String::with_capacity(source.len());
    let mut start = 0;
    let mut quote = false;
    let mut escaped = false;
    for (offset, ch) in source.char_indices() {
        if quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                quote = false;
            }
            continue;
        }
        if ch == '"' {
            quote = true;
            continue;
        }
        if is_expression_delimiter(ch) {
            if offset > start {
                output.push_str(&rewrite(&source[start..offset])?);
            }
            output.push(ch);
            start = offset + ch.len_utf8();
        }
    }
    if quote {
        return Err(Error::Invalid(format!(
            "Aspas sem fechar na expressão: {source}"
        )));
    }
    if start < source.len() {
        output.push_str(&rewrite(&source[start..])?);
    }
    Ok(output)
}

fn parse_alarm_term(token: &str, sim: &Simulation) -> Result<Option<Term>> {
    if let Some(rest) = token.strip_prefix("alarms.") {
        let field = AlarmField::parse(rest)?;
        return Ok(Some(Term::Alarm(token.to_owned(), AlarmQuery::All(field))));
    }
    let Some(rest) = token.strip_prefix("alarm[") else {
        return Ok(None);
    };
    let Some(after_quote) = rest.strip_prefix('"') else {
        return Err(Error::Invalid(format!(
            "Alarme na expressão precisa de aspas: '{token}'"
        )));
    };
    let mut name = String::new();
    let mut closed = None;
    let mut escaped = false;
    for (offset, ch) in after_quote.char_indices() {
        if escaped {
            name.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' => escaped = true,
            '"' => {
                closed = Some(offset + ch.len_utf8());
                break;
            }
            _ => name.push(ch),
        }
    }
    let end = closed
        .ok_or_else(|| Error::Invalid(format!("Faltam aspas no alarme da expressão: '{token}'")))?;
    let tail = &after_quote[end..];
    let Some(field_text) = tail.strip_prefix("].") else {
        return Err(Error::Invalid(format!(
            "Expressão de alarme inválida: '{token}' (use alarm[\"Nome\"].active)"
        )));
    };
    let field = AlarmField::parse(field_text)?;
    sim.alarm_state(&name)?;
    Ok(Some(Term::Alarm(
        token.to_owned(),
        AlarmQuery::Named(name, field),
    )))
}

impl Expr {
    pub fn parse(text: &str, s: &Simulation) -> Result<Self> {
        let tokens = tokenize(text)?;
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
        if let Some(term) = parse_alarm_term(token, self.sim)? {
            return Ok(term);
        }
        if let Some(v) =
            clp_ladder::literal(token).or_else(|| token.parse::<i32>().ok().map(Value::DInt))
        {
            return Ok(Term::Literal(v));
        }
        Ok(Term::Var(token.into(), self.sim.variable(token)?))
    }
}
