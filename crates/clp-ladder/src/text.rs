use crate::mnemonics::{canonical_generic, canonical_op, op_mnemonic};
use crate::{Diagram, Element, Error, Rung};
use clp_profiles::Profile;
use std::{
    fmt::{self, Write},
    str::FromStr,
};

impl Diagram {
    /// Parse Ladder text using the mnemonics of `profile`. Canonical internal
    /// names (`NO`, `COIL`...) stay accepted under every profile.
    pub fn parse_for_profile(source: &str, profile: &Profile) -> Result<Self, Error> {
        parse_text(source, Some(profile))
    }

    /// Format the diagram using the mnemonics of `profile`. The mapping is
    /// lossless: parsing the result for the same profile returns `self`.
    pub fn format_for_profile(&self, profile: &Profile) -> String {
        let mut out = String::new();
        if write_diagram(&mut out, self, &|op| op_mnemonic(profile, op)).is_err() {
            out.clear();
        }
        out
    }
}

impl FromStr for Diagram {
    type Err = Error;
    fn from_str(source: &str) -> Result<Self, Error> {
        parse_text(source, None)
    }
}

fn parse_text(source: &str, profile: Option<&Profile>) -> Result<Diagram, Error> {
    let mut diagram = Diagram::default();
    for (row, line) in source.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (code, comment) = line.split_once("//").unwrap_or((line, ""));
        let tokens = tokenize(code);
        let mut parser = Parser {
            tokens: &tokens,
            line: row + 1,
            profile,
        };
        let elements = parser.series(0)?;
        if !parser.tokens.is_empty() {
            return Err(parser.error("Delimitador sem abertura"));
        }
        diagram.rungs.push(Rung {
            elements,
            comment: comment.trim().to_string(),
        });
    }
    Ok(diagram)
}

fn tokenize(s: &str) -> Vec<&str> {
    let mut tokens = vec![];
    let mut start = 0;
    for (i, c) in s.char_indices() {
        if c.is_whitespace() || "(){}|,".contains(c) {
            if i > start {
                tokens.push(&s[start..i]);
            }
            start = i + c.len_utf8();
            if !c.is_whitespace() {
                tokens.push(&s[i..start]);
            }
        }
    }
    if start < s.len() {
        tokens.push(&s[start..]);
    }
    tokens
}

struct Parser<'a> {
    tokens: &'a [&'a str],
    line: usize,
    profile: Option<&'a Profile>,
}

impl Parser<'_> {
    fn error(&self, msg: &str) -> Error {
        Error::Syntax {
            line: self.line,
            reason: format!(
                "{msg} perto de '{}'",
                self.tokens.first().unwrap_or(&"fim da linha")
            ),
        }
    }
    fn take(&mut self, s: &str) -> bool {
        if self.tokens.first() == Some(&s) {
            self.tokens = &self.tokens[1..];
            true
        } else {
            false
        }
    }
    fn word(&mut self) -> Result<String, Error> {
        if let Some((&word, rest)) = self.tokens.split_first()
            && !matches!(word, "(" | ")" | "," | "{" | "}" | "|")
        {
            self.tokens = rest;
            return Ok(word.to_string());
        }
        Err(self.error("Esperado nome ou operando"))
    }
    fn series(&mut self, depth: usize) -> Result<Vec<Element>, Error> {
        if depth > 32 {
            return Err(self.error("Máximo de 32 níveis de ramos"));
        }
        let mut elements = Vec::new();
        while let Some(&next) = self.tokens.first() {
            if matches!(next, "}" | "|") {
                break;
            }
            if self.take("{") {
                let mut paths = vec![];
                loop {
                    let path = self.series(depth + 1)?;
                    if path.is_empty() {
                        return Err(self.error("Ramo vazio"));
                    }
                    paths.push(path);
                    if !self.take("|") {
                        break;
                    }
                }
                if !self.take("}") || paths.len() < 2 {
                    return Err(self.error("Use { ramo | ramo }"));
                }
                elements.push(Element::Parallel(paths));
            } else {
                let raw = self.word()?.to_ascii_uppercase();
                let op = match self.profile {
                    Some(profile) => canonical_op(profile, &raw),
                    None => canonical_generic(&raw),
                };
                if !self.take("(") {
                    return Err(self.error("Esperado '('"));
                }
                let mut args = vec![];
                if !self.take(")") {
                    loop {
                        args.push(self.word()?);
                        if !self.take(",") {
                            break;
                        }
                    }
                    if !self.take(")") {
                        return Err(self.error("Esperado ')'"));
                    }
                }
                elements.push(Element::Block { op, args });
            }
        }
        Ok(elements)
    }
}

impl fmt::Display for Diagram {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_diagram(f, self, &|op| op.to_string())
    }
}

fn write_diagram(
    out: &mut impl Write,
    diagram: &Diagram,
    mnemonic: &impl Fn(&str) -> String,
) -> fmt::Result {
    for rung in &diagram.rungs {
        write_series(out, &rung.elements, mnemonic)?;
        if !rung.comment.is_empty() || rung.elements.is_empty() {
            if !rung.elements.is_empty() {
                out.write_char(' ')?;
            }
            write!(out, "// {}", rung.comment)?;
        }
        writeln!(out)?;
    }
    Ok(())
}

fn write_series(
    out: &mut impl Write,
    series: &[Element],
    mnemonic: &impl Fn(&str) -> String,
) -> fmt::Result {
    for (i, e) in series.iter().enumerate() {
        if i != 0 {
            out.write_char(' ')?;
        }
        match e {
            Element::Block { op, args } => write!(out, "{}({})", mnemonic(op), args.join(", "))?,
            Element::Parallel(paths) => {
                out.write_str("{ ")?;
                for (j, path) in paths.iter().enumerate() {
                    if j > 0 {
                        out.write_str(" | ")?;
                    }
                    write_series(out, path, mnemonic)?;
                }
                out.write_str(" }")?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_round_trip() -> Result<(), Error> {
        let src = "// Comentário\r\n{ NA(I:0/0) | { NF(X0) | P(X1) } N(X2) } COIL(Y0) // ação // em série\r\nRET()\r\n";
        let diagram = src.parse::<Diagram>()?;
        assert_eq!(diagram, diagram.to_string().parse()?);
        Ok(())
    }
    #[test]
    fn malformed_tokens() {
        for s in [
            "NO(X",
            "NO(,)",
            "{NO(X)}",
            "{|NO(X)}",
            "NO(X) | NO(Y)",
            "NO(X,)",
            "{NO(X)|NO(Y)",
            "}",
        ] {
            assert!(s.parse::<Diagram>().is_err(), "{s}");
        }
    }
}
