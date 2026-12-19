//! Program verification: a deterministic list of errors and warnings for the GUI.
use crate::arrays::{Symbols, indexed_parts, parse_const_index};
use crate::compile::{identifier, resolve_with_symbols};
use crate::udts::UdtDefs;
use crate::xref::{CrossReference, instance};
use crate::{Diagram, Element, Error, InternalInstances, Tags, compile_with_udts, literal};
use clp_core::{Address, Area};
use clp_profiles::{Profile, TimerBit};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// How serious a diagnostic is. Errors block compilation; warnings do not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
}

/// One problem found in the program. `rung` is the 0-based index in
/// [`Diagram::rungs`], the same number used by breakpoints and the cross
/// reference; `None` means the diagnostic is not tied to a single rung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub rung: Option<usize>,
    pub message: String,
}

impl Diagnostic {
    pub(crate) fn error(rung: Option<usize>, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Error,
            rung,
            message: message.into(),
        }
    }

    pub(crate) fn warning(rung: Option<usize>, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Warning,
            rung,
            message: message.into(),
        }
    }
}

pub(crate) fn sort(diagnostics: &mut [Diagnostic]) {
    diagnostics.sort_by(|a, b| {
        let rank = |severity: Severity| match severity {
            Severity::Error => 0,
            Severity::Warning => 1,
        };
        (rank(a.severity), a.rung.unwrap_or(usize::MAX), &a.message).cmp(&(
            rank(b.severity),
            b.rung.unwrap_or(usize::MAX),
            &b.message,
        ))
    });
}

/// Verify a Ladder program and collect all diagnostics.
///
/// Valid programs are compiled once so reads and writes match execution
/// exactly (including timers, counters and function block instances). Invalid
/// programs still get a best-effort list of the static problems instead of
/// only the first compiler error. The result is in a stable order: errors
/// first, then warnings, each by rung and message.
pub fn diagnose(diagram: &Diagram, profile: &Profile, tags: &Tags) -> Vec<Diagnostic> {
    diagnose_with_udts(diagram, profile, tags, &UdtDefs::new())
}

/// Verify a program whose project declares UDT types.
pub fn diagnose_with_udts(
    diagram: &Diagram,
    profile: &Profile,
    tags: &Tags,
    udts: &UdtDefs,
) -> Vec<Diagnostic> {
    match compile_with_udts(diagram, profile, tags, udts) {
        Ok(compiled) => compiled.diagnostics,
        Err(error) => {
            let mut diagnostics = static_diagnostics(diagram, profile, tags, udts);
            if !diagnostics.iter().any(|d| d.severity == Severity::Error)
                && let Some(fallback) = compile_error(error)
            {
                diagnostics.push(fallback);
            }
            sort(&mut diagnostics);
            diagnostics
        }
    }
}

fn constant_read() -> impl Fn(clp_core::Address) -> Result<clp_core::Value, clp_core::Error> {
    |_| Err(clp_core::Error::Invalid("Índice variável".into()))
}

fn operand_valid(profile: &Profile, tags: &Tags, symbols: &Symbols, token: &str) -> bool {
    if resolve_with_symbols(profile, tags, symbols, token, &constant_read()).is_ok() {
        return true;
    }
    let Ok(Some((base, inner))) = indexed_parts(token) else {
        return false;
    };
    if !symbols.arrays.contains_key(base) {
        return false;
    }
    if parse_const_index(inner).is_some() {
        return true;
    }
    resolve_with_symbols(profile, tags, symbols, inner, &constant_read()).is_ok_and(|register| {
        matches!(
            register.area.kind(),
            clp_core::DataType::Int | clp_core::DataType::DInt
        )
    })
}

fn compile_error(error: Error) -> Option<Diagnostic> {
    match error {
        Error::Compile { rung, reason } => {
            Some(Diagnostic::error(Some(rung.saturating_sub(1)), reason))
        }
        Error::Syntax { line, reason } => {
            Some(Diagnostic::error(Some(line.saturating_sub(1)), reason))
        }
        Error::Tag(_) | Error::Export(_) => None,
        Error::Invalid(_) | Error::Profile(_) | Error::Core(_) => {
            Some(Diagnostic::error(None, error.to_string()))
        }
    }
}

/// Warnings that need a successfully compiled program: read/write balance of
/// every used address and declared tags that never appear in the diagram.
pub(crate) fn semantic_diagnostics(
    diagram: &Diagram,
    profile: &Profile,
    tags: &Tags,
    references: &CrossReference,
    symbols: &Symbols,
    internal: &InternalInstances,
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let used_tags = tag_usage(diagram, tags);
    for name in tags.keys() {
        if !used_tags.contains(name) {
            diagnostics.push(Diagnostic::warning(
                None,
                format!("Tag '{name}' sem uso no programa."),
            ));
        }
    }

    let labels = address_labels(profile, tags, symbols, internal);
    for (address, _) in references.iter() {
        let label = labels
            .get(&address)
            .cloned()
            .unwrap_or_else(|| profile.format(address));
        let reads = references.readers(address);
        let writes = references.writers(address);
        if !reads.is_empty()
            && writes.is_empty()
            && !matches!(address.area, Area::Input | Area::AnalogInput | Area::System)
        {
            diagnostics.push(Diagnostic::warning(
                reads.first().copied(),
                format!("{label} é lido mas nunca escrito."),
            ));
        }
        if !writes.is_empty()
            && reads.is_empty()
            && !matches!(
                address.area,
                Area::Output | Area::AnalogOutput | Area::TimerQ | Area::CounterQ
            )
        {
            diagnostics.push(Diagnostic::warning(
                writes.first().copied(),
                format!("{label} é escrito mas nunca lido."),
            ));
        }
    }
    sort(&mut diagnostics);
    diagnostics
}

fn address_labels(
    profile: &Profile,
    tags: &Tags,
    symbols: &Symbols,
    internal: &InternalInstances,
) -> BTreeMap<Address, String> {
    let mut labels = BTreeMap::new();
    for (address, label) in internal.iter() {
        labels.insert(address, label.to_owned());
    }
    for (name, token) in tags {
        if let Ok(address) = profile.address(token) {
            let key = instance(address);
            labels
                .entry(key)
                .or_insert_with(|| format!("{name} ({})", profile.format(key)));
        }
    }
    for (name, decl) in &symbols.arrays {
        for index in decl.indices() {
            if let Ok(address) = decl.address(i64::from(index)) {
                labels
                    .entry(address)
                    .or_insert_with(|| format!("{name}[{index}]"));
            }
        }
    }
    for (name, udt) in &symbols.udts {
        for (field, address) in &udt.fields {
            labels
                .entry(*address)
                .or_insert_with(|| format!("{name}.{field}"));
        }
    }
    labels
}

fn token_base(token: &str) -> &str {
    let end = token.find(['.', '[']).unwrap_or(token.len());
    &token[..end]
}

/// Tags are matched by name: `Tag`, `Tag.field` and `Tag[index]` use `Tag`.
fn tag_for_token<'a>(tags: &'a Tags, token: &str) -> Option<&'a str> {
    if let Some((key, _)) = tags.get_key_value(token) {
        return Some(key.as_str());
    }
    let base = token_base(token);
    if base.len() == token.len() {
        return None;
    }
    tags.get_key_value(base).map(|(key, _)| key.as_str())
}

/// Non-literal operands that name a tag, skipping flow names and the formal
/// pins of a function block definition (which are substituted at each USE).
fn tag_usage(diagram: &Diagram, tags: &Tags) -> BTreeSet<String> {
    let mut used = BTreeSet::new();
    let mut pins: BTreeSet<String> = BTreeSet::new();
    for rung in &diagram.rungs {
        if let [Element::Block { op, args }] = rung.elements.as_slice() {
            match op.as_str() {
                "FB" => {
                    pins = args.iter().skip(1).cloned().collect();
                    continue;
                }
                "SUBROUTINE" | "END" => {
                    pins.clear();
                    continue;
                }
                _ => {}
            }
        }
        walk_elements(&rung.elements, &mut |op, args| {
            for token in operands(op, args) {
                if literal(token).is_some() {
                    continue;
                }
                let base = token_base(token);
                if pins.contains(base) {
                    continue;
                }
                if let Some(name) = tag_for_token(tags, token) {
                    used.insert(name.to_string());
                }
                if let Ok(Some((_, inner))) = indexed_parts(token)
                    && parse_const_index(inner).is_none()
                    && let Some(name) = tag_for_token(tags, inner)
                {
                    used.insert(name.to_string());
                }
            }
        });
    }
    used
}

fn operands<'a>(op: &str, args: &'a [String]) -> &'a [String] {
    match op {
        "JMP" | "LABEL" | "CALL" | "RET" | "END" | "SUBROUTINE" | "FB" => &[],
        "USE" => args.get(2..).unwrap_or(&[]),
        _ => args,
    }
}

fn walk_elements(elements: &[Element], visit: &mut impl FnMut(&str, &[String])) {
    for element in elements {
        match element {
            Element::Block { op, args } => visit(op, args),
            Element::Parallel(paths) => {
                for path in paths {
                    walk_elements(path, visit);
                }
            }
        }
    }
}

struct Scope {
    pins: BTreeSet<String>,
    labels: BTreeSet<String>,
    jumps: Vec<(usize, String)>,
    fb: bool,
}

fn static_diagnostics(
    diagram: &Diagram,
    profile: &Profile,
    tags: &Tags,
    udts: &UdtDefs,
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let symbols = match crate::symbols(profile, tags, udts) {
        Ok(symbols) => symbols,
        Err(error) => {
            diagnostics.push(Diagnostic::error(None, error.to_string()));
            Symbols::default()
        }
    };
    for (name, text) in tags {
        if !identifier(name) || literal(name).is_some() || profile.address(name).is_ok() {
            diagnostics.push(Diagnostic::error(
                None,
                format!("Tag '{name}': nome reservado ou inválido"),
            ));
        } else if udts.contains_key(text.trim()) || text.to_ascii_uppercase().contains("ARRAY") {
            // Array and UDT declarations are validated together by `symbols`.
        } else if let Err(error) = profile.address(text) {
            diagnostics.push(Diagnostic::error(None, format!("Tag '{name}': {error}")));
        }
    }

    let used_tags = tag_usage(diagram, tags);
    for name in tags.keys() {
        if !used_tags.contains(name) {
            diagnostics.push(Diagnostic::warning(
                None,
                format!("Tag '{name}' sem uso no programa."),
            ));
        }
    }

    let subroutines: BTreeSet<String> = diagram
        .rungs
        .iter()
        .filter_map(|rung| match rung.elements.as_slice() {
            [Element::Block { op, args }] if op == "SUBROUTINE" => args.first().cloned(),
            _ => None,
        })
        .collect();

    let mut scopes = vec![Scope {
        pins: BTreeSet::new(),
        labels: BTreeSet::new(),
        jumps: vec![],
        fb: false,
    }];
    let mut current = 0usize;
    let mut calls: Vec<(usize, String)> = Vec::new();
    let mut coils: BTreeMap<Address, usize> = BTreeMap::new();

    for (source, rung) in diagram.rungs.iter().enumerate() {
        if let [Element::Block { op, args }] = rung.elements.as_slice() {
            match op.as_str() {
                "FB" | "SUBROUTINE" => {
                    if !profile.instructions.contains(op) {
                        diagnostics.push(Diagnostic::error(
                            Some(source),
                            format!("Instrução {op} não disponível no perfil {}", profile.name),
                        ));
                    }
                    if op == "FB" && args.len() < 2 {
                        diagnostics.push(Diagnostic::error(
                            Some(source),
                            match args.first() {
                                Some(name) => {
                                    format!("FB {name} precisa de pelo menos um parâmetro")
                                }
                                None => "FB precisa de pelo menos um parâmetro".into(),
                            },
                        ));
                    }
                    scopes.push(Scope {
                        pins: if op == "FB" {
                            args.iter().skip(1).cloned().collect()
                        } else {
                            BTreeSet::new()
                        },
                        labels: BTreeSet::new(),
                        jumps: vec![],
                        fb: op == "FB",
                    });
                    current = scopes.len() - 1;
                    continue;
                }
                "END" => {
                    if !profile.instructions.contains(op) {
                        diagnostics.push(Diagnostic::error(
                            Some(source),
                            format!("Instrução {op} não disponível no perfil {}", profile.name),
                        ));
                    }
                    current = 0;
                    continue;
                }
                "LABEL" => {
                    if !profile.instructions.contains(op) {
                        diagnostics.push(Diagnostic::error(
                            Some(source),
                            format!("Instrução {op} não disponível no perfil {}", profile.name),
                        ));
                    } else if let Some(name) = args.first()
                        && !scopes[current].labels.insert(name.clone())
                    {
                        diagnostics.push(Diagnostic::error(
                            Some(source),
                            format!("Rótulo duplicado: {name}"),
                        ));
                    }
                    continue;
                }
                _ => {}
            }
        }
        let pins = scopes[current].pins.clone();
        let in_fb = scopes[current].fb;
        walk_elements(&rung.elements, &mut |op, args| {
            if !profile.instructions.contains(op) {
                diagnostics.push(Diagnostic::error(
                    Some(source),
                    format!("Instrução {op} não disponível no perfil {}", profile.name),
                ));
                return;
            }
            match op {
                "JMP" => {
                    if let Some(target) = args.first() {
                        scopes[current].jumps.push((source, target.clone()));
                    }
                }
                "CALL" => {
                    if let Some(target) = args.first() {
                        calls.push((source, target.clone()));
                    }
                }
                "RET" => {
                    if current == 0 {
                        diagnostics.push(Diagnostic::error(
                            Some(source),
                            "RET só pode ser usado dentro de FB ou SUBROUTINE",
                        ));
                    }
                }
                "USE" if in_fb => {
                    diagnostics.push(Diagnostic::error(
                        Some(source),
                        "USE dentro de FB não é permitido",
                    ));
                }
                "COIL" | "NOT_COIL" => {
                    if let Some(token) = args.first()
                        && let Ok(address) =
                            resolve_with_symbols(profile, tags, &symbols, token, &constant_read())
                        && let Some(other) = coils.insert(address, source)
                    {
                        diagnostics.push(Diagnostic::warning(
                            Some(source),
                            format!(
                                "Bobina dupla em {} (redes {} e {}). Vale a última escrita.",
                                profile.format(address),
                                other + 1,
                                source + 1
                            ),
                        ));
                    }
                }
                _ => {}
            }
            for token in operands(op, args) {
                if literal(token).is_some() {
                    continue;
                }
                if matches!(op, "NO" | "NC")
                    && args.len() == 1
                    && profile
                        .timer_bit(token)
                        .is_some_and(|(_, bit)| bit == TimerBit::Timing)
                {
                    continue;
                }
                let base = token_base(token);
                if pins.contains(base) {
                    continue;
                }
                if op == "USE"
                    && !token.contains(['.', '['])
                    && tags
                        .get(token)
                        .is_some_and(|value| udts.contains_key(value.trim()))
                {
                    // A USE actual can be a whole UDT tag: the FB body appends the field.
                    continue;
                }
                if operand_valid(profile, tags, &symbols, token) {
                    continue;
                }
                if let Err(error) =
                    resolve_with_symbols(profile, tags, &symbols, token, &constant_read())
                {
                    let invalid_tag = tags.get(base).is_some_and(|value| {
                        profile.address(value).is_err() && !symbols.udts.contains_key(base)
                    });
                    if !invalid_tag {
                        diagnostics.push(Diagnostic::error(Some(source), error.to_string()));
                    }
                }
            }
        });
    }

    for scope in &scopes {
        for (rung, target) in &scope.jumps {
            if !scope.labels.contains(target) {
                diagnostics.push(Diagnostic::error(
                    Some(*rung),
                    format!("Salto JMP sem rótulo: {target}"),
                ));
            }
        }
    }
    for (rung, target) in &calls {
        if !subroutines.contains(target) {
            diagnostics.push(Diagnostic::error(
                Some(*rung),
                format!("Chamada CALL para sub-rotina inexistente: {target}"),
            ));
        }
    }
    sort(&mut diagnostics);
    diagnostics
}
