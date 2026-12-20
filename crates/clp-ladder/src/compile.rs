use crate::arrays::{ArrayDecl, Symbols, indexed_parts, parse_const_index, symbols};
use crate::control::HiddenSlots;
use crate::diagnostics::{Diagnostic, semantic_diagnostics, sort};
use crate::metrics::{ProgramMetrics, compute};
use crate::pou::{BoundVar, PouType};
use crate::udts::{UdtDecl, UdtDefs};
use crate::{Access, CrossReference, Diagram, Element, Error, InternalInstances, Tags};
use clp_core::{
    Address, Area, ArrayAccess, ArrayIndex, DataType, Layout, Network, Node, Operand, Operation,
    Program, Registry, Value,
};
use clp_profiles::{Profile, TimerBit};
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
    /// UDT tags declared in the tag map, with resolved field addresses.
    pub udts: BTreeMap<String, UdtDecl>,
    /// Hidden timer/counter instances owned by used function blocks, keyed by readable labels.
    pub internal_instances: InternalInstances,
    /// Memory layout needed by the compiled program, expanded for hidden POU
    /// instance data and scratch cells when present.
    pub layout: Layout,
}

fn undeclared_tag_message(tag: &str) -> String {
    format!("Tag '{tag}' não declarada: operando inválido. Declare a tag na tabela de tags.")
}

fn undeclared_tag_name<'a>(profile: &Profile, token: &'a str) -> Option<&'a str> {
    if profile.is_address_like(token) || !token.split('.').all(identifier) {
        return None;
    }
    token.split('.').next()
}

fn resolve_scalar_with(
    profile: &Profile,
    tags: &Tags,
    symbols: &Symbols,
    token: &str,
) -> Result<Address, Error> {
    if let Some(value) = tags.get(token) {
        if symbols.arrays.contains_key(token) {
            return Err(Error::Invalid(format!(
                "Array {token} precisa de um índice"
            )));
        }
        if symbols.udts.contains_key(token) {
            return Err(Error::Invalid(format!(
                "UDT {token} precisa de um campo (ex.: {token}.Campo)"
            )));
        }
        return Ok(profile.address(value)?);
    }
    if let Some((tag, field)) = token.split_once('.') {
        if let Some(udt) = symbols.udts.get(tag) {
            return udt.fields.get(field).copied().ok_or_else(|| {
                Error::Invalid(format!(
                    "Campo '{field}' não existe no UDT de {tag} ({})",
                    udt.type_name
                ))
            });
        }
        if let Some(base) = tags.get(tag) {
            return Ok(profile.address(&format!("{base}.{field}"))?);
        }
    }
    if let Some(tag) = undeclared_tag_name(profile, token) {
        return Err(Error::Invalid(undeclared_tag_message(tag)));
    }
    Ok(profile.address(token)?)
}

pub(crate) fn resolve_with_symbols(
    profile: &Profile,
    tags: &Tags,
    symbols: &Symbols,
    token: &str,
    read: &impl Fn(Address) -> Result<Value, clp_core::Error>,
) -> Result<Address, Error> {
    if let Some((base, inner)) = indexed_parts(token)? {
        let Some(decl) = symbols.arrays.get(base) else {
            return Err(Error::Invalid(format!("'{base}' não é um array declarado")));
        };
        if let Some(index) = parse_const_index(inner) {
            return Ok(decl.address(index)?);
        }
        let register = resolve_scalar_with(profile, tags, symbols, inner)?;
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
    resolve_scalar_with(profile, tags, symbols, token)
}

/// Resolve a scalar operand, UDT field or array element with a constant index.
pub fn resolve(profile: &Profile, tags: &Tags, token: &str) -> Result<Address, Error> {
    resolve_typed(profile, tags, &UdtDefs::new(), token)
}

/// Resolve an operand using the project's UDT definitions.
pub fn resolve_typed(
    profile: &Profile,
    tags: &Tags,
    udts: &UdtDefs,
    token: &str,
) -> Result<Address, Error> {
    resolve_typed_with_index(profile, tags, udts, token, &|_| {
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
    resolve_typed_with_index(profile, tags, &UdtDefs::new(), token, read)
}

/// Like [`resolve_with_index`], also resolving UDT fields from `udts`.
pub fn resolve_typed_with_index(
    profile: &Profile,
    tags: &Tags,
    udts: &UdtDefs,
    token: &str,
    read: &impl Fn(Address) -> Result<Value, clp_core::Error>,
) -> Result<Address, Error> {
    let symbols = symbols(profile, tags, udts)?;
    resolve_with_symbols(profile, tags, &symbols, token, read)
}

fn bound_address(
    bounds: &BTreeMap<String, BoundVar>,
    token: &str,
) -> Result<Option<Address>, Error> {
    if let Some(var) = bounds.get(token) {
        return Ok(Some(var.address));
    }
    let Some((base, field)) = token.split_once('.') else {
        return Ok(None);
    };
    let Some(var) = bounds.get(base) else {
        return Ok(None);
    };
    let suffix = field.to_ascii_uppercase();
    let area = match &var.ty {
        ty if ty.is_timer() => match suffix.as_str() {
            "Q" => Some(Area::TimerQ),
            "IN" | "EN" => Some(Area::TimerIn),
            "PT" | "PRE" => Some(Area::TimerPt),
            "ET" | "ACC" => Some(Area::TimerEt),
            "DN" => Some(Area::TimerQ),
            _ => None,
        },
        ty if ty.is_counter() => match suffix.as_str() {
            "Q" | "QU" => Some(Area::CounterQ),
            "CV" => Some(Area::CounterCv),
            "QD" => Some(Area::CounterDown),
            _ => None,
        },
        ty if ty.is_edge() => match suffix.as_str() {
            "Q" => Some(var.address.area),
            _ => None,
        },
        ty if ty.is_latch() => match suffix.as_str() {
            "Q1" => Some(var.address.area),
            _ => None,
        },
        _ => None,
    };
    match area {
        Some(area) => Ok(Some(Address::new(area, var.address.index))),
        None if matches!(var.ty, PouType::Named(_)) => Ok(None),
        None => Err(Error::Invalid(format!(
            "Variável '{}' ({}) não tem o campo '{}'",
            base, var.ty, field
        ))),
    }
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
    compile_full(
        diagram,
        profile,
        tags,
        &UdtDefs::new(),
        &Registry::standard(),
    )
}

pub fn compile_with(
    diagram: &Diagram,
    profile: &Profile,
    tags: &Tags,
    registry: &Registry,
) -> Result<Compiled, Error> {
    compile_full(diagram, profile, tags, &UdtDefs::new(), registry)
}

/// Compile with a project's UDT definitions, using the standard registry.
pub fn compile_with_udts(
    diagram: &Diagram,
    profile: &Profile,
    tags: &Tags,
    udts: &UdtDefs,
) -> Result<Compiled, Error> {
    compile_full(diagram, profile, tags, udts, &Registry::standard())
}

fn compile_full(
    diagram: &Diagram,
    profile: &Profile,
    tags: &Tags,
    udts: &UdtDefs,
    registry: &Registry,
) -> Result<Compiled, Error> {
    let mut slots = HiddenSlots::new(profile);
    compile_with_context(
        diagram,
        profile,
        tags,
        udts,
        registry,
        &mut slots,
        &BTreeMap::new(),
        &BTreeMap::new(),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn compile_with_context(
    diagram: &Diagram,
    profile: &Profile,
    tags: &Tags,
    udts: &UdtDefs,
    registry: &Registry,
    slots: &mut HiddenSlots,
    bounds: &BTreeMap<String, BoundVar>,
    tokens: &BTreeMap<String, Address>,
) -> Result<Compiled, Error> {
    let symbols = symbols(profile, tags, udts)?;
    let metrics = compute(diagram, profile, tags, &symbols);
    let mut compiler = Compiler {
        profile,
        tags,
        registry,
        arrays: symbols.arrays.clone(),
        udts: symbols.udts.clone(),
        warnings: vec![],
        addresses: BTreeSet::new(),
        references: CrossReference::default(),
        coils: BTreeMap::new(),
        diagnostics: vec![],
        rung: 0,
        target: None,
        instances: BTreeSet::new(),
        internal: InternalInstances::default(),
        bounds: bounds.clone(),
        tokens: tokens.clone(),
    };
    for (name, text) in tags {
        if !identifier(name) || literal(name).is_some() || profile.address(name).is_ok() {
            return Err(Error::Tag(format!("nome reservado ou inválido '{name}'")));
        }
        if let Some(decl) = compiler.arrays.get(name) {
            compiler.addresses.extend(decl.addresses());
        } else if let Some(udt) = compiler.udts.get(name) {
            compiler.addresses.extend(udt.addresses());
        } else {
            compiler
                .addresses
                .insert(profile.address(text).map_err(|e| {
                    let trimmed = text.trim();
                    if identifier(trimmed) {
                        Error::Tag(format!("{name}: tipo UDT '{trimmed}' não definido"))
                    } else {
                        Error::Tag(format!("{name}: {e}"))
                    }
                })?);
        }
    }
    let plan = crate::control::Plan::build_with_slots(diagram, profile, slots)?;
    let internal_instances = plan.internal.clone();
    compiler.internal = internal_instances.clone();
    for block in &plan.unused_blocks {
        compiler.validate_unused_block(block)?;
    }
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
        &symbols,
        &internal_instances,
    ));
    sort(&mut diagnostics);
    Ok(Compiled {
        program: Program {
            main_len: plan.main_len,
            networks,
            routines: plan.routines,
        },
        warnings: compiler.warnings,
        addresses: compiler.addresses,
        references: compiler.references,
        metrics,
        diagnostics,
        arrays: compiler.arrays,
        udts: compiler.udts,
        internal_instances,
        layout: profile.memory.clone(),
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
    udts: BTreeMap<String, UdtDecl>,
    warnings: Vec<String>,
    addresses: BTreeSet<Address>,
    references: CrossReference,
    coils: BTreeMap<Address, usize>,
    diagnostics: Vec<Diagnostic>,
    rung: usize,
    target: Option<usize>,
    instances: BTreeSet<Address>,
    internal: InternalInstances,
    bounds: BTreeMap<String, BoundVar>,
    tokens: BTreeMap<String, Address>,
}

const DEFAULT_ORDER: [Area; 7] = [
    Area::Real,
    Area::Output,
    Area::Word,
    Area::DWord,
    Area::Time,
    Area::TimerQ,
    Area::CounterQ,
];

const ORDINARY_MASK: u8 = 0b0001_1111;
const INDEX_MASK: u8 = 0b0000_0110;
const TIMER_MASK: u8 = 0b0010_0000;
const COUNTER_MASK: u8 = 0b0100_0000;

const LOCAL_STEP_LIMIT: usize = 16_384;
const TOTAL_LOCAL_LIMIT: usize = 131_072;
const COMPONENT_STEP_LIMIT: usize = 32_768;
const TOTAL_STEP_LIMIT: usize = 131_072;

fn area_bit(area: Area) -> u8 {
    match area {
        Area::Output => 1 << 0,
        Area::Word => 1 << 1,
        Area::DWord => 1 << 2,
        Area::Real => 1 << 3,
        Area::Time => 1 << 4,
        Area::TimerQ => 1 << 5,
        Area::CounterQ => 1 << 6,
        _ => 0,
    }
}

#[derive(Clone, Copy)]
enum IndexSlot {
    Const(i64),
    Fixed(Address),
    Sym(usize),
}

#[derive(Clone, Copy)]
enum Slot {
    Fixed(Operand),
    Sym(usize),
    GlobalArray {
        base: Address,
        low: i32,
        high: i32,
        index: IndexSlot,
    },
    PinArray {
        elem: usize,
        index: IndexSlot,
    },
}

struct PreparedElement<'a> {
    source: usize,
    op: &'a str,
    slots: Vec<Slot>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum SymKey {
    Value(String),
    Element(String),
}

struct SymInfo {
    special_allowed: bool,
    indexed: bool,
    special: Option<u8>,
    invalid: bool,
}

impl SymInfo {
    fn domain(&self) -> u8 {
        if self.invalid || (self.indexed && self.special.is_some()) {
            0
        } else if let Some(special) = self.special {
            special
        } else if self.indexed {
            INDEX_MASK
        } else {
            ORDINARY_MASK
        }
    }
}

#[derive(Default)]
struct SymbolTable {
    ids: BTreeMap<SymKey, usize>,
    symbols: Vec<SymInfo>,
}

impl SymbolTable {
    fn value(&mut self, path: &str, pins: &[String]) -> usize {
        let direct = !path.contains('.') && pins.iter().any(|pin| pin == path);
        self.entry(SymKey::Value(path.to_string()), direct)
    }

    fn element(&mut self, path: &str) -> usize {
        self.entry(SymKey::Element(path.to_string()), false)
    }

    fn entry(&mut self, key: SymKey, special_allowed: bool) -> usize {
        if let Some(&id) = self.ids.get(&key) {
            return id;
        }
        let id = self.symbols.len();
        self.symbols.push(SymInfo {
            special_allowed,
            indexed: false,
            special: None,
            invalid: false,
        });
        self.ids.insert(key, id);
        id
    }

    fn mark_indexed(&mut self, id: usize) {
        if let Some(symbol) = self.symbols.get_mut(id) {
            symbol.indexed = true;
        }
    }

    fn require_special(&mut self, id: usize, mask: u8) {
        let Some(symbol) = self.symbols.get_mut(id) else {
            return;
        };
        if !symbol.special_allowed {
            symbol.invalid = true;
            return;
        }
        symbol.special = Some(match symbol.special {
            Some(current) => current & mask,
            None => mask,
        });
    }
}

fn token_prefix(token: &str) -> &str {
    let end = token.find(['.', '[']).unwrap_or(token.len());
    &token[..end]
}

fn is_pin_path(token: &str, pins: &[String]) -> bool {
    let base = token_prefix(token);
    pins.iter().any(|pin| pin == base)
}

fn is_timer(op: &str) -> bool {
    matches!(op, "TON" | "TOF" | "TP" | "RTO" | "TONR")
}

fn is_counter(op: &str) -> bool {
    matches!(op, "CTU" | "CTD" | "CTUD")
}

struct Collector<'d, 'c> {
    scratch: Compiler<'c>,
    symbols: SymbolTable,
    elements: Vec<PreparedElement<'d>>,
}

impl<'d, 'c> Collector<'d, 'c> {
    fn index_slot(&mut self, inner: &str, pins: &[String]) -> Result<IndexSlot, Error> {
        if let Some(value) = parse_const_index(inner) {
            return Ok(IndexSlot::Const(value));
        }
        if is_pin_path(inner, pins) {
            let id = self.symbols.value(inner, pins);
            self.symbols.mark_indexed(id);
            return Ok(IndexSlot::Sym(id));
        }
        let register = self.scratch.scalar(inner)?;
        let kind = register.area.kind();
        if !matches!(kind, DataType::Int | DataType::DInt) {
            return Err(self.scratch.error(format!(
                "Índice de array precisa ser INT ou DINT, não {kind:?}"
            )));
        }
        Ok(IndexSlot::Fixed(register))
    }

    fn parse_arg(&mut self, arg: &str, pins: &[String]) -> Result<Slot, Error> {
        if let Some(value) = literal(arg) {
            return Ok(Slot::Fixed(Operand::Literal(value)));
        }
        if is_pin_path(arg, pins) {
            let indexed = indexed_parts(arg).map_err(|error| self.scratch.error(error))?;
            if let Some((base, inner)) = indexed {
                let elem = self.symbols.element(base);
                let index = self.index_slot(inner, pins)?;
                return Ok(Slot::PinArray { elem, index });
            }
            let id = self.symbols.value(arg, pins);
            return Ok(Slot::Sym(id));
        }
        let indexed = indexed_parts(arg).map_err(|error| self.scratch.error(error))?;
        if let Some((base, inner)) = indexed {
            let decl = self
                .scratch
                .arrays
                .get(base)
                .map(|decl| (decl.base, decl.low, decl.high));
            if let Some((base_addr, low, high)) = decl
                && is_pin_path(inner, pins)
            {
                let id = self.symbols.value(inner, pins);
                self.symbols.mark_indexed(id);
                return Ok(Slot::GlobalArray {
                    base: base_addr,
                    low,
                    high,
                    index: IndexSlot::Sym(id),
                });
            }
        }
        Ok(Slot::Fixed(self.scratch.operand(arg)?))
    }

    fn collect(
        &mut self,
        elements: &'d [Element],
        source: usize,
        pins: &[String],
    ) -> Result<(), Error> {
        for element in elements {
            match element {
                Element::Parallel(paths) => {
                    for path in paths {
                        self.collect(path, source, pins)?;
                    }
                }
                Element::Block { op, args } => {
                    self.scratch.rung = source + 1;
                    if matches!(
                        op.as_str(),
                        "JMP" | "CALL" | "RET" | "LABEL" | "USE" | "FB" | "SUBROUTINE" | "END"
                    ) {
                        continue;
                    }
                    let mut slots = Vec::with_capacity(args.len());
                    for arg in args {
                        slots.push(self.parse_arg(arg, pins)?);
                    }
                    if (is_timer(op) || is_counter(op))
                        && let Some(&Slot::Sym(id)) = slots.first()
                    {
                        self.symbols.require_special(
                            id,
                            if is_timer(op) {
                                TIMER_MASK
                            } else {
                                COUNTER_MASK
                            },
                        );
                    }
                    self.elements.push(PreparedElement { source, op, slots });
                }
            }
        }
        Ok(())
    }
}

fn candidate_order(slots: &[Slot]) -> Vec<Area> {
    let mut hints = Vec::new();
    for slot in slots {
        if let Slot::Fixed(operand) = slot
            && let Ok(kind) = operand.kind()
            && !hints.contains(&kind)
        {
            hints.push(kind);
        }
    }
    let mut order = Vec::with_capacity(DEFAULT_ORDER.len());
    for kind in hints {
        for area in DEFAULT_ORDER {
            if area.kind() == kind && !order.contains(&area) {
                order.push(area);
            }
        }
    }
    for area in DEFAULT_ORDER {
        if !order.contains(&area) {
            order.push(area);
        }
    }
    order
}

fn element_variables(element: &PreparedElement<'_>) -> Vec<usize> {
    let mut vars = Vec::new();
    for slot in &element.slots {
        match *slot {
            Slot::Fixed(_) => {}
            Slot::Sym(id) => push_unique(&mut vars, id),
            Slot::PinArray { elem, index } => {
                push_unique(&mut vars, elem);
                if let IndexSlot::Sym(id) = index {
                    push_unique(&mut vars, id);
                }
            }
            Slot::GlobalArray { index, .. } => {
                if let IndexSlot::Sym(id) = index {
                    push_unique(&mut vars, id);
                }
            }
        }
    }
    vars
}

fn push_unique(values: &mut Vec<usize>, value: usize) {
    if !values.contains(&value) {
        values.push(value);
    }
}

fn find_root(parent: &mut [usize], mut value: usize) -> usize {
    while parent[value] != value {
        let next = parent[value];
        parent[value] = parent[next];
        value = parent[value];
    }
    value
}

fn join(parent: &mut [usize], left: usize, right: usize) {
    let left = find_root(parent, left);
    let right = find_root(parent, right);
    if left != right {
        parent[right] = left;
    }
}

fn index_operand(index: IndexSlot, assignment: &[Option<Area>]) -> ArrayIndex {
    match index {
        IndexSlot::Const(value) => ArrayIndex::Const(value),
        IndexSlot::Fixed(address) => ArrayIndex::Ref(address),
        IndexSlot::Sym(id) => {
            let area = assigned_area(assignment, id, Area::Word);
            ArrayIndex::Ref(Address::new(area, 1_000_000 + id))
        }
    }
}

fn assigned_area(assignment: &[Option<Area>], id: usize, fallback: Area) -> Area {
    assignment.get(id).copied().flatten().unwrap_or(fallback)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SearchOutcome {
    Solved,
    Unsat,
    Limit,
}

struct ElementPlan {
    element: usize,
    vars: Vec<usize>,
    choices: Vec<Vec<Area>>,
}

impl Compiler<'_> {
    fn error(&self, reason: impl ToString) -> Error {
        Error::Compile {
            rung: self.rung,
            reason: reason.to_string(),
        }
    }

    fn validator(&self) -> Compiler<'_> {
        Compiler {
            profile: self.profile,
            tags: self.tags,
            registry: self.registry,
            arrays: self.arrays.clone(),
            udts: self.udts.clone(),
            warnings: vec![],
            addresses: BTreeSet::new(),
            references: CrossReference::default(),
            coils: BTreeMap::new(),
            diagnostics: vec![],
            rung: 0,
            target: None,
            instances: BTreeSet::new(),
            internal: self.internal.clone(),
            bounds: self.bounds.clone(),
            tokens: self.tokens.clone(),
        }
    }

    fn label(&self, address: Address) -> String {
        self.internal
            .label(address)
            .unwrap_or_else(|| self.profile.format(address))
    }

    fn check_prepared(
        &self,
        element: &PreparedElement<'_>,
        assignment: &[Option<Area>],
    ) -> Result<(), Error> {
        let mut operands = Vec::with_capacity(element.slots.len());
        for slot in &element.slots {
            match *slot {
                Slot::Fixed(operand) => operands.push(operand),
                Slot::Sym(id) => {
                    let area = assigned_area(assignment, id, Area::Output);
                    operands.push(Operand::Ref(Address::new(area, 1_000_000 + id)));
                }
                Slot::GlobalArray {
                    base,
                    low,
                    high,
                    index,
                } => {
                    operands.push(Operand::Array(ArrayAccess {
                        base,
                        low,
                        high,
                        index: index_operand(index, assignment),
                    }));
                }
                Slot::PinArray { elem, index } => {
                    let area = assigned_area(assignment, elem, Area::Output);
                    operands.push(Operand::Array(ArrayAccess {
                        base: Address::new(area, 1_000_000 + elem),
                        low: 0,
                        high: 0,
                        index: index_operand(index, assignment),
                    }));
                }
            }
        }
        self.registry
            .create(element.op, &operands)
            .map_err(|error| Error::Compile {
                rung: element.source + 1,
                reason: format!("{}: {error}", element.op),
            })?;
        Ok(())
    }

    fn search_local(
        &self,
        element: &PreparedElement<'_>,
        plan: &ElementPlan,
        depth: usize,
        assignment: &mut [Option<Area>],
        first_error: &mut Option<Error>,
        steps: &mut usize,
    ) -> SearchOutcome {
        if depth == plan.vars.len() {
            if *steps == 0 {
                return SearchOutcome::Limit;
            }
            *steps -= 1;
            return match self.check_prepared(element, assignment) {
                Ok(()) => SearchOutcome::Solved,
                Err(error) => {
                    if first_error.is_none() {
                        *first_error = Some(error);
                    }
                    SearchOutcome::Unsat
                }
            };
        }
        let id = plan.vars[depth];
        for &area in &plan.choices[depth] {
            assignment[id] = Some(area);
            let outcome =
                self.search_local(element, plan, depth + 1, assignment, first_error, steps);
            assignment[id] = None;
            match outcome {
                SearchOutcome::Solved | SearchOutcome::Limit => return outcome,
                SearchOutcome::Unsat => {}
            }
        }
        SearchOutcome::Unsat
    }

    #[allow(clippy::too_many_arguments)]
    fn assign_component(
        &self,
        prepared: &[PreparedElement<'_>],
        plans: &[ElementPlan],
        group: &[usize],
        position: usize,
        element: &PreparedElement<'_>,
        unassigned: &[(usize, &[Area])],
        depth: usize,
        assignment: &mut [Option<Area>],
        first_error: &mut Option<Error>,
        steps: &mut usize,
    ) -> SearchOutcome {
        if depth == unassigned.len() {
            if *steps == 0 {
                return SearchOutcome::Limit;
            }
            *steps -= 1;
            return match self.check_prepared(element, assignment) {
                Ok(()) => self.solve_component(
                    prepared,
                    plans,
                    group,
                    position + 1,
                    assignment,
                    first_error,
                    steps,
                ),
                Err(error) => {
                    if first_error.is_none() {
                        *first_error = Some(error);
                    }
                    SearchOutcome::Unsat
                }
            };
        }
        let (id, choices) = unassigned[depth];
        for &area in choices {
            assignment[id] = Some(area);
            let outcome = self.assign_component(
                prepared,
                plans,
                group,
                position,
                element,
                unassigned,
                depth + 1,
                assignment,
                first_error,
                steps,
            );
            assignment[id] = None;
            match outcome {
                SearchOutcome::Unsat => {}
                other => return other,
            }
        }
        SearchOutcome::Unsat
    }

    #[allow(clippy::too_many_arguments)]
    fn solve_component(
        &self,
        prepared: &[PreparedElement<'_>],
        plans: &[ElementPlan],
        group: &[usize],
        position: usize,
        assignment: &mut [Option<Area>],
        first_error: &mut Option<Error>,
        steps: &mut usize,
    ) -> SearchOutcome {
        if position == group.len() {
            return SearchOutcome::Solved;
        }
        let plan = &plans[group[position]];
        let element = &prepared[plan.element];
        let mut unassigned: Vec<(usize, &[Area])> = Vec::new();
        for (index, &id) in plan.vars.iter().enumerate() {
            if assignment[id].is_none() {
                let choices = plan.choices.get(index).map_or(&[][..], Vec::as_slice);
                unassigned.push((id, choices));
            }
        }
        self.assign_component(
            prepared,
            plans,
            group,
            position,
            element,
            &unassigned,
            0,
            assignment,
            first_error,
            steps,
        )
    }

    fn validate_unused_block(&self, block: &crate::control::UnusedBlock) -> Result<(), Error> {
        let mut collector = Collector {
            scratch: self.validator(),
            symbols: SymbolTable::default(),
            elements: Vec::new(),
        };
        for row in &block.rows {
            collector.collect(&row.elements, row.source, &block.pins)?;
        }
        let domains: Vec<u8> = collector
            .symbols
            .symbols
            .iter()
            .map(SymInfo::domain)
            .collect();
        let mut plans = Vec::with_capacity(collector.elements.len());
        for (index, element) in collector.elements.iter().enumerate() {
            let vars = element_variables(element);
            let order = candidate_order(&element.slots);
            let choices = vars
                .iter()
                .map(|&id| {
                    let domain = domains.get(id).copied().unwrap_or(0);
                    order
                        .iter()
                        .copied()
                        .filter(|&area| area_bit(area) & domain != 0)
                        .collect::<Vec<Area>>()
                })
                .collect();
            plans.push(ElementPlan {
                element: index,
                vars,
                choices,
            });
        }
        let mut assignment = vec![None; domains.len()];
        let mut local_budget = TOTAL_LOCAL_LIMIT;
        for plan in &plans {
            let element = &collector.elements[plan.element];
            if plan.choices.iter().any(Vec::is_empty) {
                let error = self
                    .check_prepared(element, &assignment)
                    .err()
                    .unwrap_or_else(|| Error::Compile {
                        rung: element.source + 1,
                        reason: "Tipo de pino inválido no corpo do FB".into(),
                    });
                return Err(error);
            }
            if plan.vars.is_empty() {
                self.check_prepared(element, &assignment)?;
                continue;
            }
            if local_budget == 0 {
                continue;
            }
            let mut first_error = None;
            let mut steps = LOCAL_STEP_LIMIT.min(local_budget);
            let cap = steps;
            let outcome = self.search_local(
                element,
                plan,
                0,
                &mut assignment,
                &mut first_error,
                &mut steps,
            );
            local_budget = local_budget.saturating_sub(cap - steps);
            match outcome {
                SearchOutcome::Solved | SearchOutcome::Limit => {}
                SearchOutcome::Unsat => {
                    return Err(first_error.unwrap_or_else(|| Error::Compile {
                        rung: element.source + 1,
                        reason: "Corpo de FB inválido".into(),
                    }));
                }
            }
        }
        let mut parent: Vec<usize> = (0..domains.len()).collect();
        for plan in &plans {
            if let Some((&first, rest)) = plan.vars.split_first() {
                for &other in rest {
                    join(&mut parent, first, other);
                }
            }
        }
        let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
        for (index, plan) in plans.iter().enumerate() {
            if plan.vars.is_empty() {
                continue;
            }
            let root = find_root(&mut parent, plan.vars[0]);
            if let Some(group) = groups.iter_mut().find(|(value, _)| *value == root) {
                group.1.push(index);
            } else {
                groups.push((root, vec![index]));
            }
        }
        let mut total_budget = TOTAL_STEP_LIMIT;
        for (_, group) in groups {
            if group.len() == 1 || total_budget == 0 {
                continue;
            }
            let mut steps = COMPONENT_STEP_LIMIT.min(total_budget);
            let cap = steps;
            let mut first_error = None;
            let outcome = self.solve_component(
                &collector.elements,
                &plans,
                &group,
                0,
                &mut assignment,
                &mut first_error,
                &mut steps,
            );
            total_budget = total_budget.saturating_sub(cap - steps);
            if outcome == SearchOutcome::Unsat {
                return Err(first_error.unwrap_or_else(|| Error::Compile {
                    rung: 1,
                    reason: "Corpo de FB inválido".into(),
                }));
            }
        }
        Ok(())
    }

    fn series(&mut self, elements: &[Element], depth: usize) -> Result<Vec<Node>, Error> {
        if depth > 32 {
            return Err(self.error("Profundidade de ramos excedida"));
        }
        let mut nodes = Vec::with_capacity(elements.len());
        for element in elements {
            match element {
                Element::Parallel(paths) => {
                    if paths.len() < 2 || paths.iter().any(Vec::is_empty) {
                        return Err(self.error("São necessários pelo menos dois ramos preenchidos"));
                    }
                    let branches = paths
                        .iter()
                        .map(|path| self.series(path, depth + 1))
                        .collect::<Result<Vec<_>, Error>>()?;
                    nodes.push(Node::new(Operation::Parallel(branches)));
                }
                Element::Block { op, args }
                    if matches!(op.as_str(), "NO" | "NC") && args.len() == 1 =>
                {
                    let timing = self
                        .profile
                        .timer_bit(&args[0])
                        .filter(|(_, bit)| *bit == TimerBit::Timing)
                        .map(|(instance, _)| instance);
                    let Some(instance) = timing else {
                        nodes.push(Node::new(self.block(op, args)?));
                        continue;
                    };
                    // SLC `TT` has no storage bit: synthesize IN && !Q from the
                    // timer status words. A negated contact is !IN || Q.
                    let timer_in = Address::new(Area::TimerIn, instance.index);
                    let timer_q = Address::new(Area::TimerQ, instance.index);
                    if op == "NO" {
                        nodes.push(Node::new(self.contact("NO", timer_in)?));
                        nodes.push(Node::new(self.contact("NC", timer_q)?));
                    } else {
                        let branches = vec![
                            vec![Node::new(self.contact("NC", timer_in)?)],
                            vec![Node::new(self.contact("NO", timer_q)?)],
                        ];
                        nodes.push(Node::new(Operation::Parallel(branches)));
                    }
                }
                Element::Block { op, args } => nodes.push(Node::new(self.block(op, args)?)),
            }
        }
        Ok(nodes)
    }

    fn contact(&mut self, op: &str, address: Address) -> Result<Operation, Error> {
        let block = self
            .registry
            .create(op, &[Operand::Ref(address)])
            .map_err(|error| self.error(format!("{op}: {error}")))?;
        self.addresses.insert(address);
        self.references.insert(address, self.rung - 1, Access::Read);
        Ok(Operation::Block(block))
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
                self.label(*addr)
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
                        self.label(addr),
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

    fn scalar(&self, token: &str) -> Result<Address, Error> {
        if let Some(&address) = self.tokens.get(token) {
            return Ok(address);
        }
        if let Some(address) = bound_address(&self.bounds, token)? {
            return Ok(address);
        }
        if let Some(address) = self.internal.resolve_compiled(token) {
            return Ok(address);
        }
        if let Some(value) = self.tags.get(token) {
            if self.arrays.contains_key(token) {
                return Err(self.error(format!("Array {token} precisa de um índice")));
            }
            if self.udts.contains_key(token) {
                return Err(self.error(format!(
                    "UDT {token} precisa de um campo (ex.: {token}.Campo)"
                )));
            }
            return self
                .profile
                .address(value)
                .map_err(|e| self.error(format!("Tag {token}: {e}")));
        }
        if let Some((tag, field)) = token.split_once('.') {
            if let Some(udt) = self.udts.get(tag) {
                return udt.fields.get(field).copied().ok_or_else(|| {
                    self.error(format!(
                        "Campo '{field}' não existe no UDT de {tag} ({})",
                        udt.type_name
                    ))
                });
            }
            if let Some(base) = self.tags.get(tag) {
                return self
                    .profile
                    .address(&format!("{base}.{field}"))
                    .map_err(|e| self.error(format!("{tag}.{field}: {e}")));
            }
        }
        if let Some(tag) = undeclared_tag_name(self.profile, token) {
            return Err(self.error(undeclared_tag_message(tag)));
        }
        if self
            .profile
            .timer_bit(token)
            .is_some_and(|(_, bit)| bit == TimerBit::Timing)
        {
            return Err(self.error(
                "O bit TT do timer é calculado (IN e não Q) e só pode ser lido em contato NO ou NC",
            ));
        }
        self.profile.address(token).map_err(|e| self.error(e))
    }

    fn operand(&mut self, token: &str) -> Result<Operand, Error> {
        if let Some((base, inner)) = indexed_parts(token).map_err(|e| self.error(e))? {
            let Some(decl) = self.arrays.get(base).cloned() else {
                return Err(self.error(format!("'{base}' não é um array declarado")));
            };
            let index = if let Some(value) = parse_const_index(inner) {
                ArrayIndex::Const(value)
            } else {
                let register = self.scalar(inner)?;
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
        let addr = self.scalar(token)?;
        self.addresses.insert(addr);
        Ok(Operand::Ref(addr))
    }
}
