//! Read-only standalone expression parsing and evaluation.
//!
//! This reuses the Structured Text lexer, parser and [`Expr`] AST so the
//! observation panel, conditional breakpoints and other read-only consumers
//! do not grow a second expression language. References are resolved through
//! a callback and evaluation never touches PLC memory or runtime state.

use crate::ast::{BinOp, Expr, LitKind, Span, UnOp};
use crate::{Diagnostic, lexer, parser};
use clp_core::{DataType, Value};
use std::cmp::Ordering;
use std::fmt;

/// A parsed standalone ST expression ready for read-only evaluation.
#[derive(Debug, Clone)]
pub struct ParsedExpression {
    expr: Expr,
}

impl ParsedExpression {
    /// Evaluates the expression, resolving every reference through `resolve`.
    ///
    /// The callback receives the reference text as written, including array
    /// indices and dotted fields (`MW0`, `Contador`, `Array[Idx]`,
    /// `Motor1.Run`, `U1.T1.ET`), and returns its current value. Evaluation is
    /// read-only: it only computes a [`Value`] and never writes memory or
    /// changes the PLC state.
    ///
    /// Semantics match the ST runtime: numeric promotion `INT` -> `DINT` ->
    /// `REAL`, bitwise `AND`/`OR`/`XOR`/`NOT` on `INT`/`DINT`, `TIME` only in
    /// comparisons, division/MOD by zero and integer/REAL overflow as errors.
    /// Like the compiled ST, operands and function arguments are evaluated
    /// eagerly (no short-circuit).
    pub fn eval<E: fmt::Display>(
        &self,
        mut resolve: impl FnMut(&str) -> Result<Value, E>,
    ) -> Result<Value, Diagnostic> {
        eval_expr(&self.expr, &mut resolve)
    }
}

/// Parses a single standalone ST expression.
///
/// Whitespace and ST comments are accepted, but the whole input must be one
/// expression (a trailing semicolon or statement is an error). Syntax
/// positions in the returned [`Diagnostic`] are 1-based line and column.
pub fn parse_expression(src: &str) -> Result<ParsedExpression, Diagnostic> {
    let tokens = lexer::lex(src)?;
    let expr = parser::parse_expression(src, &tokens)?;
    Ok(ParsedExpression { expr })
}

type PResult<T> = Result<T, Diagnostic>;

fn diag(span: Span, msg: impl Into<String>) -> Diagnostic {
    Diagnostic {
        line: span.line,
        col: span.col,
        msg: msg.into(),
    }
}

fn type_name(ty: DataType) -> &'static str {
    match ty {
        DataType::Bool => "BOOL",
        DataType::Int => "INT",
        DataType::DInt => "DINT",
        DataType::Real => "REAL",
        DataType::Time => "TIME",
    }
}

fn numeric_kind(ty: DataType) -> bool {
    matches!(ty, DataType::Int | DataType::DInt | DataType::Real)
}

fn common_numeric(a: DataType, b: DataType) -> DataType {
    if a == DataType::Real || b == DataType::Real {
        DataType::Real
    } else if a == DataType::DInt || b == DataType::DInt {
        DataType::DInt
    } else {
        DataType::Int
    }
}

fn eval_expr<R, E>(expr: &Expr, resolve: &mut R) -> PResult<Value>
where
    R: FnMut(&str) -> Result<Value, E>,
    E: fmt::Display,
{
    match expr {
        Expr::Bool(value, _) => Ok(Value::Bool(*value)),
        Expr::Int {
            value,
            explicit,
            span,
        } => eval_int(*value, *explicit, *span),
        Expr::Real(value, _) => Ok(Value::Real(*value)),
        Expr::Time(value, _) => Ok(Value::Time(*value)),
        Expr::Ref(token, span) => {
            let value = resolve(token).map_err(|error| diag(*span, error.to_string()))?;
            check_value(value, *span)
        }
        Expr::Unary { op, expr, span } => {
            let value = eval_expr(expr, resolve)?;
            eval_unary(*op, value, *span)
        }
        Expr::Binary { op, lhs, rhs, span } => {
            let left = eval_expr(lhs, resolve)?;
            let right = eval_expr(rhs, resolve)?;
            eval_binary(*op, left, right, *span)
        }
        Expr::Call { name, args, span } => eval_call(name, args, *span, resolve),
    }
}

fn eval_int(value: i64, explicit: Option<LitKind>, span: Span) -> PResult<Value> {
    match explicit {
        Some(LitKind::Int) => i16::try_from(value)
            .map(Value::Int)
            .map_err(|_| diag(span, format!("Literal INT#{value} fora da faixa de INT."))),
        Some(LitKind::DInt) => i32::try_from(value)
            .map(Value::DInt)
            .map_err(|_| diag(span, format!("Literal DINT#{value} fora da faixa de DINT."))),
        None => {
            if let Ok(small) = i16::try_from(value) {
                Ok(Value::Int(small))
            } else if let Ok(wide) = i32::try_from(value) {
                Ok(Value::DInt(wide))
            } else {
                Err(diag(
                    span,
                    format!("Literal inteiro {value} fora da faixa de DINT."),
                ))
            }
        }
    }
}

fn check_value(value: Value, span: Span) -> PResult<Value> {
    if matches!(value, Value::Real(v) if !v.is_finite()) {
        return Err(diag(span, "REAL inválido: valor não finito."));
    }
    Ok(value)
}

fn convert_numeric(value: Value, target: DataType, span: Span) -> PResult<Value> {
    if value.kind() == target {
        return Ok(value);
    }
    match (value, target) {
        (Value::Int(v), DataType::DInt) => Ok(Value::DInt(i32::from(v))),
        (Value::Int(v), DataType::Real) => Ok(Value::Real(f32::from(v))),
        (Value::DInt(v), DataType::Real) => Ok(Value::Real(v as f32)),
        (other, _) => Err(diag(
            span,
            format!(
                "Tipo incompatível: esperado {}, encontrado {}.",
                type_name(target),
                type_name(other.kind())
            ),
        )),
    }
}

fn integer_operand(value: Value, span: Span) -> PResult<i64> {
    match value {
        Value::Int(v) => Ok(i64::from(v)),
        Value::DInt(v) => Ok(i64::from(v)),
        other => Err(diag(
            span,
            format!(
                "Esperado INT ou DINT, encontrado {}.",
                type_name(other.kind())
            ),
        )),
    }
}

fn integer_value(op: &str, value: i64, target: DataType, span: Span) -> PResult<Value> {
    let (min, max, kind) = match target {
        DataType::Int => (i64::from(i16::MIN), i64::from(i16::MAX), "INT"),
        DataType::DInt => (i64::from(i32::MIN), i64::from(i32::MAX), "DINT"),
        _ => return Err(diag(span, "Tipo inteiro inválido em operação aritmética.")),
    };
    if !(min..=max).contains(&value) {
        return Err(diag(
            span,
            format!("Estouro aritmético em {op} (resultado fora da faixa de {kind})"),
        ));
    }
    Ok(match target {
        DataType::Int => Value::Int(value as i16),
        _ => Value::DInt(value as i32),
    })
}

fn eval_unary(op: UnOp, value: Value, span: Span) -> PResult<Value> {
    match op {
        UnOp::Pos => {
            let ty = value.kind();
            if numeric_kind(ty) {
                Ok(value)
            } else {
                Err(diag(
                    span,
                    format!("Operador '+' não se aplica a {}.", type_name(ty)),
                ))
            }
        }
        UnOp::Neg => match value {
            Value::Int(v) => integer_value("NEG", -i64::from(v), DataType::Int, span),
            Value::DInt(v) => integer_value("NEG", -i64::from(v), DataType::DInt, span),
            Value::Real(v) => Ok(Value::Real(-v)),
            other => Err(diag(
                span,
                format!("Operador '-' não se aplica a {}.", type_name(other.kind())),
            )),
        },
        UnOp::Not => match value {
            Value::Bool(v) => Ok(Value::Bool(!v)),
            Value::Int(v) => integer_value("NOT", !i64::from(v), DataType::Int, span),
            Value::DInt(v) => integer_value("NOT", !i64::from(v), DataType::DInt, span),
            other => Err(diag(
                span,
                format!(
                    "Operador 'NOT' não se aplica a {}.",
                    type_name(other.kind())
                ),
            )),
        },
    }
}

fn value_order(left: Value, right: Value, span: Span) -> PResult<Ordering> {
    match (left, right) {
        (Value::Bool(a), Value::Bool(b)) => Ok(a.cmp(&b)),
        (Value::Int(a), Value::Int(b)) => Ok(a.cmp(&b)),
        (Value::DInt(a), Value::DInt(b)) => Ok(a.cmp(&b)),
        (Value::Time(a), Value::Time(b)) => Ok(a.cmp(&b)),
        (Value::Real(a), Value::Real(b)) => a
            .partial_cmp(&b)
            .ok_or_else(|| diag(span, "REAL inválido.")),
        (a, b) => Err(diag(
            span,
            format!(
                "Comparação entre tipos incompatíveis: {} e {}.",
                type_name(a.kind()),
                type_name(b.kind())
            ),
        )),
    }
}

fn eval_binary(op: BinOp, left: Value, right: Value, span: Span) -> PResult<Value> {
    let lt = left.kind();
    let rt = right.kind();
    match op {
        BinOp::And | BinOp::Or | BinOp::Xor => {
            if lt == DataType::Bool && rt == DataType::Bool {
                let (Value::Bool(a), Value::Bool(b)) = (left, right) else {
                    return Err(diag(span, "Operação booleana inválida."));
                };
                return Ok(Value::Bool(match op {
                    BinOp::And => a && b,
                    BinOp::Or => a || b,
                    _ => a ^ b,
                }));
            }
            if matches!(lt, DataType::Int | DataType::DInt)
                && matches!(rt, DataType::Int | DataType::DInt)
            {
                let target = common_numeric(lt, rt);
                let a = integer_operand(convert_numeric(left, target, span)?, span)?;
                let b = integer_operand(convert_numeric(right, target, span)?, span)?;
                let (name, result) = match op {
                    BinOp::And => ("AND", a & b),
                    BinOp::Or => ("OR", a | b),
                    _ => ("XOR", a ^ b),
                };
                return integer_value(name, result, target, span);
            }
            Err(diag(
                span,
                format!(
                    "Operador '{}' exige dois BOOL ou dois INT/DINT (encontrado {} e {}).",
                    op.symbol(),
                    type_name(lt),
                    type_name(rt)
                ),
            ))
        }
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            if !matches!(op, BinOp::Eq | BinOp::Ne)
                && (lt == DataType::Bool || rt == DataType::Bool)
            {
                return Err(diag(span, "BOOL admite somente '=' e '<>'."));
            }
            if lt != rt && !(numeric_kind(lt) && numeric_kind(rt)) {
                return Err(diag(
                    span,
                    format!(
                        "Comparação '{}' entre tipos incompatíveis: {} e {}.",
                        op.symbol(),
                        type_name(lt),
                        type_name(rt)
                    ),
                ));
            }
            let (left, right) = if lt != rt {
                let target = common_numeric(lt, rt);
                (
                    convert_numeric(left, target, span)?,
                    convert_numeric(right, target, span)?,
                )
            } else {
                (left, right)
            };
            let order = value_order(left, right, span)?;
            let result = match op {
                BinOp::Eq => order.is_eq(),
                BinOp::Ne => order.is_ne(),
                BinOp::Lt => order.is_lt(),
                BinOp::Le => order.is_le(),
                BinOp::Gt => order.is_gt(),
                BinOp::Ge => order.is_ge(),
                _ => return Err(diag(span, "Comparação inválida.")),
            };
            Ok(Value::Bool(result))
        }
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => {
            if !(numeric_kind(lt) && numeric_kind(rt)) {
                return Err(diag(
                    span,
                    format!(
                        "Operador '{}' não se aplica a {} e {}.",
                        op.symbol(),
                        type_name(lt),
                        type_name(rt)
                    ),
                ));
            }
            let target = common_numeric(lt, rt);
            let left = convert_numeric(left, target, span)?;
            let right = convert_numeric(right, target, span)?;
            let name = match op {
                BinOp::Add => "ADD",
                BinOp::Sub => "SUB",
                BinOp::Mul => "MUL",
                _ => "DIV",
            };
            if target == DataType::Real {
                let (Value::Real(a), Value::Real(b)) = (left, right) else {
                    return Err(diag(span, "Operação REAL inválida."));
                };
                if op == BinOp::Div && b == 0.0 {
                    return Err(diag(
                        span,
                        format!("Divisão por zero em {name} (divisor igual a zero)"),
                    ));
                }
                let result = match op {
                    BinOp::Add => a + b,
                    BinOp::Sub => a - b,
                    BinOp::Mul => a * b,
                    _ => a / b,
                };
                if !result.is_finite() {
                    return Err(diag(
                        span,
                        format!("Estouro aritmético em {name} (resultado fora da faixa de REAL)"),
                    ));
                }
                return Ok(Value::Real(result));
            }
            let a = integer_operand(left, span)?;
            let b = integer_operand(right, span)?;
            if op == BinOp::Div && b == 0 {
                return Err(diag(
                    span,
                    format!("Divisão por zero em {name} (divisor igual a zero)"),
                ));
            }
            let result = match op {
                BinOp::Add => a + b,
                BinOp::Sub => a - b,
                BinOp::Mul => a * b,
                _ => a / b,
            };
            integer_value(name, result, target, span)
        }
        BinOp::Mod => {
            if !matches!(lt, DataType::Int | DataType::DInt)
                || !matches!(rt, DataType::Int | DataType::DInt)
            {
                return Err(diag(
                    span,
                    format!(
                        "Operador 'MOD' exige operandos INT ou DINT (encontrado {} e {}).",
                        type_name(lt),
                        type_name(rt)
                    ),
                ));
            }
            let target = common_numeric(lt, rt);
            let a = integer_operand(convert_numeric(left, target, span)?, span)?;
            let b = integer_operand(convert_numeric(right, target, span)?, span)?;
            if b == 0 {
                return Err(diag(span, "Divisão por zero em MOD (divisor igual a zero)"));
            }
            integer_value("MOD", a % b, target, span)
        }
    }
}

fn eval_call<R, E>(name: &str, args: &[Expr], span: Span, resolve: &mut R) -> PResult<Value>
where
    R: FnMut(&str) -> Result<Value, E>,
    E: fmt::Display,
{
    let upper = name.to_ascii_uppercase();
    match upper.as_str() {
        "MIN" | "MAX" => {
            if !(2..=8).contains(&args.len()) {
                return Err(diag(span, format!("{upper} espera de 2 a 8 valores.")));
            }
            let mut values = Vec::with_capacity(args.len());
            let mut target = DataType::Int;
            for (index, arg) in args.iter().enumerate() {
                let value = eval_expr(arg, resolve)?;
                let ty = value.kind();
                if !numeric_kind(ty) {
                    return Err(diag(
                        arg.span(),
                        format!(
                            "{upper} espera valores INT, DINT ou REAL, encontrado {}.",
                            type_name(ty)
                        ),
                    ));
                }
                target = if index == 0 {
                    ty
                } else {
                    common_numeric(target, ty)
                };
                values.push(value);
            }
            let mut converted = Vec::with_capacity(values.len());
            for (value, arg) in values.into_iter().zip(args) {
                converted.push(convert_numeric(value, target, arg.span())?);
            }
            let mut iter = converted.into_iter();
            let Some(mut best) = iter.next() else {
                return Err(diag(span, format!("{upper} espera de 2 a 8 valores.")));
            };
            for value in iter {
                let order = value_order(value, best, span)?;
                let replace = if upper == "MIN" {
                    order == Ordering::Less
                } else {
                    order == Ordering::Greater
                };
                if replace {
                    best = value;
                }
            }
            Ok(best)
        }
        "LIMIT" => {
            if args.len() != 3 {
                return Err(diag(
                    span,
                    "LIMIT espera 3 argumentos: mínimo, valor e máximo.",
                ));
            }
            let mut values = Vec::with_capacity(3);
            let mut target = DataType::Int;
            for (index, arg) in args.iter().enumerate() {
                let value = eval_expr(arg, resolve)?;
                let ty = value.kind();
                if !numeric_kind(ty) {
                    return Err(diag(
                        arg.span(),
                        format!(
                            "LIMIT espera valores INT, DINT ou REAL, encontrado {}.",
                            type_name(ty)
                        ),
                    ));
                }
                target = if index == 0 {
                    ty
                } else {
                    common_numeric(target, ty)
                };
                values.push(value);
            }
            let low = convert_numeric(values[0], target, args[0].span())?;
            let input = convert_numeric(values[1], target, args[1].span())?;
            let high = convert_numeric(values[2], target, args[2].span())?;
            if value_order(low, high, span)? == Ordering::Greater {
                return Ok(input);
            }
            if value_order(input, low, span)? == Ordering::Less {
                Ok(low)
            } else if value_order(input, high, span)? == Ordering::Greater {
                Ok(high)
            } else {
                Ok(input)
            }
        }
        "SEL" => {
            if args.len() != 3 {
                return Err(diag(
                    span,
                    "SEL espera 3 argumentos: seletor BOOL, valor para falso e valor para verdadeiro.",
                ));
            }
            let gate = eval_expr(&args[0], resolve)?;
            let gate_ty = gate.kind();
            let Value::Bool(gate) = gate else {
                return Err(diag(
                    args[0].span(),
                    format!(
                        "Tipo incompatível: esperado BOOL, encontrado {}.",
                        type_name(gate_ty)
                    ),
                ));
            };
            let no = eval_expr(&args[1], resolve)?;
            let yes = eval_expr(&args[2], resolve)?;
            let no_ty = no.kind();
            let yes_ty = yes.kind();
            let (no, yes) = if no_ty == yes_ty {
                (no, yes)
            } else if numeric_kind(no_ty) && numeric_kind(yes_ty) {
                let target = common_numeric(no_ty, yes_ty);
                (
                    convert_numeric(no, target, args[1].span())?,
                    convert_numeric(yes, target, args[2].span())?,
                )
            } else {
                return Err(diag(
                    args[2].span(),
                    format!(
                        "Tipo incompatível: esperado {}, encontrado {}.",
                        type_name(no_ty),
                        type_name(yes_ty)
                    ),
                ));
            };
            Ok(if gate { yes } else { no })
        }
        "MUX" => {
            if !(3..=9).contains(&args.len()) {
                return Err(diag(span, "MUX espera seletor e de 2 a 8 valores."));
            }
            let selector = eval_expr(&args[0], resolve)?;
            let index = match selector {
                Value::Int(v) => i64::from(v),
                Value::DInt(v) => i64::from(v),
                other => {
                    return Err(diag(
                        args[0].span(),
                        format!(
                            "Seletor de MUX precisa ser INT ou DINT, encontrado {}.",
                            type_name(other.kind())
                        ),
                    ));
                }
            };
            let mut values = Vec::with_capacity(args.len() - 1);
            let mut target = DataType::Bool;
            for (offset, arg) in args[1..].iter().enumerate() {
                let value = eval_expr(arg, resolve)?;
                let ty = value.kind();
                if offset == 0 {
                    if ty == DataType::Bool {
                        target = DataType::Bool;
                    } else if numeric_kind(ty) {
                        target = ty;
                    } else {
                        return Err(diag(
                            arg.span(),
                            format!(
                                "MUX espera valores BOOL, INT, DINT ou REAL, encontrado {}.",
                                type_name(ty)
                            ),
                        ));
                    }
                } else if target == DataType::Bool {
                    if ty != DataType::Bool {
                        return Err(diag(
                            arg.span(),
                            format!(
                                "Tipo incompatível: esperado BOOL, encontrado {}.",
                                type_name(ty)
                            ),
                        ));
                    }
                } else if !numeric_kind(ty) {
                    return Err(diag(
                        arg.span(),
                        format!(
                            "Tipo incompatível: esperado {}, encontrado {}.",
                            type_name(target),
                            type_name(ty)
                        ),
                    ));
                } else {
                    target = common_numeric(target, ty);
                }
                values.push(value);
            }
            let mut converted = Vec::with_capacity(values.len());
            for (value, arg) in values.into_iter().zip(&args[1..]) {
                if target == DataType::Bool {
                    converted.push(value);
                } else {
                    converted.push(convert_numeric(value, target, arg.span())?);
                }
            }
            let last = converted.len().saturating_sub(1);
            match usize::try_from(index).ok().filter(|&slot| slot < last) {
                Some(slot) => Ok(converted[slot]),
                None => Ok(converted[last]),
            }
        }
        _ => Err(diag(
            span,
            format!(
                "Função '{name}' não é suportada em expressão; use MIN, MAX, LIMIT, SEL ou MUX."
            ),
        )),
    }
}
