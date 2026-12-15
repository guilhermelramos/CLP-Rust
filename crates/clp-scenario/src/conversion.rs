//! Translate by area and index, never by textual substitution of prefixes.
use crate::{Action, Error, Project, Result, Simulation, assertions::Expr};
use clp_ladder::Element;
use clp_profiles::{Profile, Syntax};
use std::collections::BTreeSet;

struct Mapping<'a> {
    old: &'a Profile,
    new: &'a Profile,
}

impl Mapping<'_> {
    fn translate(&self, token: &str) -> Result<String> {
        let Ok(address) = self.old.address(token) else {
            return Ok(token.to_owned());
        };
        if !self.new.memory.contains(address) {
            return Err(Error::Invalid(format!(
                "O endereço {token} não cabe no perfil {}",
                self.new.name
            )));
        }
        Ok(self.new.format(address))
    }

    fn elements(&self, elements: &mut [Element], pins: &BTreeSet<String>) -> Result<()> {
        for element in elements {
            match element {
                Element::Parallel(paths) => {
                    for path in paths {
                        self.elements(path, pins)?;
                    }
                }
                Element::Block { op, args } => {
                    if matches!(
                        op.as_str(),
                        "JMP" | "LABEL" | "CALL" | "SUBROUTINE" | "FB" | "END"
                    ) {
                        continue;
                    }
                    let skip = if op == "USE" { 2 } else { 0 };
                    for arg in args.iter_mut().skip(skip) {
                        let base = arg.split_once('.').map_or(arg.as_str(), |(base, _)| base);
                        if !pins.contains(base) {
                            *arg = self.translate(arg)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn expression(&self, source: &str) -> Result<String> {
        let mut start = 0;
        let mut text = String::new();
        for (offset, c) in source.char_indices() {
            if c.is_whitespace() || "!<>=()&|".contains(c) {
                text.push_str(&self.translate(&source[start..offset])?);
                text.push(c);
                start = offset + c.len_utf8();
            }
        }
        text.push_str(&self.translate(&source[start..])?);
        Ok(text)
    }
}

impl Project {
    /// Return a new self-contained project, leaving the original unchanged on failure.
    pub fn converted(&self, profile: Profile) -> Result<Self> {
        profile.validate()?;
        let mapping = Mapping {
            old: &self.profile,
            new: &profile,
        };
        let mut next = self.clone();
        let mut pins = BTreeSet::new();
        for rung in &mut next.program.rungs {
            if let [Element::Block { op, args }] = rung.elements.as_slice() {
                match op.as_str() {
                    "FB" => pins = args.iter().skip(1).cloned().collect(),
                    "END" => pins.clear(),
                    _ => {}
                }
            }
            mapping.elements(&mut rung.elements, &pins)?;
        }
        let old_symbols = clp_ladder::symbols(&self.profile, &self.tags, &self.udts)?;
        for (name, value) in &mut next.tags {
            if let Some(decl) = old_symbols.arrays.get(name) {
                for address in decl.addresses() {
                    if !profile.memory.contains(address) {
                        return Err(Error::Invalid(format!(
                            "O endereço do array {name} não cabe no perfil {}",
                            profile.name
                        )));
                    }
                }
                *value = decl.format(&profile);
            } else if !old_symbols.udts.contains_key(name) {
                *value = mapping.translate(value)?;
            }
        }
        for value in next.wiring.values_mut() {
            *value = mapping.translate(value)?;
        }
        let syntax = match profile.syntax {
            Syntax::Iec => "iec",
            Syntax::Siemens => "siemens",
            Syntax::Mitsubishi => "mitsubishi",
            Syntax::Slc => "slc",
            Syntax::Clic => "clic",
        };
        for s in &mut next.scenarios {
            s.profile = syntax.into();
            s.tags.clone_from(&next.tags);
            s.wiring.clone_from(&next.wiring);
            for value in &mut s.retain {
                *value = mapping.translate(value)?;
            }
            for event in &mut s.events {
                if !matches!(event.action, Action::Fault | Action::Clear)
                    && !s.wiring.contains_key(&event.target)
                {
                    event.target = mapping.translate(&event.target)?;
                }
            }
            for check in &mut s.assertions {
                check.expr = mapping.expression(&check.expr)?;
            }
        }
        next.profile = profile;
        let sim = Simulation::new(&next)?;
        for check in &next.scenario()?.assertions {
            Expr::parse(&check.expr, &sim)?;
        }
        Ok(next)
    }
}
