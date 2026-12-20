//! Recursive descent parser for the Structured Text subset.

use crate::Diagnostic;
use crate::ast::*;
use crate::lexer::{Token, TokenKind};

pub(crate) fn parse(src: &str, all_tokens: &[Token]) -> Result<Ast, Diagnostic> {
    let tokens: Vec<Token> = all_tokens
        .iter()
        .copied()
        .filter(|token| token.kind != TokenKind::Comment)
        .collect();
    let (line, col) = end_position(src);
    let mut parser = Parser {
        src,
        tokens: &tokens,
        pos: 0,
        eof: Span::new(line, col),
    };
    parser.program()
}

/// Parse a single standalone expression (used by read-only observation
/// evaluation). Comments and surrounding whitespace are accepted, but any
/// token after the expression is an error.
pub(crate) fn parse_expression(src: &str, all_tokens: &[Token]) -> Result<Expr, Diagnostic> {
    let tokens: Vec<Token> = all_tokens
        .iter()
        .copied()
        .filter(|token| token.kind != TokenKind::Comment)
        .collect();
    let (line, col) = end_position(src);
    let mut parser = Parser {
        src,
        tokens: &tokens,
        pos: 0,
        eof: Span::new(line, col),
    };
    let expression = parser.expression()?;
    if let Some(token) = parser.token() {
        let span = parser.span(token);
        return Err(parser.diag(
            span,
            format!("Esperado fim da expressão, encontrado {}.", parser.found()),
        ));
    }
    Ok(expression)
}

fn end_position(src: &str) -> (u32, u32) {
    let mut line = 1u32;
    let mut col = 1u32;
    for c in src.chars() {
        if c == '\n' {
            line = line.saturating_add(1);
            col = 1;
        } else {
            col = col.saturating_add(1);
        }
    }
    (line, col)
}

type PResult<T> = Result<T, Diagnostic>;

struct Parser<'a> {
    src: &'a str,
    tokens: &'a [Token],
    pos: usize,
    eof: Span,
}

impl<'a> Parser<'a> {
    fn token(&self) -> Option<Token> {
        self.tokens.get(self.pos).copied()
    }

    fn text(&self, token: Token) -> &'a str {
        self.src.get(token.start..token.end).unwrap_or("")
    }

    fn span(&self, token: Token) -> Span {
        Span::new(token.line, token.col)
    }

    fn here(&self) -> Span {
        self.token()
            .map(|token| self.span(token))
            .unwrap_or(self.eof)
    }

    fn bump(&mut self) -> Option<(Token, &'a str)> {
        let token = self.token()?;
        self.pos += 1;
        Some((token, self.text(token)))
    }

    fn diag(&self, span: Span, msg: impl Into<String>) -> Diagnostic {
        Diagnostic {
            line: span.line,
            col: span.col,
            msg: msg.into(),
        }
    }

    fn found(&self) -> String {
        match self.token() {
            Some(token) => format!("'{}'", self.text(token)),
            None => "fim do programa".to_string(),
        }
    }

    fn is_word_kind(token: Token) -> bool {
        matches!(
            token.kind,
            TokenKind::Keyword | TokenKind::Type | TokenKind::Boolean | TokenKind::Identifier
        )
    }

    fn word_is(&self, expected: &str) -> bool {
        match self.token() {
            Some(token) if Self::is_word_kind(token) => {
                self.text(token).eq_ignore_ascii_case(expected)
            }
            _ => false,
        }
    }

    fn eat_word(&mut self, expected: &str) -> bool {
        if self.word_is(expected) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect_word(&mut self, expected: &str) -> PResult<Token> {
        if self.word_is(expected)
            && let Some(token) = self.token()
        {
            self.pos += 1;
            return Ok(token);
        }
        Err(self.diag(
            self.here(),
            format!("Esperado '{expected}', encontrado {}.", self.found()),
        ))
    }

    fn punct_is(&self, expected: &str) -> bool {
        match self.token() {
            Some(token) if token.kind == TokenKind::Punctuation => self.text(token) == expected,
            _ => false,
        }
    }

    fn eat_punct(&mut self, expected: &str) -> bool {
        if self.punct_is(expected) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect_punct(&mut self, expected: &str) -> PResult<Token> {
        if self.punct_is(expected)
            && let Some(token) = self.token()
        {
            self.pos += 1;
            return Ok(token);
        }
        Err(self.diag(
            self.here(),
            format!("Esperado '{expected}', encontrado {}.", self.found()),
        ))
    }

    fn program(&mut self) -> PResult<Ast> {
        let mut decls = Vec::new();
        let mut stmts = Vec::new();
        loop {
            if self.word_is("VAR")
                || self.word_is("VAR_INPUT")
                || self.word_is("VAR_OUTPUT")
                || self.word_is("VAR_IN_OUT")
                || self.word_is("VAR_TEMP")
            {
                self.var_block(&mut decls)?;
            } else {
                break;
            }
        }
        while let Some(token) = self.token() {
            if token.kind == TokenKind::Punctuation && self.text(token) == ";" {
                self.pos += 1;
                continue;
            }
            if let Some(stmt) = self.statement()? {
                stmts.push(stmt);
            }
        }
        Ok(Ast { decls, stmts })
    }

    fn var_block(&mut self, decls: &mut Vec<Decl>) -> PResult<()> {
        let (start_token, keyword) = self
            .bump()
            .ok_or_else(|| self.diag(self.eof, "Esperado bloco VAR."))?;
        let start = self.span(start_token);
        let section = match keyword.to_ascii_uppercase().as_str() {
            "VAR_INPUT" => Section::VarInput,
            "VAR_OUTPUT" => Section::VarOutput,
            "VAR_IN_OUT" => Section::VarInOut,
            "VAR_TEMP" => Section::VarTemp,
            _ => Section::Var,
        };
        loop {
            if self.word_is("END_VAR") {
                self.pos += 1;
                self.eat_punct(";");
                return Ok(());
            }
            if self.token().is_none() {
                return Err(self.diag(
                    start,
                    format!(
                        "Falta END_VAR para encerrar o bloco {} iniciado aqui.",
                        keyword.to_ascii_uppercase()
                    ),
                ));
            }
            // A declaration may list several names separated by commas; the
            // type and optional initial value apply to every name in the list
            // (`A, B : INT := 5;`).
            let mut names = Vec::new();
            loop {
                let name_token = self.token().ok_or_else(|| {
                    self.diag(self.here(), "Esperado nome de variável no bloco VAR.")
                })?;
                if name_token.kind != TokenKind::Identifier {
                    return Err(self.diag(
                        self.span(name_token),
                        format!("Esperado nome de variável, encontrado {}.", self.found()),
                    ));
                }
                self.pos += 1;
                names.push((self.text(name_token).to_string(), self.span(name_token)));
                if !self.eat_punct(",") {
                    break;
                }
            }
            let first_name = names.first().map_or("", |(name, _)| name.as_str());
            let at = if self.word_is("AT") {
                let at_span = self.here();
                self.pos += 1;
                if names.len() > 1 {
                    return Err(self.diag(
                        at_span,
                        "AT só pode ser usado com um único nome por declaração.",
                    ));
                }
                let address_token = self.token().ok_or_else(|| {
                    self.diag(
                        self.here(),
                        format!("Esperado endereço após AT na declaração de '{first_name}'."),
                    )
                })?;
                if !Self::is_word_kind(address_token) {
                    return Err(self.diag(
                        self.span(address_token),
                        format!("Esperado endereço após AT na declaração de '{first_name}'."),
                    ));
                }
                self.pos += 1;
                Some((
                    self.text(address_token).to_string(),
                    self.span(address_token),
                ))
            } else {
                None
            };
            self.expect_punct(":")?;
            let type_token = self.token().ok_or_else(|| {
                self.diag(
                    self.here(),
                    format!("Esperado tipo após ':' na declaração de '{first_name}'."),
                )
            })?;
            let type_span = self.span(type_token);
            let type_text = self.text(type_token);
            let ty = match type_text.to_ascii_uppercase().as_str() {
                "BOOL" => DeclType::Bool,
                "INT" => DeclType::Int,
                "DINT" => DeclType::DInt,
                "REAL" => DeclType::Real,
                "TIME" => DeclType::Time,
                "TON" => DeclType::Ton,
                "TOF" => DeclType::Tof,
                "TP" => DeclType::Tp,
                "CTU" => DeclType::Ctu,
                "CTD" => DeclType::Ctd,
                "CTUD" => DeclType::Ctud,
                "R_TRIG" => DeclType::RTrig,
                "F_TRIG" => DeclType::FTrig,
                "SR" => DeclType::Sr,
                "RS" => DeclType::Rs,
                _ if Self::is_word_kind(type_token) || type_token.kind == TokenKind::Type => {
                    DeclType::Named(type_text.to_string())
                }
                _ => {
                    return Err(self.diag(
                        type_span,
                        format!(
                            "Tipo desconhecido '{type_text}' para '{first_name}'. Use BOOL, INT, DINT, REAL, TIME ou TON/TOF/TP/CTU/CTD/CTUD/R_TRIG/F_TRIG/SR/RS."
                        ),
                    ));
                }
            };
            self.pos += 1;
            let (initial, initial_span) = match self.token() {
                Some(token) if token.kind == TokenKind::Operator && self.text(token) == ":=" => {
                    self.pos += 1;
                    let expr = self.expression()?;
                    let span = expr.span();
                    (Some(expr), Some(span))
                }
                _ => (None, None),
            };
            self.expect_punct(";")?;
            for (name, name_span) in names {
                decls.push(Decl {
                    section,
                    name,
                    span: name_span,
                    type_span,
                    at: at.clone(),
                    ty: ty.clone(),
                    initial: initial.clone(),
                    initial_span,
                });
            }
        }
    }

    fn statement(&mut self) -> PResult<Option<Stmt>> {
        let token = match self.token() {
            Some(token) => token,
            None => return Ok(None),
        };
        let span = self.span(token);
        let text = self.text(token);
        if token.kind == TokenKind::Punctuation && text == ";" {
            self.pos += 1;
            return Ok(None);
        }
        if Self::is_word_kind(token) {
            let upper = text.to_ascii_uppercase();
            match upper.as_str() {
                "IF" => return self.if_statement().map(Some),
                "CASE" => return self.case_statement().map(Some),
                "VAR" | "VAR_INPUT" | "VAR_OUTPUT" | "VAR_IN_OUT" | "VAR_TEMP" => {
                    return Err(self.diag(
                        span,
                        "Declarações VAR devem vir antes das instruções do programa.",
                    ));
                }
                "END_VAR" => {
                    return Err(self.diag(span, "END_VAR sem bloco VAR correspondente."));
                }
                "WHILE" | "FOR" | "REPEAT" | "LOOP" => {
                    return Err(self.diag(
                        span,
                        format!(
                            "Laço '{upper}' não faz parte do subconjunto Texto Estruturado suportado."
                        ),
                    ));
                }
                "EXIT" | "RETURN" => {
                    return Err(self.diag(
                        span,
                        format!("Comando '{upper}' não faz parte do subconjunto Texto Estruturado suportado."),
                    ));
                }
                "ELSIF" | "ELSE" | "END_IF" | "THEN" | "END_CASE" | "OF" | "END_WHILE"
                | "END_FOR" => {
                    return Err(self.diag(span, format!("Palavra-chave '{upper}' inesperada.")));
                }
                "AT" => return Err(self.diag(span, "AT só pode ser usado em declarações VAR.")),
                _ => {}
            }
        }
        if token.kind != TokenKind::Identifier {
            return Err(self.diag(
                span,
                format!("Esperado instrução, encontrado {}.", self.found()),
            ));
        }
        self.pos += 1;
        let target = text.to_string();
        match self.token() {
            Some(next) if next.kind == TokenKind::Operator && self.text(next) == ":=" => {
                self.pos += 1;
                let value = self.expression()?;
                self.expect_punct(";")?;
                Ok(Some(Stmt::Assign {
                    target,
                    target_span: span,
                    value,
                    span,
                }))
            }
            Some(next) if next.kind == TokenKind::Punctuation && self.text(next) == "(" => {
                self.pos += 1;
                let mut args = Vec::new();
                if !self.eat_punct(")") {
                    loop {
                        let arg_token = self.token().ok_or_else(|| {
                            self.diag(
                                self.here(),
                                format!(
                                    "Esperado argumento nomeado (ex.: IN := ...) na chamada de '{target}'."
                                ),
                            )
                        })?;
                        if arg_token.kind != TokenKind::Identifier {
                            return Err(self.diag(
                                self.span(arg_token),
                                format!(
                                    "Esperado argumento nomeado (ex.: IN := ...) na chamada de '{target}', encontrado {}.",
                                    self.found()
                                ),
                            ));
                        }
                        self.pos += 1;
                        let arg_name = self.text(arg_token).to_string();
                        let arg_span = self.span(arg_token);
                        let operator = self.token().ok_or_else(|| {
                            self.diag(
                                self.here(),
                                format!(
                                    "Argumento '{arg_name}' precisa usar ':=' ou '=>' na chamada de '{target}'."
                                ),
                            )
                        })?;
                        if operator.kind != TokenKind::Operator
                            || !matches!(self.text(operator), ":=" | "=>")
                        {
                            return Err(self.diag(
                                self.span(operator),
                                format!(
                                    "Argumento '{arg_name}' precisa usar ':=' (entrada) ou '=>' (saída) na chamada de '{target}'."
                                ),
                            ));
                        }
                        let kind = if self.text(operator) == ":=" {
                            ArgKind::Input
                        } else {
                            ArgKind::Output
                        };
                        self.pos += 1;
                        let value = self.expression()?;
                        args.push(CallArg {
                            name: arg_name,
                            span: arg_span,
                            kind,
                            value,
                        });
                        if self.eat_punct(",") {
                            continue;
                        }
                        break;
                    }
                    self.expect_punct(")")?;
                }
                self.expect_punct(";")?;
                Ok(Some(Stmt::Call {
                    instance: target,
                    instance_span: span,
                    args,
                }))
            }
            _ => Err(self.diag(
                self.here(),
                format!("Esperado ':=' ou '(' após '{target}'."),
            )),
        }
    }

    fn statements_until(&mut self, stop: impl Fn(&Self) -> bool) -> PResult<Vec<Stmt>> {
        let mut body = Vec::new();
        while self.token().is_some() && !stop(self) {
            if let Some(stmt) = self.statement()? {
                body.push(stmt);
            }
        }
        Ok(body)
    }

    fn if_statement(&mut self) -> PResult<Stmt> {
        self.expect_word("IF")?;
        let condition = self.expression()?;
        let condition_span = condition.span();
        self.expect_word("THEN")?;
        let then_body = self
            .statements_until(|p| p.word_is("ELSIF") || p.word_is("ELSE") || p.word_is("END_IF"))?;
        let mut branches = vec![(condition, condition_span, then_body)];
        while self.eat_word("ELSIF") {
            let condition = self.expression()?;
            let condition_span = condition.span();
            self.expect_word("THEN")?;
            let body = self.statements_until(|p| {
                p.word_is("ELSIF") || p.word_is("ELSE") || p.word_is("END_IF")
            })?;
            branches.push((condition, condition_span, body));
        }
        let else_body = if self.eat_word("ELSE") {
            Some(self.statements_until(|p| p.word_is("END_IF"))?)
        } else {
            None
        };
        self.expect_word("END_IF")?;
        self.expect_punct(";")?;
        Ok(Stmt::If {
            branches,
            else_body,
        })
    }

    fn is_case_label_start(&self) -> bool {
        match self.token() {
            Some(token) if token.kind == TokenKind::Number => true,
            Some(token) if token.kind == TokenKind::Operator => {
                let text = self.text(token);
                matches!(text, "+" | "-")
                    && self
                        .tokens
                        .get(self.pos + 1)
                        .is_some_and(|next| next.kind == TokenKind::Number)
            }
            _ => false,
        }
    }

    fn signed_case_int(&mut self) -> PResult<(i64, Span)> {
        let first = self
            .token()
            .ok_or_else(|| self.diag(self.here(), "Esperado rótulo inteiro no CASE."))?;
        let span = self.span(first);
        let sign = if first.kind == TokenKind::Operator && self.text(first) == "-" {
            self.pos += 1;
            -1i64
        } else if first.kind == TokenKind::Operator && self.text(first) == "+" {
            self.pos += 1;
            1i64
        } else {
            1i64
        };
        let number_token = self
            .token()
            .ok_or_else(|| self.diag(self.here(), "Esperado rótulo inteiro no CASE."))?;
        if number_token.kind != TokenKind::Number {
            return Err(self.diag(
                self.span(number_token),
                format!(
                    "Rótulo de CASE precisa ser inteiro, encontrado '{}'.",
                    self.text(number_token)
                ),
            ));
        }
        self.pos += 1;
        let value = self
            .text(number_token)
            .parse::<i64>()
            .map_err(|_| self.diag(self.span(number_token), "Rótulo de CASE fora da faixa."))?;
        let value = value
            .checked_mul(sign)
            .ok_or_else(|| self.diag(span, "Rótulo de CASE fora da faixa."))?;
        Ok((value, span))
    }

    fn case_statement(&mut self) -> PResult<Stmt> {
        self.expect_word("CASE")?;
        let selector = self.expression()?;
        let selector_span = selector.span();
        self.expect_word("OF")?;
        let mut branches = Vec::new();
        loop {
            if self.token().is_none() || self.word_is("ELSE") || self.word_is("END_CASE") {
                break;
            }
            if !self.is_case_label_start() {
                return Err(self.diag(
                    self.here(),
                    format!(
                        "Esperado rótulo inteiro, ELSE ou END_CASE no CASE, encontrado {}.",
                        self.found()
                    ),
                ));
            }
            let mut labels = Vec::new();
            loop {
                let (low, label_span) = self.signed_case_int()?;
                let high = if self.eat_punct("..") {
                    let (high, _) = self.signed_case_int()?;
                    if high < low {
                        return Err(self.diag(
                            label_span,
                            format!("Faixa de CASE invertida: {low}..{high}."),
                        ));
                    }
                    high
                } else {
                    low
                };
                labels.push(CaseRange {
                    low,
                    high,
                    span: label_span,
                });
                if self.eat_punct(",") {
                    continue;
                }
                break;
            }
            self.expect_punct(":")?;
            let body = self.statements_until(|p| {
                p.word_is("ELSE") || p.word_is("END_CASE") || p.is_case_label_start()
            })?;
            branches.push(CaseBranch { labels, body });
        }
        let else_body = if self.eat_word("ELSE") {
            Some(self.statements_until(|p| p.word_is("END_CASE"))?)
        } else {
            None
        };
        self.expect_word("END_CASE")?;
        self.expect_punct(";")?;
        Ok(Stmt::Case {
            selector,
            selector_span,
            branches,
            else_body,
        })
    }

    fn expression(&mut self) -> PResult<Expr> {
        self.or_expr()
    }

    fn binary(&self, op: BinOp, lhs: Expr, rhs: Expr, span: Span) -> Expr {
        Expr::Binary {
            op,
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
            span,
        }
    }

    fn or_expr(&mut self) -> PResult<Expr> {
        let mut lhs = self.xor_expr()?;
        while self.word_is("OR") {
            let op_token = self
                .token()
                .ok_or_else(|| self.diag(self.here(), "Esperado OR."))?;
            let span = self.span(op_token);
            self.pos += 1;
            let rhs = self.xor_expr()?;
            lhs = self.binary(BinOp::Or, lhs, rhs, span);
        }
        Ok(lhs)
    }

    fn xor_expr(&mut self) -> PResult<Expr> {
        let mut lhs = self.and_expr()?;
        while self.word_is("XOR") {
            let op_token = self
                .token()
                .ok_or_else(|| self.diag(self.here(), "Esperado XOR."))?;
            let span = self.span(op_token);
            self.pos += 1;
            let rhs = self.and_expr()?;
            lhs = self.binary(BinOp::Xor, lhs, rhs, span);
        }
        Ok(lhs)
    }

    fn and_expr(&mut self) -> PResult<Expr> {
        let mut lhs = self.comparison()?;
        while self.word_is("AND") {
            let op_token = self
                .token()
                .ok_or_else(|| self.diag(self.here(), "Esperado AND."))?;
            let span = self.span(op_token);
            self.pos += 1;
            let rhs = self.comparison()?;
            lhs = self.binary(BinOp::And, lhs, rhs, span);
        }
        Ok(lhs)
    }

    fn comparison(&mut self) -> PResult<Expr> {
        let lhs = self.additive()?;
        let Some(token) = self.token() else {
            return Ok(lhs);
        };
        if token.kind != TokenKind::Operator {
            return Ok(lhs);
        }
        let op = match self.text(token) {
            "=" | "==" => BinOp::Eq,
            "<>" | "!=" => BinOp::Ne,
            "<" => BinOp::Lt,
            "<=" => BinOp::Le,
            ">" => BinOp::Gt,
            ">=" => BinOp::Ge,
            _ => return Ok(lhs),
        };
        let span = self.span(token);
        self.pos += 1;
        let rhs = self.additive()?;
        Ok(self.binary(op, lhs, rhs, span))
    }

    fn additive(&mut self) -> PResult<Expr> {
        let mut lhs = self.multiplicative()?;
        while let Some(token) = self.token() {
            if token.kind != TokenKind::Operator {
                break;
            }
            let op = match self.text(token) {
                "+" => BinOp::Add,
                "-" => BinOp::Sub,
                _ => break,
            };
            let span = self.span(token);
            self.pos += 1;
            let rhs = self.multiplicative()?;
            lhs = self.binary(op, lhs, rhs, span);
        }
        Ok(lhs)
    }

    fn multiplicative(&mut self) -> PResult<Expr> {
        let mut lhs = self.unary()?;
        while let Some(token) = self.token() {
            let op = if token.kind == TokenKind::Operator && self.text(token) == "*" {
                BinOp::Mul
            } else if token.kind == TokenKind::Operator && self.text(token) == "/" {
                BinOp::Div
            } else if Self::is_word_kind(token) && self.text(token).eq_ignore_ascii_case("MOD") {
                BinOp::Mod
            } else {
                break;
            };
            let span = self.span(token);
            self.pos += 1;
            let rhs = self.unary()?;
            lhs = self.binary(op, lhs, rhs, span);
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> PResult<Expr> {
        let Some(token) = self.token() else {
            return self.primary();
        };
        if token.kind == TokenKind::Operator && matches!(self.text(token), "+" | "-") {
            let op = if self.text(token) == "-" {
                UnOp::Neg
            } else {
                UnOp::Pos
            };
            let span = self.span(token);
            self.pos += 1;
            let inner = self.unary()?;
            if op == UnOp::Neg {
                match inner {
                    Expr::Int {
                        value,
                        explicit,
                        span: inner_span,
                    } => {
                        let value = value.checked_neg().ok_or_else(|| {
                            self.diag(span, "Literal inteiro fora da faixa suportada.")
                        })?;
                        return Ok(Expr::Int {
                            value,
                            explicit,
                            span: inner_span,
                        });
                    }
                    Expr::Real(value, inner_span) => {
                        return Ok(Expr::Real(-value, inner_span));
                    }
                    other => {
                        return Ok(Expr::Unary {
                            op,
                            expr: Box::new(other),
                            span,
                        });
                    }
                }
            }
            return Ok(Expr::Unary {
                op,
                expr: Box::new(inner),
                span,
            });
        }
        if self.word_is("NOT") {
            let span = self.span(token);
            self.pos += 1;
            let inner = self.unary()?;
            return Ok(Expr::Unary {
                op: UnOp::Not,
                expr: Box::new(inner),
                span,
            });
        }
        self.primary()
    }

    fn primary(&mut self) -> PResult<Expr> {
        let token = self
            .token()
            .ok_or_else(|| self.diag(self.eof, "Esperado operando, fim do programa."))?;
        let span = self.span(token);
        match token.kind {
            TokenKind::Boolean => {
                self.pos += 1;
                let value = self.text(token).eq_ignore_ascii_case("TRUE");
                Ok(Expr::Bool(value, span))
            }
            TokenKind::Number => {
                self.pos += 1;
                let value = self
                    .text(token)
                    .parse::<i64>()
                    .map_err(|_| self.diag(span, "Literal inteiro fora da faixa suportada."))?;
                Ok(Expr::Int {
                    value,
                    explicit: None,
                    span,
                })
            }
            TokenKind::Real => {
                self.pos += 1;
                let value = self
                    .text(token)
                    .parse::<f32>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| self.diag(span, "Literal REAL inválido ou fora da faixa."))?;
                Ok(Expr::Real(value, span))
            }
            TokenKind::TypedLiteral => {
                self.pos += 1;
                self.typed_literal(self.text(token), span)
            }
            TokenKind::Identifier => {
                self.pos += 1;
                if self.eat_punct("(") {
                    let mut args = Vec::new();
                    if !self.eat_punct(")") {
                        loop {
                            args.push(self.expression()?);
                            if self.eat_punct(",") {
                                continue;
                            }
                            break;
                        }
                        self.expect_punct(")")?;
                    }
                    return Ok(Expr::Call {
                        name: self.text(token).to_string(),
                        args,
                        span,
                    });
                }
                if self.punct_is("[") {
                    return self.indexed_reference(token);
                }
                Ok(Expr::Ref(self.text(token).to_string(), span))
            }
            TokenKind::Punctuation if self.text(token) == "(" => {
                self.pos += 1;
                let inner = self.expression()?;
                self.expect_punct(")")?;
                Ok(inner)
            }
            _ => Err(self.diag(
                span,
                format!("Esperado operando, encontrado '{}'.", self.text(token)),
            )),
        }
    }

    fn indexed_reference(&mut self, base: Token) -> PResult<Expr> {
        let span = self.span(base);
        self.expect_punct("[")?;
        let index = self.token().ok_or_else(|| {
            self.diag(
                self.eof,
                "Esperado índice de array ou referência, fim da expressão.",
            )
        })?;
        if index.kind == TokenKind::Operator && matches!(self.text(index), "+" | "-") {
            self.pos += 1;
            let number = self.token().ok_or_else(|| {
                self.diag(self.eof, "Esperado número após o sinal do índice de array.")
            })?;
            if number.kind != TokenKind::Number {
                return Err(self.diag(
                    self.span(number),
                    "Índice de array deve ser um literal inteiro ou uma referência.",
                ));
            }
            self.pos += 1;
        } else if matches!(index.kind, TokenKind::Identifier | TokenKind::Number) {
            self.pos += 1;
        } else {
            return Err(self.diag(
                self.span(index),
                "Índice de array deve ser um literal inteiro ou uma referência.",
            ));
        }
        let close = self.expect_punct("]")?;
        let fallback = self.text(base);
        let text = self
            .src
            .get(base.start..close.end)
            .unwrap_or(fallback)
            .to_string();
        Ok(Expr::Ref(text, span))
    }

    fn typed_literal(&self, text: &str, span: Span) -> PResult<Expr> {
        let Some((prefix, payload)) = text.split_once('#') else {
            return Err(self.diag(span, format!("Literal tipado inválido: '{text}'.")));
        };
        let upper = prefix.to_ascii_uppercase();
        match upper.as_str() {
            "BOOL" => {
                if payload.eq_ignore_ascii_case("TRUE") {
                    Ok(Expr::Bool(true, span))
                } else if payload.eq_ignore_ascii_case("FALSE") {
                    Ok(Expr::Bool(false, span))
                } else {
                    Err(self.diag(
                        span,
                        format!("Literal BOOL inválido: '{text}'. Use BOOL#TRUE ou BOOL#FALSE."),
                    ))
                }
            }
            "INT" => {
                let value = parse_signed_decimal(payload)
                    .filter(|value| i16::try_from(*value).is_ok())
                    .ok_or_else(|| {
                        self.diag(span, format!("Literal '{text}' fora da faixa de INT."))
                    })?;
                Ok(Expr::Int {
                    value,
                    explicit: Some(LitKind::Int),
                    span,
                })
            }
            "DINT" => {
                let value = parse_signed_decimal(payload)
                    .filter(|value| i32::try_from(*value).is_ok())
                    .ok_or_else(|| {
                        self.diag(span, format!("Literal '{text}' fora da faixa de DINT."))
                    })?;
                Ok(Expr::Int {
                    value,
                    explicit: Some(LitKind::DInt),
                    span,
                })
            }
            "REAL" => {
                let value = payload
                    .parse::<f32>()
                    .ok()
                    .filter(|value| value.is_finite())
                    .ok_or_else(|| {
                        self.diag(span, format!("Literal '{text}' inválido ou fora da faixa REAL."))
                    })?;
                Ok(Expr::Real(value, span))
            }
            "TIME" | "T" => {
                let value = parse_time_ms(payload).ok_or_else(|| {
                    self.diag(
                        span,
                        format!("Literal de tempo inválido: '{text}'. Use por exemplo T#5s ou T#250ms."),
                    )
                })?;
                Ok(Expr::Time(value, span))
            }
            _ => Err(self.diag(
                span,
                format!("Tipo de literal desconhecido: '{prefix}#' (use BOOL, INT, DINT, REAL, TIME ou T)."),
            )),
        }
    }
}

fn parse_signed_decimal(text: &str) -> Option<i64> {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let value = digits.parse::<i64>().ok()?;
    if negative {
        value.checked_neg()
    } else {
        Some(value)
    }
}

/// Parse an IEC TIME literal payload into milliseconds (bare number = ms).
pub(crate) fn parse_time_ms(payload: &str) -> Option<u64> {
    if payload.is_empty() {
        return None;
    }
    let lower = payload.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut pos = 0usize;
    let mut total = 0u64;
    while pos < bytes.len() {
        let digits_start = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_digit() {
            pos += 1;
        }
        if pos == digits_start {
            return None;
        }
        let number = lower.get(digits_start..pos)?.parse::<u64>().ok()?;
        let unit_start = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_alphabetic() {
            pos += 1;
        }
        let unit = lower.get(unit_start..pos)?;
        let multiplier = match unit {
            "" | "ms" => 1u64,
            "s" => 1_000,
            "m" => 60_000,
            "h" => 3_600_000,
            "d" => 86_400_000,
            _ => return None,
        };
        total = total.checked_add(number.checked_mul(multiplier)?)?;
    }
    Some(total)
}
