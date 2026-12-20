//! Split declarations from the main routine and bind FB pins before type checking.
//! Each instance owns a separate copy of all stateful instructions.
use crate::{
    Diagram, Element, Error,
    compile::{identifier, literal},
};
use clp_core::{Address, Area, Routine};
use clp_profiles::Profile;
use std::collections::{BTreeMap, BTreeSet};

/// Internal timer/counter instances of used function blocks.
///
/// Each `USE` gets its own hidden slots beyond the profile's visible timer and
/// counter banks, keyed by a readable label such as `U1.T1` or `U1.C0`. The
/// compiler rewrites the FB body operands to marked internal tokens; tools,
/// monitoring and `retain` use [`InternalInstances::resolve`] to observe or
/// retain the same instance.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InternalInstances {
    entries: BTreeMap<Address, String>,
    by_label: BTreeMap<String, Address>,
}

impl InternalInstances {
    pub(crate) fn define(&mut self, address: Address, label: String) {
        self.by_label.insert(label.clone(), address);
        self.entries.insert(address, label);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Base hidden address and readable label (`U1.T1`, `U1.C0`) of each entry.
    pub fn iter(&self) -> impl Iterator<Item = (Address, &str)> {
        self.entries
            .iter()
            .map(|(address, label)| (*address, label.as_str()))
    }

    fn base(address: Address) -> Address {
        match address.area {
            Area::TimerIn | Area::TimerPt | Area::TimerEt => {
                Address::new(Area::TimerQ, address.index)
            }
            Area::CounterCv | Area::CounterDown => Address::new(Area::CounterQ, address.index),
            _ => address,
        }
    }

    /// Readable base label (`U1.T1`, `U1.C0`) for a timer/counter address or field.
    pub fn base_label(&self, address: Address) -> Option<&str> {
        self.entries.get(&Self::base(address)).map(String::as_str)
    }

    /// Readable full label (`U1.T1`, `U1.T1.ET`, `U1.C0.CV`) for an address or field.
    pub fn label(&self, address: Address) -> Option<String> {
        let base = self.base_label(address)?;
        let suffix = match address.area {
            Area::TimerIn => ".IN",
            Area::TimerPt => ".PT",
            Area::TimerEt => ".ET",
            Area::CounterCv => ".CV",
            Area::CounterDown => ".QD",
            _ => "",
        };
        Some(format!("{base}{suffix}"))
    }

    /// Resolve a readable label or field (`U1.T1`, `U1.T1.ET`, `U1.C0.CV`).
    pub fn resolve(&self, token: &str) -> Option<Address> {
        self.resolve_label(token)
    }

    pub fn resolve_compiled(&self, token: &str) -> Option<Address> {
        let label = token.strip_prefix('@')?;
        self.resolve_label(label)
    }

    pub(crate) fn merge(&mut self, other: &InternalInstances) {
        for (address, label) in other.iter() {
            self.define(address, label.to_owned());
        }
    }

    fn resolve_label(&self, token: &str) -> Option<Address> {
        for (label, &base) in &self.by_label {
            let suffix = if token == label {
                ""
            } else if let Some(rest) = token.strip_prefix(label)
                && let Some(field) = rest.strip_prefix('.')
            {
                field
            } else {
                continue;
            };
            let suffix = suffix.to_ascii_uppercase();
            let area = match (base.area, suffix.as_str()) {
                (Area::TimerQ, "") | (Area::TimerQ, "Q") => Area::TimerQ,
                (Area::TimerQ, "IN") => Area::TimerIn,
                (Area::TimerQ, "PT") => Area::TimerPt,
                (Area::TimerQ, "ET") => Area::TimerEt,
                (Area::CounterQ, "") | (Area::CounterQ, "Q") | (Area::CounterQ, "QU") => {
                    Area::CounterQ
                }
                (Area::CounterQ, "CV") => Area::CounterCv,
                (Area::CounterQ, "QD") => Area::CounterDown,
                _ => continue,
            };
            return Some(Address::new(area, base.index));
        }
        None
    }
}

#[derive(Clone)]
pub(super) struct Row {
    pub source: usize,
    pub elements: Vec<Element>,
    pub target: Option<usize>,
}

#[derive(Default)]
struct Body {
    pins: Vec<String>,
    rows: Vec<Row>,
}

pub(super) struct UnusedBlock {
    pub pins: Vec<String>,
    pub rows: Vec<Row>,
}

pub(super) struct Plan {
    pub rows: Vec<Row>,
    pub main_len: usize,
    pub routines: Vec<Routine>,
    pub unused_blocks: Vec<UnusedBlock>,
    pub internal: InternalInstances,
}

const MAX_BANK: usize = 65_536;

/// Shared allocator for hidden timer and counter slots, spanning the main
/// program and every POU body/instance compiled in one project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HiddenSlots {
    pub next_timer: usize,
    pub next_counter: usize,
}

impl HiddenSlots {
    pub(crate) fn new(profile: &Profile) -> Self {
        Self {
            next_timer: profile.memory.timers,
            next_counter: profile.memory.counters,
        }
    }
}

fn is_timer(op: &str) -> bool {
    matches!(op, "TON" | "TOF" | "TP" | "RTO" | "TONR")
}

fn is_counter(op: &str) -> bool {
    matches!(op, "CTU" | "CTD" | "CTUD")
}

fn collect_internal_bases(
    elements: &[Element],
    pins: &[String],
    profile: &Profile,
    out: &mut BTreeSet<Address>,
) {
    for element in elements {
        match element {
            Element::Parallel(paths) => {
                for path in paths {
                    collect_internal_bases(path, pins, profile, out);
                }
            }
            Element::Block { op, args } => {
                if !is_timer(op) && !is_counter(op) {
                    continue;
                }
                let Some(first) = args.first() else {
                    continue;
                };
                let base = first.split('.').next().unwrap_or(first);
                if pins.iter().any(|pin| pin == base) {
                    continue;
                }
                if let Ok(address) = profile.address(base)
                    && matches!(address.area, Area::TimerQ | Area::CounterQ)
                {
                    out.insert(address);
                }
            }
        }
    }
}

fn internal_token(
    token: &str,
    internals: &BTreeMap<Address, String>,
    profile: &Profile,
) -> Option<String> {
    let end = token.find('.').unwrap_or(token.len());
    let base = &token[..end];
    if base.is_empty() {
        return None;
    }
    let address = profile.address(base).ok()?;
    let replacement = internals.get(&address)?;
    Some(format!("{replacement}{}", &token[end..]))
}

fn substitute_arg(
    arg: &str,
    pins: &BTreeMap<&str, &str>,
    internals: &BTreeMap<Address, String>,
    profile: &Profile,
) -> String {
    if let Some(token) = internal_token(arg, internals, profile) {
        return token;
    }
    substitute_pin(arg, pins)
}

fn uses_instruction(elements: &[Element], target: &str) -> bool {
    elements.iter().any(|element| match element {
        Element::Block { op, .. } => op == target,
        Element::Parallel(paths) => paths.iter().any(|path| uses_instruction(path, target)),
    })
}

fn validate_unused_block(body: &Body, starts: &BTreeMap<String, usize>) -> Result<(), Error> {
    for row in &body.rows {
        if uses_instruction(&row.elements, "USE") {
            return Err(error(row.source, "USE dentro de FB não é permitido"));
        }
    }
    let mut labels = BTreeMap::new();
    for (index, row) in body.rows.iter().enumerate() {
        if let [Element::Block { op, args }] = row.elements.as_slice()
            && op == "LABEL"
            && labels.insert(args[0].clone(), index).is_some()
        {
            return Err(error(row.source, format!("Rótulo duplicado: {}", args[0])));
        }
    }
    for row in &body.rows {
        if let Some(Element::Block { op, args }) = row.elements.last() {
            let missing = match op.as_str() {
                "JMP" => !labels.contains_key(&args[0]),
                "CALL" => !starts.contains_key(&args[0]),
                _ => false,
            };
            if missing {
                return Err(error(
                    row.source,
                    format!("Destino inexistente: {}", args[0]),
                ));
            }
        }
    }
    Ok(())
}

fn error(source: usize, reason: impl Into<String>) -> Error {
    Error::Compile {
        rung: source + 1,
        reason: reason.into(),
    }
}

fn is_pou_call_token(token: &str) -> bool {
    token
        .strip_prefix("@pou:")
        .is_some_and(|id| id.parse::<usize>().is_ok())
}

fn validate(
    source: usize,
    elements: &[Element],
    profile: &Profile,
    depth: usize,
) -> Result<(), Error> {
    if depth > 32 {
        return Err(error(source, "Profundidade de ramos excedida"));
    }
    for (pos, element) in elements.iter().enumerate() {
        match element {
            Element::Block { op, args } => {
                if !profile.instructions.contains(op) {
                    return Err(error(
                        source,
                        format!("Instrução {op} não disponível no perfil {}", profile.name),
                    ));
                }
                if matches!(op.as_str(), "LABEL" | "SUBROUTINE" | "FB" | "END")
                    && (depth > 0 || elements.len() != 1)
                {
                    return Err(error(source, format!("{op} ocupa uma rede isolada")));
                }
                if matches!(op.as_str(), "USE" | "JMP" | "CALL" | "RET")
                    && (depth > 0 || pos + 1 != elements.len())
                {
                    return Err(error(
                        source,
                        format!("{op} deve encerrar a rede fora de ramos"),
                    ));
                }
                if matches!(op.as_str(), "LABEL" | "JMP" | "CALL" | "SUBROUTINE")
                    && (args.len() != 1
                        || !(identifier(&args[0]) || (op == "CALL" && is_pou_call_token(&args[0]))))
                {
                    return Err(error(source, format!("{op} precisa de um nome")));
                }
                if matches!(op.as_str(), "RET" | "END") && !args.is_empty() {
                    return Err(error(source, format!("{op} não aceita argumentos")));
                }
            }
            Element::Parallel(paths) => {
                for path in paths {
                    validate(source, path, profile, depth + 1)?;
                }
            }
        }
    }
    Ok(())
}

fn bind_prefix(token: &str, pins: &BTreeMap<&str, &str>) -> String {
    let end = token.find('.').unwrap_or(token.len());
    let (base, suffix) = token.split_at(end);
    match pins.get(base) {
        Some(value) => format!("{value}{suffix}"),
        None => token.to_string(),
    }
}

fn substitute_pin(arg: &str, pins: &BTreeMap<&str, &str>) -> String {
    if let Some((array, rest)) = arg.split_once('[')
        && let Some(index) = rest.strip_suffix(']')
    {
        return format!(
            "{}[{}]",
            bind_prefix(array, pins),
            bind_prefix(index.trim(), pins)
        );
    }
    bind_prefix(arg, pins)
}

fn substitute(
    elements: &mut [Element],
    pins: &BTreeMap<&str, &str>,
    internals: &BTreeMap<Address, String>,
    profile: &Profile,
) {
    for element in elements {
        match element {
            Element::Block { op, args } if !matches!(op.as_str(), "LABEL" | "JMP" | "CALL") => {
                for arg in args {
                    *arg = substitute_arg(arg, pins, internals, profile);
                }
            }
            Element::Parallel(paths) => {
                for path in paths {
                    substitute(path, pins, internals, profile);
                }
            }
            _ => {}
        }
    }
}

impl Plan {
    pub fn build_with_slots(
        diagram: &Diagram,
        profile: &Profile,
        slots: &mut HiddenSlots,
    ) -> Result<Self, Error> {
        let mut main = Body::default();
        let mut routines = BTreeMap::new();
        let mut blocks = BTreeMap::new();
        let mut open: Option<(String, bool, Body, usize)> = None;
        for (source, rung) in diagram.rungs.iter().enumerate() {
            validate(source, &rung.elements, profile, 0)?;
            if open.is_none()
                && let Some(Element::Block { op, .. }) = rung.elements.last()
                && op == "RET"
            {
                return Err(error(
                    source,
                    "RET só pode ser usado dentro de FB ou SUBROUTINE",
                ));
            }
            if let [Element::Block { op, args }] = rung.elements.as_slice() {
                match op.as_str() {
                    "FB" | "SUBROUTINE" => {
                        let mut seen = BTreeSet::new();
                        if open.is_some()
                            || args.is_empty()
                            || !args.iter().all(|v| identifier(v) && seen.insert(v))
                        {
                            return Err(error(
                                source,
                                "Declaração aninhada ou nomes de parâmetros inválidos",
                            ));
                        }
                        if op == "FB" && args.len() < 2 {
                            return Err(error(
                                source,
                                format!("FB {} precisa de pelo menos um parâmetro", args[0]),
                            ));
                        }
                        if op == "FB"
                            && let Some(pin) = args.iter().skip(1).find(|v| literal(v).is_some())
                        {
                            return Err(error(
                                source,
                                format!("Pino de FB com nome reservado: {pin}"),
                            ));
                        }
                        open = Some((
                            args[0].clone(),
                            op == "FB",
                            Body {
                                pins: args[1..].to_vec(),
                                rows: vec![],
                            },
                            source,
                        ));
                        continue;
                    }
                    "END" => {
                        let Some((name, fb, mut body, _)) = open.take() else {
                            return Err(error(source, "END sem declaração"));
                        };
                        body.rows.push(Row {
                            source,
                            elements: vec![Element::block("RET", [] as [&str; 0])],
                            target: None,
                        });
                        let map = if fb { &mut blocks } else { &mut routines };
                        if map.insert(name.clone(), body).is_some() {
                            return Err(error(source, format!("Definição duplicada: {name}")));
                        }
                        continue;
                    }
                    _ => {}
                }
            }
            let body = if let Some((_, _, body, _)) = &mut open {
                body
            } else {
                &mut main
            };
            body.rows.push(Row {
                source,
                elements: rung.elements.clone(),
                target: None,
            });
        }
        if let Some((name, _, _, source)) = open {
            return Err(error(source, format!("Falta END() em {name}")));
        }

        let mut instances = BTreeMap::new();
        let mut used_blocks = BTreeSet::new();
        let mut internal = InternalInstances::default();
        for body in std::iter::once(&mut main).chain(routines.values_mut()) {
            for row in &mut body.rows {
                if let Some(Element::Block { op, args }) = row.elements.last_mut()
                    && op == "USE"
                {
                    let [instance, block, actuals @ ..] = args.as_slice() else {
                        return Err(error(row.source, "Use USE(instância, tipo, parâmetros...)"));
                    };
                    let Some(def) = blocks.get(block) else {
                        return Err(error(row.source, format!("FB desconhecido: {block}")));
                    };
                    used_blocks.insert(block.clone());
                    if !identifier(instance) || def.pins.len() != actuals.len() {
                        return Err(error(
                            row.source,
                            format!(
                                "Instância inválida. {block} espera {} argumentos",
                                def.pins.len()
                            ),
                        ));
                    }
                    let pins = def
                        .pins
                        .iter()
                        .map(String::as_str)
                        .zip(actuals.iter().map(String::as_str))
                        .collect();
                    let mut bases = BTreeSet::new();
                    for row in &def.rows {
                        collect_internal_bases(&row.elements, &def.pins, profile, &mut bases);
                    }
                    let mut internals = BTreeMap::new();
                    for address in bases {
                        let hidden_index = if address.area == Area::TimerQ {
                            slots.next_timer
                        } else {
                            slots.next_counter
                        };
                        if hidden_index >= MAX_BANK {
                            return Err(error(
                                row.source,
                                format!("Limite de instâncias internas do FB {block} excedido"),
                            ));
                        }
                        if address.area == Area::TimerQ {
                            slots.next_timer += 1;
                        } else {
                            slots.next_counter += 1;
                        }
                        let label = format!("{instance}.{}", profile.format(address));
                        let hidden = Address::new(address.area, hidden_index);
                        internal.define(hidden, label.clone());
                        internals.insert(address, format!("@{label}"));
                    }
                    let mut rows = def.rows.clone();
                    for row in &mut rows {
                        if uses_instruction(&row.elements, "USE") {
                            return Err(error(row.source, "USE dentro de FB não é permitido"));
                        }
                        substitute(&mut row.elements, &pins, &internals, profile);
                    }
                    let key = format!("@{instance}");
                    if instances
                        .insert(key.clone(), Body { pins: vec![], rows })
                        .is_some()
                    {
                        return Err(error(
                            row.source,
                            format!("Instância duplicada: {instance}"),
                        ));
                    }
                    *op = "CALL".into();
                    *args = vec![key];
                }
            }
        }
        routines.extend(instances);
        let main_len = main.rows.len();
        let mut offset = main_len;
        let mut starts = BTreeMap::new();
        let mut routine_meta = Vec::with_capacity(routines.len());
        for (name, routine) in &routines {
            starts.insert(name.clone(), offset);
            routine_meta.push(Routine::new(offset, name.strip_prefix('@').unwrap_or(name)));
            offset += routine.rows.len();
        }
        for (name, body) in &blocks {
            if !used_blocks.contains(name) {
                validate_unused_block(body, &starts)?;
            }
        }
        let unused_blocks = blocks
            .into_iter()
            .filter(|(name, _)| !used_blocks.contains(name))
            .map(|(_, body)| UnusedBlock {
                pins: body.pins,
                rows: body.rows,
            })
            .collect();
        let mut rows = Vec::with_capacity(offset);
        for mut body in std::iter::once(main).chain(routines.into_values()) {
            let mut labels = BTreeMap::new();
            for (i, row) in body.rows.iter().enumerate() {
                if let [Element::Block { op, args }] = row.elements.as_slice()
                    && op == "LABEL"
                    && labels.insert(args[0].clone(), rows.len() + i).is_some()
                {
                    return Err(error(row.source, format!("Rótulo duplicado: {}", args[0])));
                }
            }
            for row in &mut body.rows {
                if let Some(Element::Block { op, args }) = row.elements.last_mut() {
                    match op.as_str() {
                        "JMP" | "CALL" => {
                            let direct = if op == "CALL" {
                                args.first()
                                    .and_then(|arg| arg.strip_prefix("@pou:"))
                                    .and_then(|id| id.parse::<usize>().ok())
                                    .map(crate::pou::pou_call_target)
                            } else {
                                None
                            };
                            if let Some(target) = direct {
                                row.target = Some(target);
                            } else {
                                let names = if op == "JMP" { &labels } else { &starts };
                                row.target = Some(*names.get(&args[0]).ok_or_else(|| {
                                    error(row.source, format!("Destino inexistente: {}", args[0]))
                                })?);
                            }
                            args.clear();
                        }
                        "LABEL" => args.clear(),
                        _ => {}
                    }
                }
            }
            rows.extend(body.rows);
        }
        Ok(Self {
            rows,
            main_len,
            routines: routine_meta,
            unused_blocks,
            internal,
        })
    }
}
