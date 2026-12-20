//! Tokenizer for the Structured Text subset.
//!
//! [`tokenize`] is tolerant and never fails: it is meant for syntax
//! highlighting and returns comments and invalid characters with their byte
//! offsets. The compiler uses the strict lexer inside this module, which stops
//! at the first invalid character with a [`crate::Diagnostic`].

use crate::Diagnostic;

/// One lexical token. `start..end` are byte offsets into the source; `line`
/// and `col` are 1-based, with `col` counted in Unicode scalar values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub start: usize,
    pub end: usize,
    pub line: u32,
    pub col: u32,
}

/// Coarse token class, shared with the editor highlighting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Keyword,
    Type,
    Boolean,
    Number,
    Real,
    TypedLiteral,
    Identifier,
    Operator,
    Punctuation,
    Comment,
    Invalid,
}

const KEYWORDS: &[&str] = &[
    "VAR",
    "VAR_INPUT",
    "VAR_OUTPUT",
    "VAR_IN_OUT",
    "VAR_TEMP",
    "END_VAR",
    "AT",
    "IF",
    "THEN",
    "ELSIF",
    "ELSE",
    "END_IF",
    "CASE",
    "OF",
    "END_CASE",
    "AND",
    "OR",
    "XOR",
    "NOT",
    "MOD",
    "WHILE",
    "DO",
    "END_WHILE",
    "FOR",
    "TO",
    "BY",
    "END_FOR",
    "REPEAT",
    "UNTIL",
    "END_REPEAT",
    "LOOP",
    "END_LOOP",
    "EXIT",
    "RETURN",
];

const TYPES: &[&str] = &[
    "BOOL", "INT", "DINT", "REAL", "TIME", "TON", "TOF", "TP", "CTU", "CTD", "CTUD", "R_TRIG",
    "F_TRIG", "SR", "RS",
];

/// Tolerant token stream for highlighting: comments are included and
/// whitespace is omitted. Lexically invalid characters become
/// [`TokenKind::Invalid`] tokens instead of failing.
pub fn tokenize(src: &str) -> Vec<Token> {
    scan(src).0
}

pub(crate) fn lex(src: &str) -> Result<Vec<Token>, Diagnostic> {
    let (tokens, error) = scan(src);
    match error {
        Some(error) => Err(error),
        None => Ok(tokens),
    }
}

/// Same identifier rule as the Ladder compiler and the editor highlighter:
/// Unicode letters and digits plus `_`, starting with a letter or `_`.
fn is_identifier_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_identifier_continue(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn scan(src: &str) -> (Vec<Token>, Option<Diagnostic>) {
    let mut lexer = Lexer {
        src,
        pos: 0,
        line: 1,
        col: 1,
        tokens: Vec::new(),
        error: None,
    };
    lexer.run();
    (lexer.tokens, lexer.error)
}

struct Lexer<'a> {
    src: &'a str,
    pos: usize,
    line: u32,
    col: u32,
    tokens: Vec<Token>,
    error: Option<Diagnostic>,
}

impl Lexer<'_> {
    fn peek(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn peek_nth(&self, n: usize) -> Option<char> {
        self.src[self.pos..].chars().nth(n)
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        if c == '\n' {
            self.line = self.line.saturating_add(1);
            self.col = 1;
        } else {
            self.col = self.col.saturating_add(1);
        }
        Some(c)
    }

    fn fail(&mut self, line: u32, col: u32, msg: String) {
        if self.error.is_none() {
            self.error = Some(Diagnostic { line, col, msg });
        }
    }

    fn push(&mut self, kind: TokenKind, start: usize, line: u32, col: u32) {
        self.tokens.push(Token {
            kind,
            start,
            end: self.pos,
            line,
            col,
        });
    }

    fn run(&mut self) {
        while let Some(c) = self.peek() {
            if c.is_whitespace() {
                self.bump();
                continue;
            }
            let start = self.pos;
            let line = self.line;
            let col = self.col;
            if c == '/' && self.peek_nth(1) == Some('/') {
                while let Some(next) = self.peek() {
                    if next == '\n' {
                        break;
                    }
                    self.bump();
                }
                self.push(TokenKind::Comment, start, line, col);
                continue;
            }
            if c == '(' && self.peek_nth(1) == Some('*') {
                self.bump();
                self.bump();
                let mut depth = 1usize;
                while depth > 0 {
                    match (self.peek(), self.peek_nth(1)) {
                        (Some('('), Some('*')) => {
                            self.bump();
                            self.bump();
                            depth += 1;
                        }
                        (Some('*'), Some(')')) => {
                            self.bump();
                            self.bump();
                            depth -= 1;
                        }
                        (Some(_), _) => {
                            self.bump();
                        }
                        (None, _) => {
                            self.fail(line, col, "Comentário '(*' sem fechamento.".to_string());
                            break;
                        }
                    }
                }
                self.push(TokenKind::Comment, start, line, col);
                continue;
            }
            if c.is_ascii_digit() {
                let kind = self.number();
                self.push(kind, start, line, col);
                continue;
            }
            if is_identifier_start(c) || c == '%' || c == '$' {
                let kind = self.word(start);
                self.push(kind, start, line, col);
                continue;
            }
            let kind = match c {
                ':' if self.peek_nth(1) == Some('=') => {
                    self.bump();
                    self.bump();
                    TokenKind::Operator
                }
                '=' if self.peek_nth(1) == Some('>') => {
                    self.bump();
                    self.bump();
                    TokenKind::Operator
                }
                '<' if matches!(self.peek_nth(1), Some('=') | Some('>')) => {
                    self.bump();
                    self.bump();
                    TokenKind::Operator
                }
                '>' if self.peek_nth(1) == Some('=') => {
                    self.bump();
                    self.bump();
                    TokenKind::Operator
                }
                '=' if self.peek_nth(1) == Some('=') => {
                    self.bump();
                    self.bump();
                    TokenKind::Operator
                }
                '!' if self.peek_nth(1) == Some('=') => {
                    self.bump();
                    self.bump();
                    TokenKind::Operator
                }
                '.' if self.peek_nth(1) == Some('.') => {
                    self.bump();
                    self.bump();
                    TokenKind::Punctuation
                }
                '+' | '-' | '*' | '/' | '=' | '<' | '>' => {
                    self.bump();
                    TokenKind::Operator
                }
                ';' | ':' | ',' | '.' | '(' | ')' | '[' | ']' => {
                    self.bump();
                    TokenKind::Punctuation
                }
                _ => {
                    self.bump();
                    self.fail(line, col, format!("Caractere inválido '{c}' no programa."));
                    self.push(TokenKind::Invalid, start, line, col);
                    continue;
                }
            };
            self.push(kind, start, line, col);
        }
    }

    fn number(&mut self) -> TokenKind {
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() {
                self.bump();
            } else {
                break;
            }
        }
        let mut real = false;
        if self.peek() == Some('.') && self.peek_nth(1).is_some_and(|c| c.is_ascii_digit()) {
            real = true;
            self.bump();
            while let Some(c) = self.peek() {
                if c.is_ascii_digit() {
                    self.bump();
                } else {
                    break;
                }
            }
        }
        if matches!(self.peek(), Some('e') | Some('E')) {
            let sign = matches!(self.peek_nth(1), Some('+') | Some('-'));
            let digit_index = if sign { 2 } else { 1 };
            if self
                .peek_nth(digit_index)
                .is_some_and(|c| c.is_ascii_digit())
            {
                real = true;
                self.bump();
                if sign {
                    self.bump();
                }
                while let Some(c) = self.peek() {
                    if c.is_ascii_digit() {
                        self.bump();
                    } else {
                        break;
                    }
                }
            }
        }
        if real {
            TokenKind::Real
        } else {
            TokenKind::Number
        }
    }

    fn word(&mut self, start: usize) -> TokenKind {
        let first = self.peek();
        if matches!(first, Some(c) if is_identifier_start(c)) {
            self.bump();
            while let Some(c) = self.peek() {
                if is_identifier_continue(c) {
                    self.bump();
                } else {
                    break;
                }
            }
            if self.peek() == Some('#') {
                self.bump();
                let mut payload_start = true;
                let mut previous = '#';
                while let Some(c) = self.peek() {
                    if c.is_ascii_alphanumeric()
                        || c == '.'
                        || c == '_'
                        || (matches!(c, '+' | '-')
                            && (payload_start || matches!(previous, 'e' | 'E')))
                    {
                        previous = c;
                        payload_start = false;
                        self.bump();
                    } else {
                        break;
                    }
                }
                return TokenKind::TypedLiteral;
            }
        } else {
            self.bump();
        }
        let mut has_colon = false;
        loop {
            match self.peek() {
                Some(c) if is_identifier_continue(c) => {
                    self.bump();
                }
                Some('.') => {
                    let next = self.peek_nth(1);
                    if next.is_some_and(is_identifier_continue) {
                        self.bump();
                    } else {
                        break;
                    }
                }
                Some(':') if self.peek_nth(1).is_some_and(|c| c.is_ascii_digit()) => {
                    has_colon = true;
                    self.bump();
                }
                Some('/')
                    if has_colon && self.peek_nth(1).is_some_and(|c| c.is_ascii_alphanumeric()) =>
                {
                    self.bump();
                }
                _ => break,
            }
        }
        let text = &self.src[start..self.pos];
        let upper = text.to_ascii_uppercase();
        if matches!(upper.as_str(), "TRUE" | "FALSE") {
            TokenKind::Boolean
        } else if KEYWORDS.contains(&upper.as_str()) {
            TokenKind::Keyword
        } else if TYPES.contains(&upper.as_str()) {
            TokenKind::Type
        } else {
            TokenKind::Identifier
        }
    }
}
