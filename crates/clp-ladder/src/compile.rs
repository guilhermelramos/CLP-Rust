use crate::arrays::{ArrayDecl, arrays, indexed_parts, parse_const_index};
use crate::diagnostics::{Diagnostic, semantic_diagnostics, sort};
use crate::metrics::{ProgramMetrics, compute};
use crate::{Access, CrossReference, Diagram, Element, Error, Tags};
use clp_core::{
    Address, ArrayAccess, ArrayIndex, DataType, Network, Node, Operand, Operation, Program,
    Registry, Value,
};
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
    /// Arrays declared in the tag map, with resolved base addresses.
    pub arrays: BTreeMap<String, ArrayDecl>,
}

fn resolve_scalar(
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

/// Resolve a scalar operand or an array element with a constant index.
pub fn resolve(profile: &Profile, tags: &Tags, token: &str) -> Result<Address, Error> {
    resolve_with_index(profile, tags, token, &|_| {
        Err(clp_core::Error::Invalid(
            "Índice variável precisa do estado do CLP".into(),
        ))
    })
}

/// Resolve an observed operand, reading a variable array index from the PLC
/// image through `read`. Used by monitoring without changing the scan.
pub fn resolve_with_index(
    profile: &Profile,
    tags: &Tags,
    token: &str,
    read: &impl Fn(Address) -> Result<Value, clp_core::Error>,
) -> Result<Address, Error> {
    if let Some((base, inner)) = indexed_parts(token)? {
        let declarations = arrays(profile, tags)?;
        let Some(decl) = declarations.get(base) else {
            return Err(Error::Invalid(format!("'{base}' não é um array declarado")));
        };
        if let Some(index) = parse_const_index(inner) {
            return Ok(decl.address(index)?);
        }
        let register = resolve_scalar(profile, tags, inner)?;
        let kind = register.area.kind();
        if !matches!(kind, DataType::Int | DataType::DInt) {
            return Err(Error::Invalid(format!(
                "Índice de array precisa ser INT ou DINT, não {kind:?}"
            )));
        }
        let index = match read(register)? {
            Value::Int(v) => i64::from(v),
            Value::DInt(v) => i64::from(v),
            other => {
                return Err(Error::Invalid(format!(
                    "Índice de array precisa ser INT ou DINT, não {:?}",
                    other.kind()
                )));
            }
        };
        return Ok(decl.address(index)?);
    }
    Ok(resolve_scalar(profile, tags, token)?)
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
    let declarations = arrays(profile, tags)?;
    let mut compiler = Compiler {
        profile,
        tags,
        registry,
        arrays: declarations,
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
        if let Some(decl) = compiler.arrays.get(name) {
            compiler.addresses.extend(decl.addresses());
        } else {
            compiler.addresses.insert(
                profile
                    .address(text)
                    .map_err(|e| Error::Tag(format!("{name}: {e}")))?,
            );
        }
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
        arrays: compiler.arrays,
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
    arrays: BTreeMap<String, ArrayDecl>,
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
                operands.push(self.operand(token)?);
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
            match *operand {
                Operand::Ref(addr) => {
                    // A written address that appears again among the operands,
                    // as in ADD(MW0, 1, MW0), is also read.
                    let uses = operands.iter().filter(|o| **o == *operand).count();
                    if !written.contains(&addr) || uses > 1 {
                        self.references.insert(addr, self.rung - 1, Access::Read);
                    }
                }
                Operand::Array(access) => {
                    if let clp_core::ArrayIndex::Ref(register) = access.index {
                        self.references
                            .insert(register, self.rung - 1, Access::Read);
                        self.addresses.insert(register);
                    }
                    let uses = operands.iter().filter(|o| **o == *operand).count();
                    for addr in operand.addresses() {
                        if !(written.contains(&addr) && uses == 1) {
                            self.references.insert(addr, self.rung - 1, Access::Read);
                        }
                    }
                }
                _ => {}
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
            && let Some(operand) = operands.first()
        {
            let addresses = operand.addresses();
            if addresses.len() == 1 && operand.index_register().is_none() {
                let addr = addresses[0];
                if let Some(other) = self.coils.insert(addr, self.rung) {
                    let message = format!(
                        "Bobina dupla em {} (redes {other} e {}). Vale a última escrita.",
                        self.profile.format(addr),
                        self.rung
                    );
                    self.warnings.push(message.clone());
                    self.diagnostics
                        .push(Diagnostic::warning(Some(self.rung - 1), message));
                }
            }
        }
        Ok(Operation::Block(block))
    }

    fn operand(&mut self, token: &str) -> Result<Operand, Error> {
        if let Some((base, inner)) = indexed_parts(token).map_err(|e| self.error(e))? {
            let Some(decl) = self.arrays.get(base).cloned() else {
                return Err(self.error(format!("'{base}' não é um array declarado")));
            };
            let index = if let Some(value) = parse_const_index(inner) {
                ArrayIndex::Const(value)
            } else {
                let register =
                    resolve_scalar(self.profile, self.tags, inner).map_err(|e| self.error(e))?;
                let kind = register.area.kind();
                if !matches!(kind, DataType::Int | DataType::DInt) {
                    return Err(self.error(format!(
                        "Índice de array precisa ser INT ou DINT, não {kind:?}"
                    )));
                }
                self.addresses.insert(register);
                ArrayIndex::Ref(register)
            };
            let operand = Operand::Array(ArrayAccess {
                base: decl.base,
                low: decl.low,
                high: decl.high,
                index,
            });
            for addr in operand.addresses() {
                self.addresses.insert(addr);
            }
            if let Some(register) = operand.index_register() {
                self.addresses.insert(register);
            }
            return Ok(operand);
        }
        if self.arrays.contains_key(token) {
            return Err(self.error(format!("Array {token} precisa de um índice")));
        }
        let addr = resolve_scalar(self.profile, self.tags, token).map_err(|e| self.error(e))?;
        self.addresses.insert(addr);
        Ok(Operand::Ref(addr))
    }
}
