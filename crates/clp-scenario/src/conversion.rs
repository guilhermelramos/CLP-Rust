//! Translate by area and index, never by textual substitution of prefixes.
use crate::{Action, Error, Project, Result, Simulation, assertions::Expr};
use clp_ladder::Element;
use clp_ladder::pou::PouBody;
use clp_profiles::{Profile, Syntax};
use std::collections::{BTreeMap, BTreeSet};

struct Mapping<'a> {
    old: &'a Profile,
    new: &'a Profile,
    internal: BTreeMap<String, String>,
}

impl Mapping<'_> {
    fn translate_internal(&self, token: &str) -> Option<String> {
        for (old, new) in &self.internal {
            if token == old {
                return Some(new.clone());
            }
            if let Some(rest) = token.strip_prefix(old.as_str())
                && rest.starts_with('.')
            {
                return Some(format!("{new}{rest}"));
            }
        }
        None
    }

    fn translate(&self, token: &str) -> Result<String> {
        if let Some(translated) = self.translate_internal(token) {
            return Ok(translated);
        }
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
        crate::assertions::rewrite_operands(source, |token| {
            if crate::assertions::is_alarm_probe_token(token) {
                Ok(token.to_owned())
            } else {
                self.translate(token)
            }
        })
    }
}

impl Project {
    /// Return a new self-contained project, leaving the original unchanged on failure.
    pub fn converted(&self, profile: Profile) -> Result<Self> {
        profile.validate()?;
        let internal =
            clp_ladder::compile_with_udts(&self.program, &self.profile, &self.tags, &self.udts)
                .map(|compiled| {
                    compiled
                        .internal_instances
                        .iter()
                        .filter_map(|(_, label)| {
                            let (instance, rest) = label.split_once('.')?;
                            let address = self.profile.address(rest).ok()?;
                            Some((
                                label.to_owned(),
                                format!("{instance}.{}", profile.format(address)),
                            ))
                        })
                        .collect::<BTreeMap<_, _>>()
                })
                .unwrap_or_default();
        let mapping = Mapping {
            old: &self.profile,
            new: &profile,
            internal,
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
        for pou in &mut next.pous {
            if let PouBody::Ladder(diagram) = &mut pou.body {
                let pins = BTreeSet::new();
                for rung in &mut diagram.rungs {
                    mapping.elements(&mut rung.elements, &pins)?;
                }
            }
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
        for alarm in &mut next.alarms {
            alarm.tag = mapping.translate(&alarm.tag)?;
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
                if !matches!(
                    event.action,
                    Action::Fault | Action::Clear | Action::Ack | Action::AckAll
                ) && !s.wiring.contains_key(&event.target)
                {
                    event.target = mapping.translate(&event.target)?;
                }
            }
            for alarm in &mut s.alarms {
                alarm.tag = mapping.translate(&alarm.tag)?;
            }
            for check in &mut s.assertions {
                check.expr = mapping.expression(&check.expr)?;
            }
        }
        next.profile = profile;
        next.validate_hardware()?;
        let sim = Simulation::new(&next)?;
        for check in &next.scenario()?.assertions {
            Expr::parse(&check.expr, &sim)?;
        }
        Ok(next)
    }
}

/// Rename the text of an assertion: every term is an operand, the rest is operators and spaces.
fn rename_expression(source: &str, old: &str, new: &str, profile: &Profile) -> Result<String> {
    crate::assertions::rewrite_operands(source, |token| {
        Ok(if crate::assertions::is_alarm_probe_token(token) {
            token.to_owned()
        } else {
            clp_ladder::rename_operand(token, old, new, profile)
        })
    })
}

/// The new name of a key of `tag_meta` (a tag, one of its members or one of its elements).
fn renamed_key(key: &str, old: &str, new: &str) -> Option<String> {
    let rest = key.strip_prefix(old)?;
    (rest.is_empty() || rest.starts_with(['.', '['])).then(|| format!("{new}{rest}"))
}

impl Project {
    /// Rename a tag everywhere the project uses it: the program, the tag map, its comment and
    /// initial value, the wiring, and each scenario's copies of the tags and the wiring, its
    /// retained addresses, the targets of its events and its assertions. Nothing changes on error.
    pub fn rename_tag(&mut self, old: &str, new: &str) -> Result<()> {
        let mut next = self.clone();
        clp_ladder::rename_tag(&mut next.program, &mut next.tags, &self.profile, old, new)?;
        for pou in &mut next.pous {
            clp_ladder::rename_pou_tag(pou, old, new, &self.profile);
        }
        next.tag_meta = self
            .tag_meta
            .iter()
            .map(|(key, meta)| {
                (
                    renamed_key(key, old, new).unwrap_or_else(|| key.clone()),
                    meta.clone(),
                )
            })
            .collect();
        for recipe in &mut next.recipes {
            recipe.parameters = recipe
                .parameters
                .iter()
                .map(|(key, value)| {
                    (
                        renamed_key(key, old, new).unwrap_or_else(|| key.clone()),
                        value.clone(),
                    )
                })
                .collect();
        }
        let profile = &self.profile;
        let ports: BTreeSet<String> = self.wiring.keys().cloned().collect();
        let operand = |token: &str| clp_ladder::rename_operand(token.trim(), old, new, profile);
        for token in next.wiring.values_mut() {
            *token = operand(token);
        }
        for alarm in &mut next.alarms {
            let trimmed = alarm.tag.trim();
            let renamed = operand(trimmed);
            if renamed != trimmed {
                alarm.tag = renamed;
            }
        }
        for s in &mut next.scenarios {
            if let Some(value) = s.tags.remove(old) {
                s.tags.insert(new.to_owned(), value);
            }
            for token in s.wiring.values_mut() {
                *token = operand(token);
            }
            for token in &mut s.retain {
                *token = operand(token);
            }
            for event in &mut s.events {
                // A fault names a failure and a wired port names a signal; only a tag is renamed.
                if !matches!(
                    event.action,
                    Action::Fault | Action::Clear | Action::Ack | Action::AckAll
                ) && !ports.contains(&event.target)
                    && !s.wiring.contains_key(&event.target)
                {
                    event.target = operand(&event.target);
                }
            }
            for alarm in &mut s.alarms {
                let trimmed = alarm.tag.trim();
                let renamed = operand(trimmed);
                if renamed != trimmed {
                    alarm.tag = renamed;
                }
            }
            for check in &mut s.assertions {
                check.expr = rename_expression(&check.expr, old, new, profile)?;
            }
        }
        *self = next;
        Ok(())
    }
}
