use crate::diagnostics::{Diagnostic, semantic_diagnostics, sort};
use crate::metrics::{ProgramMetrics, compute};
use crate::{Access, CrossReference, Diagram, Element, Error, Tags};
use clp_core::{Address, Network, Node, Operand, Operation, Program, Registry, Value};
use clp_profiles::Profile;
use std::collections::{BTreeMap, BTreeSet};

pub struct Compiled {
    pub program: Program,
    pub warnings: Vec<String>,
    pub addresses: BTreeSet<Address>,
    /// Rungs that read or write each address.
    pub references: CrossReference,
    /// Complexity and style metrics of the source diagram.
    pub metrics: ProgramMetrics,
    /// Errors and warnings from program verification, in stable order.
    /// The legacy `warnings` list keeps only duplicate-coil messages.
    pub diagnostics: Vec<Diagnostic>,
}

pub fn resolve(
    profile: &Profile,
    tags: &Tags,
    token: &str,
) -> Result<Address, clp_profiles::Error> {
    if let Some(addr) = tags.get(token) {
        return profile.address(addr);
    }
    if let Some((tag, field)) = token.split_once('.')
        && let Some(base) = tags.get(tag)
    {
        return profile.address(&format!("{base}.{field}"));
    }
    profile.address(token)
}

pub fn literal(token: &str) -> Option<Value> {
    let upper = token.to_ascii_uppercase();
    let (prefix, value) = upper.split_once('#').unwrap_or(("", &upper));
    match prefix {
        "" | "BOOL" if value == "TRUE" => Some(Value::Bool(true)),
        "" | "BOOL" if value == "FALSE" => Some(Value::Bool(false)),
        "DINT" => value.parse().ok().map(Value::DInt),
        "REAL" | "" if prefix == "REAL" || value.contains(['.', 'E']) => value
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .map(Value::Real),
        "INT" | "" => value.parse().ok().map(Value::Int),
        "TIME" | "T" => {
            let (digits, multiplier) = if let Some(d) = value.strip_suffix("MS") {
                (d, 1)
            } else if let Some(d) = value.strip_suffix('S') {
                (d, 1000)
            } else if let Some(d) = value.strip_suffix('M') {
                (d, 60000)
            } else {
                (value, 1)
            };
            digits
                .parse::<u64>()
                .ok()?
                .checked_mul(multiplier)
                .map(Value::Time)
        }
        _ => None,
    }
}

pub fn compile(diagram: &Diagram, profile: &Profile, tags: &Tags) -> Result<Compiled, Error> {
    compile_with(diagram, profile, tags, &Registry::standard())
}

pub fn compile_with(
    diagram: &Diagram,
    profile: &Profile,
    tags: &Tags,
    registry: &Registry,
) -> Result<Compiled, Error> {
    let mut compiler = Compiler {
        profile,
        tags,
        registry,
        warnings: vec![],
        addresses: BTreeSet::new(),
        references: CrossReference::default(),
        coils: BTreeMap::new(),
        diagnostics: vec![],
        rung: 0,
        target: None,
        instances: BTreeSet::new(),
    };
    for (name, text) in tags {
        if !identifier(name) || literal(name).is_some() || profile.address(name).is_ok() {
            return Err(Error::Tag(format!("nome reservado ou inválido '{name}'")));
        }
        compiler.addresses.insert(
            profile
                .address(text)
                .map_err(|e| Error::Tag(format!("{name}: {e}")))?,
        );
    }
    let plan = crate::control::Plan::build(diagram, profile)?;
    let mut networks = Vec::new();
    for rung in plan.rows {
        let source = rung.source;
        compiler.target = rung.target;
        compiler.rung = source + 1;
        let nodes = compiler.series(&rung.elements, 0)?;
        networks.push(Network {
            nodes,
            source,
            powered: false,
            visited: false,
        });
    }
    let mut diagnostics = compiler.diagnostics;
    diagnostics.extend(semantic_diagnostics(
        diagram,
        profile,
        tags,
        &compiler.references,
    ));
    sort(&mut diagnostics);
    Ok(Compiled {
        program: Program {
            main_len: plan.main_len,
            networks,
        },
        warnings: compiler.warnings,
        addresses: compiler.addresses,
        references: compiler.references,
        metrics: compute(diagram, profile, tags),
        diagnostics,
    })
}

pub(super) fn identifier(s: &str) -> bool {
    s.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_alphanumeric() || c == '_')
}

struct Compiler<'a> {
    profile: &'a Profile,
    tags: &'a Tags,
    registry: &'a Registry,
    warnings: Vec<String>,
    addresses: BTreeSet<Address>,
    references: CrossReference,
    coils: BTreeMap<Address, usize>,
    diagnostics: Vec<Diagnostic>,
    rung: usize,
    target: Option<usize>,
    instances: BTreeSet<Address>,
}

impl Compiler<'_> {
    fn error(&self, reason: impl ToString) -> Error {
        Error::Compile {
            rung: self.rung,
            reason: reason.to_string(),
        }
    }

    fn series(&mut self, elements: &[Element], depth: usize) -> Result<Vec<Node>, Error> {
        if depth > 32 {
            return Err(self.error("Profundidade de ramos excedida"));
        }
        elements
            .iter()
            .map(|el| {
                let op = match el {
                    Element::Parallel(paths) => {
                        if paths.len() < 2 || paths.iter().any(Vec::is_empty) {
                            return Err(
                                self.error("São necessários pelo menos dois ramos preenchidos")
                            );
                        }
                        Operation::Parallel(
                            paths
                                .iter()
                                .map(|p| self.series(p, depth + 1))
                                .collect::<Result<_, Error>>()?,
                        )
                    }
                    Element::Block { op, args } => self.block(op, args)?,
                };
                Ok(Node::new(op))
            })
            .collect()
    }

    fn block(&mut self, op: &str, args: &[String]) -> Result<Operation, Error> {
        let mut operands = Vec::new();
        if matches!(op, "JMP" | "CALL")
            && let Some(target) = self.target
        {
            operands.push(Operand::Target(target));
        }
        for token in args {
            if let Some(value) = literal(token) {
                operands.push(Operand::Literal(value));
            } else {
                let addr = resolve(self.profile, self.tags, token).map_err(|e| self.error(e))?;
                self.addresses.insert(addr);
                operands.push(Operand::Ref(addr));
            }
        }
        let block = self
            .registry
            .create(op, &operands)
            .map_err(|e| self.error(format!("{op}: {e}")))?;
        let written = block.writes();
        for &addr in &written {
            self.references.insert(addr, self.rung - 1, Access::Write);
        }
        for operand in &operands {
            if let Operand::Ref(addr) = *operand {
                // A written address that appears again among the operands,
                // as in ADD(MW0, 1, MW0), is also read.
                let uses = operands.iter().filter(|o| **o == *operand).count();
                if !written.contains(&addr) || uses > 1 {
                    self.references.insert(addr, self.rung - 1, Access::Read);
                }
            }
        }
        if matches!(
            op,
            "TON" | "TOF" | "TP" | "RTO" | "TONR" | "CTU" | "CTD" | "CTUD"
        ) && let Some(Operand::Ref(addr)) = operands.first()
            && !self.instances.insert(*addr)
        {
            return Err(self.error(format!(
                "Instância {} já usada em outra instrução",
                self.profile.format(*addr)
            )));
        }
        if matches!(op, "COIL" | "NOT_COIL")
            && let Some(Operand::Ref(addr)) = operands.first()
            && let Some(other) = self.coils.insert(*addr, self.rung)
        {
            let message = format!(
                "Bobina dupla em {} (redes {other} e {}). Vale a última escrita.",
                self.profile.format(*addr),
                self.rung
            );
            self.warnings.push(message.clone());
            self.diagnostics
                .push(Diagnostic::warning(Some(self.rung - 1), message));
        }
        Ok(Operation::Block(block))
    }
}
