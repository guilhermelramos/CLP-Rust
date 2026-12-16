//! Split declarations from the main routine and bind FB pins before type checking.
//! Each instance owns a separate copy of all stateful instructions.
use crate::{
    Diagram, Element, Error,
    compile::{identifier, literal},
};
use clp_profiles::Profile;
use std::collections::{BTreeMap, BTreeSet};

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
    pub unused_blocks: Vec<UnusedBlock>,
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
                    && (args.len() != 1 || !identifier(&args[0]))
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

fn substitute(elements: &mut [Element], pins: &BTreeMap<&str, &str>) {
    for element in elements {
        match element {
            Element::Block { op, args } if !matches!(op.as_str(), "LABEL" | "JMP" | "CALL") => {
                for arg in args {
                    *arg = substitute_pin(arg, pins);
                }
            }
            Element::Parallel(paths) => {
                for path in paths {
                    substitute(path, pins);
                }
            }
            _ => {}
        }
    }
}

impl Plan {
    pub fn build(diagram: &Diagram, profile: &Profile) -> Result<Self, Error> {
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
                    let mut rows = def.rows.clone();
                    for row in &mut rows {
                        if uses_instruction(&row.elements, "USE") {
                            return Err(error(row.source, "USE dentro de FB não é permitido"));
                        }
                        substitute(&mut row.elements, &pins);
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
        for (name, routine) in &routines {
            starts.insert(name.clone(), offset);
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
                            let names = if op == "JMP" { &labels } else { &starts };
                            row.target = Some(*names.get(&args[0]).ok_or_else(|| {
                                error(row.source, format!("Destino inexistente: {}", args[0]))
                            })?);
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
            unused_blocks,
        })
    }
}
