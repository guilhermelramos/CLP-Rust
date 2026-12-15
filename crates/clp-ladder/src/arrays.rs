//! Array declarations stored in the tag map as `ARRAY[a..b] OF tipo AT base`.
use crate::udts::{UdtDecl, UdtDefs, validate_udts};
use crate::{Error, Tags};
use clp_core::{Address, Area, DataType};
use clp_profiles::Profile;
use std::collections::{BTreeMap, BTreeSet};

/// Resolved symbols of a project: array declarations and UDT tags, with field
/// addresses allocated deterministically when not explicit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Symbols {
    pub arrays: BTreeMap<String, ArrayDecl>,
    pub udts: BTreeMap<String, UdtDecl>,
}

/// A declared array mapped onto consecutive cells of a profile memory bank.
/// `base` is the address of element `low`; element `i` is at
/// `base.index + (i - low)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArrayDecl {
    pub low: i32,
    pub high: i32,
    pub element: DataType,
    pub base: Address,
}

impl ArrayDecl {
    pub fn len(&self) -> usize {
        usize::try_from(i64::from(self.high) - i64::from(self.low) + 1).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.high < self.low
    }

    pub fn contains(&self, index: i64) -> bool {
        i64::from(self.low) <= index && index <= i64::from(self.high)
    }

    pub fn address(&self, index: i64) -> Result<Address, clp_core::Error> {
        if !self.contains(index) {
            return Err(clp_core::Error::ArrayIndex {
                index,
                low: self.low,
                high: self.high,
            });
        }
        let offset = usize::try_from(index - i64::from(self.low)).map_err(|_| {
            clp_core::Error::ArrayIndex {
                index,
                low: self.low,
                high: self.high,
            }
        })?;
        let at = self
            .base
            .index
            .checked_add(offset)
            .ok_or(clp_core::Error::ArrayIndex {
                index,
                low: self.low,
                high: self.high,
            })?;
        Ok(Address::new(self.base.area, at))
    }

    pub fn addresses(&self) -> impl Iterator<Item = Address> + '_ {
        (0..self.len()).filter_map(|offset| {
            self.base
                .index
                .checked_add(offset)
                .map(|index| Address::new(self.base.area, index))
        })
    }

    pub fn indices(&self) -> impl Iterator<Item = i32> + '_ {
        self.low..=self.high
    }

    /// Canonical declaration text with an explicit base address for `profile`.
    pub fn format(&self, profile: &Profile) -> String {
        let ty = match self.element {
            DataType::Bool => "BOOL",
            DataType::Int => "INT",
            DataType::DInt => "DINT",
            DataType::Real => "REAL",
            DataType::Time => "TIME",
        };
        format!(
            "ARRAY[{}..{}] OF {ty} AT {}",
            self.low,
            self.high,
            profile.format(self.base)
        )
    }
}

pub(crate) fn indexed_parts(token: &str) -> Result<Option<(&str, &str)>, Error> {
    let Some(open) = token.find('[') else {
        if token.contains(']') {
            return Err(Error::Invalid(format!(
                "Acesso a array inválido: '{token}'"
            )));
        }
        return Ok(None);
    };
    if !token.ends_with(']')
        || token[open + 1..token.len() - 1].contains(['[', ']'])
        || token[open + 1..token.len() - 1].trim().is_empty()
    {
        return Err(Error::Invalid(format!(
            "Acesso a array inválido: '{token}'"
        )));
    }
    let base = token[..open].trim();
    let inner = token[open + 1..token.len() - 1].trim();
    if base.is_empty() {
        return Err(Error::Invalid(format!(
            "Acesso a array inválido: '{token}'"
        )));
    }
    Ok(Some((base, inner)))
}

pub(crate) fn parse_const_index(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    let digits = trimmed.strip_prefix('+').unwrap_or(trimmed);
    if !matches!(digits, "" | "+" | "-")
        && digits
            .strip_prefix('-')
            .unwrap_or(digits)
            .bytes()
            .all(|b| b.is_ascii_digit())
        && let Ok(value) = digits.parse::<i64>()
    {
        return Some(value);
    }
    match crate::literal(trimmed)? {
        clp_core::Value::Int(v) => Some(i64::from(v)),
        clp_core::Value::DInt(v) => Some(i64::from(v)),
        _ => None,
    }
}

fn tag_error(name: &str, reason: impl ToString) -> Error {
    Error::Tag(format!("{name}: {}", reason.to_string()))
}

fn element_type(text: &str) -> Option<DataType> {
    match text.to_ascii_uppercase().as_str() {
        "BOOL" => Some(DataType::Bool),
        "INT" => Some(DataType::Int),
        "DINT" => Some(DataType::DInt),
        "REAL" => Some(DataType::Real),
        "TIME" => Some(DataType::Time),
        _ => None,
    }
}

fn default_area(element: DataType) -> Area {
    match element {
        DataType::Bool => Area::Marker,
        DataType::Int => Area::Word,
        DataType::DInt => Area::DWord,
        DataType::Real => Area::Real,
        DataType::Time => Area::Time,
    }
}

fn array_area(area: Area) -> bool {
    matches!(
        area,
        Area::Input
            | Area::Output
            | Area::Marker
            | Area::AnalogInput
            | Area::AnalogOutput
            | Area::Word
            | Area::DWord
            | Area::Real
            | Area::Time
    )
}

struct Parsed {
    low: i32,
    high: i32,
    element: DataType,
    base: Option<String>,
}

fn is_array(text: &str) -> bool {
    text.to_ascii_uppercase().contains("ARRAY")
}

fn parse(name: &str, text: &str) -> Result<Parsed, Error> {
    let upper = text.to_ascii_uppercase();
    let pos = upper
        .find("ARRAY")
        .ok_or_else(|| tag_error(name, "declaração de array esperada"))?;
    let mut base = None;
    let before = text[..pos].trim();
    if !before.is_empty() {
        let token = before.trim_start_matches('@').trim_end_matches(':').trim();
        if token.is_empty() {
            return Err(tag_error(name, "endereço base ausente no array"));
        }
        base = Some(token.to_string());
    }
    let after_word = &text[pos + "ARRAY".len()..];
    let after_word = after_word.trim_start();
    let rest = after_word
        .strip_prefix('[')
        .ok_or_else(|| tag_error(name, "use ARRAY[a..b] OF tipo"))?;
    let close = rest
        .find(']')
        .ok_or_else(|| tag_error(name, "falta ']' na faixa do array"))?;
    let bounds = rest[..close].trim();
    let (low_text, high_text) = bounds
        .split_once("..")
        .ok_or_else(|| tag_error(name, "faixa do array deve ser a..b"))?;
    let low: i32 = low_text.trim().parse().map_err(|_| {
        tag_error(
            name,
            format!("limite inferior inválido: '{}'", low_text.trim()),
        )
    })?;
    let high: i32 = high_text.trim().parse().map_err(|_| {
        tag_error(
            name,
            format!("limite superior inválido: '{}'", high_text.trim()),
        )
    })?;
    if high < low {
        return Err(tag_error(
            name,
            format!("faixa invertida no array: {low}..{high}"),
        ));
    }
    let rest = rest[close + 1..].trim_start();
    let rest_upper = rest.to_ascii_uppercase();
    if !rest_upper.starts_with("OF")
        || rest_upper
            .as_bytes()
            .get(2)
            .is_some_and(|b| !b.is_ascii_whitespace())
    {
        return Err(tag_error(name, "esperado 'OF tipo' depois da faixa"));
    }
    let after_of = rest[2..].trim_start();
    let mut parts = after_of.splitn(2, char::is_whitespace);
    let type_token = parts.next().unwrap_or("").trim();
    let tail = parts.next().unwrap_or("").trim();
    let element = element_type(type_token)
        .ok_or_else(|| tag_error(name, format!("tipo de array desconhecido: '{type_token}'")))?;
    if !tail.is_empty() {
        let tail_upper = tail.to_ascii_uppercase();
        let after_at = if tail_upper.starts_with("AT")
            && tail_upper
                .as_bytes()
                .get(2)
                .is_some_and(|b| b.is_ascii_whitespace())
        {
            tail[2..].trim_start()
        } else {
            tail
        };
        let token = after_at
            .trim_start_matches('@')
            .trim_start_matches(':')
            .trim();
        if token.is_empty() {
            return Err(tag_error(name, "endereço base ausente depois de AT"));
        }
        if let Some(existing) = &base
            && existing != token
        {
            return Err(tag_error(name, "endereço base informado duas vezes"));
        }
        base = Some(token.to_string());
    }
    Ok(Parsed {
        low,
        high,
        element,
        base,
    })
}

fn resolved_decl(name: &str, parsed: &Parsed, profile: &Profile) -> Result<ArrayDecl, Error> {
    let len = usize::try_from(i64::from(parsed.high) - i64::from(parsed.low) + 1)
        .map_err(|_| tag_error(name, "faixa de array grande demais"))?;
    let base = match &parsed.base {
        Some(token) => {
            let address = profile
                .address(token)
                .map_err(|_| tag_error(name, format!("endereço base inválido: '{token}'")))?;
            if !array_area(address.area) {
                return Err(tag_error(
                    name,
                    format!("área {token} não pode guardar um array"),
                ));
            }
            if address.area.kind() != parsed.element {
                return Err(tag_error(
                    name,
                    format!("endereço base {token} não combina com {:?}", parsed.element),
                ));
            }
            let end = address
                .index
                .checked_add(len)
                .ok_or_else(|| tag_error(name, "faixa do array transborda o endereço"))?;
            if end > profile.memory.count(address.area) {
                return Err(tag_error(
                    name,
                    format!(
                        "faixa {}..{} não cabe no perfil {} a partir de {token}",
                        parsed.low, parsed.high, profile.name
                    ),
                ));
            }
            address
        }
        None => {
            let area = default_area(parsed.element);
            let count = profile.memory.count(area);
            if len > count {
                return Err(tag_error(
                    name,
                    format!(
                        "faixa {}..{} não cabe no perfil {} (sem endereço base)",
                        parsed.low, parsed.high, profile.name
                    ),
                ));
            }
            Address::new(area, usize::MAX) // marker for the allocation pass
        }
    };
    Ok(ArrayDecl {
        low: parsed.low,
        high: parsed.high,
        element: parsed.element,
        base,
    })
}

/// Parse and allocate array declarations plus UDT tags. Explicit bases are
/// reserved first, then automatic arrays and UDT fields are allocated in tag
/// name order, skipping scalar tags and addresses already taken.
pub fn symbols(profile: &Profile, tags: &Tags, definitions: &UdtDefs) -> Result<Symbols, Error> {
    validate_udts(profile, definitions)?;
    let mut pending_arrays = BTreeMap::new();
    let mut pending_udts = BTreeSet::new();
    let mut arrays = BTreeMap::new();
    let mut occupied: BTreeSet<Address> = BTreeSet::new();
    for (name, text) in tags {
        if definitions.contains_key(text.trim()) {
            pending_udts.insert(name.clone());
        } else if is_array(text) {
            let parsed = parse(name, text)?;
            let decl = resolved_decl(name, &parsed, profile)?;
            if decl.base.index != usize::MAX {
                for address in decl.addresses() {
                    occupied.insert(address);
                }
                arrays.insert(name.clone(), decl);
            } else {
                pending_arrays.insert(name.clone(), decl);
            }
        } else if let Ok(address) = profile.address(text) {
            occupied.insert(address);
        }
    }
    let pending: BTreeSet<String> = pending_arrays
        .keys()
        .chain(pending_udts.iter())
        .cloned()
        .collect();
    let mut udts = BTreeMap::new();
    for name in pending {
        if let Some(mut decl) = pending_arrays.remove(&name) {
            let area = decl.base.area;
            let count = profile.memory.count(area);
            let len = decl.len();
            let start = (0..=count.saturating_sub(len)).find(|&start| {
                (0..len).all(|offset| !occupied.contains(&Address::new(area, start + offset)))
            });
            let Some(start) = start else {
                return Err(tag_error(
                    &name,
                    format!(
                        "não há {} endereços livres em {:?} no perfil {}",
                        len, area, profile.name
                    ),
                ));
            };
            decl.base = Address::new(area, start);
            for address in decl.addresses() {
                occupied.insert(address);
            }
            arrays.insert(name, decl);
        } else if pending_udts.contains(&name) {
            let type_name = tags
                .get(&name)
                .map(|text| text.trim())
                .unwrap_or("")
                .to_string();
            let Some(definition) = definitions.get(&type_name) else {
                return Err(tag_error(
                    &name,
                    format!("tipo UDT '{type_name}' não definido"),
                ));
            };
            let mut fields = BTreeMap::new();
            for (field, kind) in &definition.fields {
                let area = default_area(*kind);
                let count = profile.memory.count(area);
                let Some(index) =
                    (0..count).find(|&index| !occupied.contains(&Address::new(area, index)))
                else {
                    return Err(tag_error(
                        &format!("{name}.{field}"),
                        format!(
                            "não há endereço livre em {:?} no perfil {}",
                            area, profile.name
                        ),
                    ));
                };
                let address = Address::new(area, index);
                occupied.insert(address);
                fields.insert(field.clone(), address);
            }
            udts.insert(name, UdtDecl { type_name, fields });
        }
    }
    Ok(Symbols { arrays, udts })
}

/// Parse and validate all array declarations in `tags` without UDT types.
pub fn arrays(profile: &Profile, tags: &Tags) -> Result<BTreeMap<String, ArrayDecl>, Error> {
    Ok(symbols(profile, tags, &UdtDefs::new())?.arrays)
}
