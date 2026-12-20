//! User POUs (PROGRAM, function blocks and functions) and their instance DBs.
//!
//! A POU owns a declared interface (`VAR_INPUT`, `VAR_OUTPUT`, `VAR_IN_OUT`,
//! `VAR` and `VAR_TEMP`) and either a Ladder diagram or Structured Text source.
//! The interface is the single source of truth for both compilers. Function
//! blocks are called with an instance data block (DB); functions have no
//! persistent instance and receive per-call scratch cells.
use crate::compile::{identifier, literal};
use crate::{Diagram, Error, Severity};
use clp_core::{Address, DataType, Operand, Value};
use clp_profiles::{Profile, Syntax};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

/// Placeholder target base used in compiled programs while a user POU body is
/// still queued for compilation. The linker remaps every placeholder to the
/// final routine network index. Kept below 2^32 for wasm.
pub const POU_CALL_TARGET_BASE: usize = 1_000_000_000;

/// Encodes a queued POU call target as an `Operand::Target` placeholder.
pub fn pou_call_target(id: usize) -> usize {
    POU_CALL_TARGET_BASE.saturating_add(id)
}

/// Returns the queued POU call id of a placeholder target, if any.
pub fn pou_call_id(target: usize) -> Option<usize> {
    target.checked_sub(POU_CALL_TARGET_BASE)
}

/// True when `target` is a placeholder produced by [`pou_call_target`].
pub fn is_pou_call_target(target: usize) -> bool {
    target >= POU_CALL_TARGET_BASE
}

/// Kind of a user POU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PouKind {
    Program,
    FunctionBlock,
    Function,
}

impl PouKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Program => "program",
            Self::FunctionBlock => "function_block",
            Self::Function => "function",
        }
    }
}

/// Declaration section of a POU interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PouSection {
    Input,
    Output,
    InOut,
    Local,
    Temp,
}

impl PouSection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Input => "VAR_INPUT",
            Self::Output => "VAR_OUTPUT",
            Self::InOut => "VAR_IN_OUT",
            Self::Local => "VAR",
            Self::Temp => "VAR_TEMP",
        }
    }
}

impl fmt::Display for PouSection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Which editable source buffer a POU diagnostic belongs to: the Main source
/// (`Project.st`) or a named user POU body.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PouOrigin {
    Main,
    Pou(String),
}

impl fmt::Display for PouOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Main => f.write_str("Main"),
            Self::Pou(name) => f.write_str(name),
        }
    }
}

/// Editor-facing diagnostic with 1-based line and character column, optional
/// end position and the buffer it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PouDiagnostic {
    pub severity: Severity,
    pub origin: PouOrigin,
    pub line: u32,
    pub col: u32,
    pub end_line: Option<u32>,
    pub end_col: Option<u32>,
    pub msg: String,
}

impl PouDiagnostic {
    /// Builds an error at `line:col` (1-based) in `origin`.
    pub fn error(origin: PouOrigin, line: u32, col: u32, msg: impl Into<String>) -> Self {
        Self {
            severity: Severity::Error,
            origin,
            line,
            col,
            end_line: None,
            end_col: None,
            msg: msg.into(),
        }
    }
}

/// Validation issue for one interface variable, addressed by section and field
/// name so a field-level editor can mark the exact entry without source text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfaceDiagnostic {
    pub severity: Severity,
    pub section: PouSection,
    pub var: String,
    pub msg: String,
}

/// Type of an interface variable. Scalar types map to PLC data types; built-in
/// function block types live in the instance's state; `Named` names a user FB.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PouType {
    Bool,
    Int,
    DInt,
    Real,
    Time,
    Ton,
    Tof,
    Tp,
    Ctu,
    Ctd,
    Ctud,
    RTrig,
    FTrig,
    Sr,
    Rs,
    Named(String),
}

impl PouType {
    pub fn name(&self) -> &str {
        match self {
            Self::Bool => "BOOL",
            Self::Int => "INT",
            Self::DInt => "DINT",
            Self::Real => "REAL",
            Self::Time => "TIME",
            Self::Ton => "TON",
            Self::Tof => "TOF",
            Self::Tp => "TP",
            Self::Ctu => "CTU",
            Self::Ctd => "CTD",
            Self::Ctud => "CTUD",
            Self::RTrig => "R_TRIG",
            Self::FTrig => "F_TRIG",
            Self::Sr => "SR",
            Self::Rs => "RS",
            Self::Named(name) => name.as_str(),
        }
    }

    pub fn data_type(&self) -> Option<DataType> {
        Some(match self {
            Self::Bool => DataType::Bool,
            Self::Int => DataType::Int,
            Self::DInt => DataType::DInt,
            Self::Real => DataType::Real,
            Self::Time => DataType::Time,
            _ => return None,
        })
    }

    pub fn is_scalar(&self) -> bool {
        self.data_type().is_some()
    }

    pub fn is_timer(&self) -> bool {
        matches!(self, Self::Ton | Self::Tof | Self::Tp)
    }

    pub fn is_counter(&self) -> bool {
        matches!(self, Self::Ctu | Self::Ctd | Self::Ctud)
    }

    pub fn is_edge(&self) -> bool {
        matches!(self, Self::RTrig | Self::FTrig)
    }

    pub fn is_latch(&self) -> bool {
        matches!(self, Self::Sr | Self::Rs)
    }

    pub fn is_named(&self) -> bool {
        matches!(self, Self::Named(_))
    }

    fn reserved_word(name: &str) -> bool {
        matches!(
            name.to_ascii_uppercase().as_str(),
            "BOOL"
                | "INT"
                | "DINT"
                | "REAL"
                | "TIME"
                | "TON"
                | "TOF"
                | "TP"
                | "CTU"
                | "CTD"
                | "CTUD"
                | "R_TRIG"
                | "F_TRIG"
                | "SR"
                | "RS"
                | "TRUE"
                | "FALSE"
                | "VAR"
                | "VAR_INPUT"
                | "VAR_OUTPUT"
                | "VAR_IN_OUT"
                | "VAR_TEMP"
                | "END_VAR"
        )
    }
}

impl fmt::Display for PouType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for PouType {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err("Tipo vazio".into());
        }
        Ok(match trimmed.to_ascii_uppercase().as_str() {
            "BOOL" => Self::Bool,
            "INT" => Self::Int,
            "DINT" => Self::DInt,
            "REAL" => Self::Real,
            "TIME" => Self::Time,
            "TON" => Self::Ton,
            "TOF" => Self::Tof,
            "TP" => Self::Tp,
            "CTU" => Self::Ctu,
            "CTD" => Self::Ctd,
            "CTUD" => Self::Ctud,
            "R_TRIG" => Self::RTrig,
            "F_TRIG" => Self::FTrig,
            "SR" => Self::Sr,
            "RS" => Self::Rs,
            _ => {
                if !identifier(trimmed)
                    || Self::reserved_word(trimmed)
                    || literal(trimmed).is_some()
                {
                    return Err(format!("Tipo de variável inválido: '{trimmed}'"));
                }
                Self::Named(trimmed.to_owned())
            }
        })
    }
}

impl Serialize for PouType {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for PouType {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

/// One declared interface variable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PouVar {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: PouType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
}

impl PouVar {
    pub fn new(name: impl Into<String>, ty: PouType) -> Self {
        Self {
            name: name.into(),
            ty,
            initial: None,
            comment: String::new(),
        }
    }

    pub fn with_initial(mut self, initial: impl Into<String>) -> Self {
        self.initial = Some(initial.into());
        self
    }

    pub fn with_comment(mut self, comment: impl Into<String>) -> Self {
        self.comment = comment.into();
        self
    }

    /// Parses and validates the declared initial value, if any.
    pub fn initial_value(&self) -> Result<Option<Value>, String> {
        let Some(raw) = self.initial.as_deref() else {
            return Ok(None);
        };
        let Some(kind) = self.ty.data_type() else {
            return Err(format!(
                "Variável '{}' ({}) não aceita valor inicial",
                self.name, self.ty
            ));
        };
        parse_pou_initial(raw, kind, &self.name).map(Some)
    }
}

/// Declared interface of a POU, split by IEC declaration section.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PouInterface {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<PouVar>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<PouVar>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub inouts: Vec<PouVar>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub locals: Vec<PouVar>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub temps: Vec<PouVar>,
}

impl PouInterface {
    pub fn is_empty(&self) -> bool {
        self.inputs.is_empty()
            && self.outputs.is_empty()
            && self.inouts.is_empty()
            && self.locals.is_empty()
            && self.temps.is_empty()
    }

    pub fn section(&self, section: PouSection) -> &[PouVar] {
        match section {
            PouSection::Input => &self.inputs,
            PouSection::Output => &self.outputs,
            PouSection::InOut => &self.inouts,
            PouSection::Local => &self.locals,
            PouSection::Temp => &self.temps,
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (PouSection, &PouVar)> {
        [
            (PouSection::Input, self.inputs.as_slice()),
            (PouSection::Output, self.outputs.as_slice()),
            (PouSection::InOut, self.inouts.as_slice()),
            (PouSection::Local, self.locals.as_slice()),
            (PouSection::Temp, self.temps.as_slice()),
        ]
        .into_iter()
        .flat_map(|(section, vars)| vars.iter().map(move |var| (section, var)))
    }

    pub fn get(&self, name: &str) -> Option<(PouSection, &PouVar)> {
        self.iter().find(|(_, var)| var.name == name)
    }

    /// Formal parameters in positional call order (`VAR_INPUT`, `VAR_OUTPUT`,
    /// `VAR_IN_OUT`), used by Ladder calls. `VAR` and `VAR_TEMP` are internal.
    pub fn pins(&self) -> impl Iterator<Item = (PouSection, &PouVar)> {
        self.iter().filter(|(section, _)| {
            matches!(
                section,
                PouSection::Input | PouSection::Output | PouSection::InOut
            )
        })
    }

    pub fn pin_count(&self) -> usize {
        self.inputs.len() + self.outputs.len() + self.inouts.len()
    }

    pub fn validate(&self, kind: PouKind, profile: &Profile) -> Result<(), String> {
        let mut names = BTreeSet::new();
        for (section, var) in self.iter() {
            validate_var_name(&var.name, profile)?;
            if !names.insert(var.name.as_str()) {
                return Err(format!("Variável duplicada na interface: '{}'", var.name));
            }
            match &var.ty {
                ty if ty.is_scalar() => {}
                ty if ty.is_named() => {
                    if kind != PouKind::FunctionBlock || section != PouSection::Local {
                        return Err(format!(
                            "Instância '{}' de tipo {} só pode ser declarada em VAR de um FB",
                            var.name, ty
                        ));
                    }
                }
                ty => {
                    if kind == PouKind::Function
                        && section != PouSection::Local
                        && section != PouSection::Temp
                    {
                        return Err(format!(
                            "Pino '{}' de função precisa ser escalar, não {}",
                            var.name, ty
                        ));
                    }
                    if section != PouSection::Local && section != PouSection::Temp {
                        return Err(format!(
                            "Pino '{}' precisa ser escalar, não {}",
                            var.name, ty
                        ));
                    }
                }
            }
            var.initial_value()
                .map_err(|error| format!("{} em {}: {error}", section, var.name))?;
        }
        Ok(())
    }

    /// Collects every problem in this interface (invalid or duplicate names,
    /// misplaced non-scalar pins or named FB instances and invalid or
    /// unsupported initial values) as field-level diagnostics, without
    /// compiling any body. Order follows the sections in [`Self::iter`].
    /// Named FB types are checked against the project POUs by
    /// [`diagnose_pous`].
    pub fn diagnose(&self, kind: PouKind, profile: &Profile) -> Vec<InterfaceDiagnostic> {
        let mut out = Vec::new();
        let mut names: BTreeMap<&str, PouSection> = BTreeMap::new();
        for (section, var) in self.iter() {
            let mut push = |msg: String| {
                out.push(InterfaceDiagnostic {
                    severity: Severity::Error,
                    section,
                    var: var.name.clone(),
                    msg,
                });
            };
            if let Err(msg) = validate_var_name(&var.name, profile) {
                push(msg);
            }
            if let Some(first) = names.insert(var.name.as_str(), section) {
                push(format!(
                    "Variável duplicada na interface: '{}' (já declarada em {})",
                    var.name, first
                ));
            }
            match &var.ty {
                ty if ty.is_scalar() => {}
                ty if ty.is_named() => {
                    if kind != PouKind::FunctionBlock || section != PouSection::Local {
                        push(format!(
                            "Instância '{}' de tipo {} só pode ser declarada em VAR de um FB",
                            var.name, ty
                        ));
                    }
                }
                ty => {
                    if kind == PouKind::Function
                        && section != PouSection::Local
                        && section != PouSection::Temp
                    {
                        push(format!(
                            "Pino '{}' de função precisa ser escalar, não {}",
                            var.name, ty
                        ));
                    } else if section != PouSection::Local && section != PouSection::Temp {
                        push(format!(
                            "Pino '{}' precisa ser escalar, não {}",
                            var.name, ty
                        ));
                    }
                }
            }
            if let Err(error) = var.initial_value() {
                push(format!("{} em {}: {error}", section, var.name));
            }
        }
        out
    }
}

fn validate_var_name(name: &str, profile: &Profile) -> Result<(), String> {
    if !identifier(name) {
        return Err(format!("Nome de variável inválido: '{name}'"));
    }
    if literal(name).is_some() || profile.address(name).is_ok() || profile.timer_bit(name).is_some()
    {
        return Err(format!("Nome de variável reservado: '{name}'"));
    }
    if PouType::reserved_word(name)
        || profile
            .instructions
            .iter()
            .any(|op| op.eq_ignore_ascii_case(name))
    {
        return Err(format!("Nome de variável reservado: '{name}'"));
    }
    Ok(())
}

fn parse_pou_initial(raw: &str, kind: DataType, name: &str) -> Result<Value, String> {
    let trimmed = raw.trim();
    let fail = || format!("Valor inicial '{trimmed}' inválido para '{name}' ({kind:?})");
    if trimmed.is_empty() {
        return Err(format!("Valor inicial vazio para '{name}'"));
    }
    if let Some(value) = literal(trimmed) {
        if value.kind() == kind {
            return Ok(value);
        }
        match (value, kind) {
            (Value::Int(0), DataType::Bool) | (Value::DInt(0), DataType::Bool) => {
                return Ok(Value::Bool(false));
            }
            (Value::Int(1), DataType::Bool) | (Value::DInt(1), DataType::Bool) => {
                return Ok(Value::Bool(true));
            }
            (Value::Int(value), DataType::DInt) => return Ok(Value::DInt(i32::from(value))),
            (Value::Int(value), DataType::Real) => return Ok(Value::Real(f32::from(value))),
            (Value::Int(value), DataType::Time) if value >= 0 => {
                return Ok(Value::Time(value as u64));
            }
            (Value::DInt(value), DataType::Int) => {
                return i16::try_from(value).map(Value::Int).map_err(|_| fail());
            }
            (Value::DInt(value), DataType::Real) => return Ok(Value::Real(value as f32)),
            (Value::DInt(value), DataType::Time) if value >= 0 => {
                return Ok(Value::Time(value as u64));
            }
            _ => {}
        }
    }
    match kind {
        DataType::Bool => match trimmed.to_ascii_lowercase().as_str() {
            "true" | "1" | "on" => Ok(Value::Bool(true)),
            "false" | "0" | "off" => Ok(Value::Bool(false)),
            _ => Err(fail()),
        },
        DataType::Int => trimmed.parse::<i16>().map(Value::Int).map_err(|_| fail()),
        DataType::DInt => trimmed.parse::<i32>().map(Value::DInt).map_err(|_| fail()),
        DataType::Real => trimmed
            .parse::<f32>()
            .ok()
            .filter(|value| value.is_finite())
            .map(Value::Real)
            .ok_or_else(fail),
        DataType::Time => trimmed.parse::<u64>().map(Value::Time).map_err(|_| fail()),
    }
}

/// Body language of a POU.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PouBody {
    Ladder(Diagram),
    St(String),
}

/// One project POU.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pou {
    pub name: String,
    pub kind: PouKind,
    #[serde(default, skip_serializing_if = "PouInterface::is_empty")]
    pub interface: PouInterface,
    pub body: PouBody,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
}

impl Pou {
    pub fn new(name: impl Into<String>, kind: PouKind, body: PouBody) -> Self {
        Self {
            name: name.into(),
            kind,
            interface: PouInterface::default(),
            body,
            comment: String::new(),
        }
    }

    pub fn program(name: impl Into<String>, body: PouBody) -> Self {
        Self::new(name, PouKind::Program, body)
    }

    pub fn function_block(name: impl Into<String>, interface: PouInterface, body: PouBody) -> Self {
        Self::new(name, PouKind::FunctionBlock, body).with_interface(interface)
    }

    pub fn function(name: impl Into<String>, interface: PouInterface, body: PouBody) -> Self {
        Self::new(name, PouKind::Function, body).with_interface(interface)
    }

    pub fn with_interface(mut self, interface: PouInterface) -> Self {
        self.interface = interface;
        self
    }

    pub fn with_comment(mut self, comment: impl Into<String>) -> Self {
        self.comment = comment.into();
        self
    }

    pub fn validate(&self, profile: &Profile) -> Result<(), String> {
        if !identifier(&self.name) {
            return Err(format!("Nome de POU inválido: '{}'", self.name));
        }
        if literal(&self.name).is_some()
            || profile.address(&self.name).is_ok()
            || profile.timer_bit(&self.name).is_some()
        {
            return Err(format!("Nome de POU reservado: '{}'", self.name));
        }
        if PouType::reserved_word(&self.name)
            || profile
                .instructions
                .iter()
                .any(|op| op.eq_ignore_ascii_case(&self.name))
        {
            return Err(format!("Nome de POU reservado: '{}'", self.name));
        }
        if self.kind == PouKind::Program && self.name != "Main" {
            return Err(format!(
                "O POU de programa deve se chamar Main, não '{}'",
                self.name
            ));
        }
        self.interface.validate(self.kind, profile)
    }

    /// Collects every problem in this POU without compiling its body: name,
    /// kind (`PROGRAM` is rejected in `pous`), duplicate name, interface
    /// fields and named FB types. `all` is the POU list it belongs to
    /// (`project.pous`, including `self` when saved, or the project list for a
    /// new candidate); each diagnostic has origin `Pou(name)`, line/column 1:1.
    pub fn diagnose(&self, all: &[Pou], profile: &Profile) -> Vec<PouDiagnostic> {
        let origin = PouOrigin::Pou(self.name.clone());
        let mut out = Vec::new();
        let mut push = |msg: String| {
            out.push(PouDiagnostic::error(origin.clone(), 1, 1, msg));
        };
        if !identifier(&self.name) {
            push(format!("Nome de POU inválido: '{}'", self.name));
        } else if literal(&self.name).is_some()
            || profile.address(&self.name).is_ok()
            || profile.timer_bit(&self.name).is_some()
            || PouType::reserved_word(&self.name)
            || profile
                .instructions
                .iter()
                .any(|op| op.eq_ignore_ascii_case(&self.name))
        {
            push(format!("Nome de POU reservado: '{}'", self.name));
        }
        if self.kind == PouKind::Program {
            if self.name != "Main" {
                push(format!(
                    "O POU de programa deve se chamar Main, não '{}'",
                    self.name
                ));
            }
            push(format!(
                "POU '{}' é um PROGRAM; o Main fica em program/st, não em pous",
                self.name
            ));
        }
        let duplicate = all
            .iter()
            .any(|other| !std::ptr::eq(other, self) && other.name == self.name);
        if duplicate {
            push(format!("POU duplicado: '{}'", self.name));
        }
        for issue in self.interface.diagnose(self.kind, profile) {
            push(issue.msg);
        }
        for (_, var) in self.interface.iter() {
            if let PouType::Named(type_name) = &var.ty {
                let target = all.iter().find(|other| other.name == *type_name);
                match target.map(|pou| pou.kind) {
                    Some(PouKind::FunctionBlock) => {}
                    Some(_) => push(format!(
                        "'{type_name}' não é um bloco de função (FB) para a instância '{}' de '{}'",
                        var.name, self.name
                    )),
                    None => push(format!(
                        "POU '{}' declara '{}' com tipo de FB desconhecido '{}'",
                        self.name, var.name, type_name
                    )),
                }
            }
        }
        out
    }
}

/// Validates `Project.pous`: unique names, valid schemas and only function
/// blocks or functions (`PROGRAM Main` lives in `program`/`st`).
pub fn validate_pous(pous: &[Pou], profile: &Profile) -> Result<(), Error> {
    let mut names = BTreeSet::new();
    let mut kinds = BTreeMap::new();
    for pou in pous {
        pou.validate(profile).map_err(Error::Invalid)?;
        if pou.kind == PouKind::Program {
            return Err(Error::Invalid(format!(
                "POU '{}' é um PROGRAM; o Main fica em program/st, não em pous",
                pou.name
            )));
        }
        if !names.insert(pou.name.as_str()) {
            return Err(Error::Invalid(format!("POU duplicado: '{}'", pou.name)));
        }
        kinds.insert(pou.name.as_str(), pou.kind);
    }
    for pou in pous {
        for (_, var) in pou.interface.iter() {
            if let PouType::Named(type_name) = &var.ty {
                match kinds.get(type_name.as_str()) {
                    Some(PouKind::FunctionBlock) => {}
                    Some(_) => {
                        return Err(Error::Invalid(format!(
                            "'{type_name}' não é um bloco de função (FB) para a instância '{}' de '{}'",
                            var.name, pou.name
                        )));
                    }
                    None => {
                        return Err(Error::Invalid(format!(
                            "POU '{}' declara '{}' com tipo de FB desconhecido '{}'",
                            pou.name, var.name, type_name
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Collects every problem in a project POU list (`Project.pous`) without
/// compiling any body, each tagged with origin `Pou(name)`. Unlike
/// [`validate_pous`], it reports all POUs, duplicate names, invalid or
/// duplicate interface fields, incompatible initial values and unknown or
/// non-FB types instead of stopping at the first error.
pub fn diagnose_pous(pous: &[Pou], profile: &Profile) -> Vec<PouDiagnostic> {
    let mut out = Vec::new();
    for pou in pous {
        out.extend(pou.diagnose(pous, profile));
    }
    out
}

/// A variable bound to a concrete hidden PLC address for one POU instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundVar {
    pub ty: PouType,
    pub address: Address,
}

/// Bindings available while compiling one POU body or call site.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PouBindings {
    pub vars: BTreeMap<String, BoundVar>,
    pub instances: BTreeMap<String, FbInstance>,
}

/// A persistent function-block instance: one instance DB and one queued body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FbInstance {
    pub key: String,
    pub type_name: String,
    pub interface: PouInterface,
    pub vars: BTreeMap<String, BoundVar>,
    /// Placeholder target (`pou_call_target(id)`) of the instance routine.
    pub target: usize,
    pub db: u32,
}

impl FbInstance {
    pub fn var(&self, name: &str) -> Option<&BoundVar> {
        self.vars.get(name)
    }
}

/// Actual argument supplied to a user POU call by the ST compiler. `input`
/// carries the value copied into an input/inout field before the call; `output`
/// carries the writable destination that receives an output/inout field after
/// the call.
#[derive(Debug, Clone, PartialEq)]
pub struct PouCallArg {
    pub name: String,
    pub input: Option<Operand>,
    pub output: Option<Operand>,
}

/// One lowered IR block returned by [`PouCallHost`]. The compiler turns each
/// block into a `clp_core::Node` at the supplied source span.
#[derive(Debug, Clone, PartialEq)]
pub struct PouCallBlock {
    pub op: String,
    pub operands: Vec<Operand>,
}

/// Host contract used by the Structured Text compiler (and shared by the
/// Ladder path) to resolve user POU declarations and calls into the same IR.
pub trait PouCallHost {
    fn has_pou(&self, name: &str) -> bool;
    fn pou(&self, name: &str) -> Option<&Pou>;
    fn pou_kind(&self, name: &str) -> Option<PouKind> {
        self.pou(name).map(|pou| pou.kind)
    }

    /// Declares (or returns the already declared) persistent FB instance in
    /// the current call scope and reserves its DB and body routine.
    fn declare_fb_instance(
        &mut self,
        type_name: &str,
        instance_name: &str,
    ) -> Result<FbInstance, String>;

    /// Lowers a call through a declared FB instance into input copies, a CALL
    /// to the instance routine and output copies.
    fn call_fb_instance(
        &mut self,
        instance: &FbInstance,
        args: Vec<PouCallArg>,
    ) -> Result<Vec<PouCallBlock>, String>;

    /// Declares call-site scratch and lowers a call to a function POU.
    fn call_function(
        &mut self,
        callee: &str,
        args: Vec<PouCallArg>,
    ) -> Result<Vec<PouCallBlock>, String>;
}

/// One function-block instance data block in a compiled project.
#[derive(Debug, Clone, PartialEq)]
pub struct DbField {
    pub instance: String,
    pub db: u32,
    pub name: String,
    pub section: PouSection,
    pub ty: PouType,
    pub address: Address,
    pub byte: usize,
    pub bit: u8,
    pub symbol: String,
    /// Value written on a cold restart (or warm start when not retained).
    pub initial: Value,
}

impl DbField {
    /// Siemens DB address (`DB1.DBX0.0`, `DB1.DBW2`, `DB1.DBD4`).
    pub fn siemens_label(&self) -> String {
        match self.ty.data_type() {
            Some(DataType::Bool) => format!("DB{}.DBX{}.{}", self.db, self.byte, self.bit),
            Some(DataType::Int) => format!("DB{}.DBW{}", self.db, self.byte),
            Some(DataType::DInt | DataType::Real | DataType::Time) => {
                format!("DB{}.DBD{}", self.db, self.byte)
            }
            _ => format!("DB{}.DBX{}.{}", self.db, self.byte, self.bit),
        }
    }

    /// `U1.Count` style symbol used by every profile and as the Siemens symbol.
    pub fn symbol(&self) -> &str {
        &self.symbol
    }

    /// Canonical display label for the profile.
    pub fn label(&self, profile: &Profile) -> String {
        if profile.syntax == Syntax::Siemens {
            self.siemens_label()
        } else {
            self.symbol.clone()
        }
    }
}

/// One FB instance DB (fields plus internal timer/counter labels).
#[derive(Debug, Clone, PartialEq)]
pub struct DbInstance {
    pub number: u32,
    pub name: String,
    pub type_name: String,
    pub fields: BTreeMap<String, DbField>,
    pub timers: Vec<String>,
    pub counters: Vec<String>,
}

/// All instance DB metadata of a compiled project.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InstanceDbs {
    instances: BTreeMap<String, DbInstance>,
    by_number: BTreeMap<u32, String>,
    fields_by_address: BTreeMap<Address, DbField>,
    aliases: BTreeMap<String, Address>,
}

impl InstanceDbs {
    pub fn instances(&self) -> impl Iterator<Item = &DbInstance> {
        self.instances.values()
    }

    pub fn instance(&self, name: &str) -> Option<&DbInstance> {
        self.instances.get(name)
    }

    pub fn by_number(&self, number: u32) -> Option<&DbInstance> {
        self.by_number
            .get(&number)
            .and_then(|name| self.instances.get(name))
    }

    pub fn fields(&self) -> impl Iterator<Item = &DbField> {
        self.fields_by_address.values()
    }

    pub fn field_at(&self, address: Address) -> Option<&DbField> {
        self.fields_by_address.get(&address)
    }

    pub fn addresses(&self) -> impl Iterator<Item = Address> + '_ {
        self.fields_by_address.keys().copied()
    }

    pub fn len(&self) -> usize {
        self.instances.len()
    }

    pub fn is_empty(&self) -> bool {
        self.instances.is_empty()
    }

    /// Resolves a symbol (`U1.Count`) or, on Siemens, a DB address
    /// (`DB1.DBX0.0`/`DB1.DBW2`/`DB1.DBD4`).
    pub fn resolve(&self, token: &str) -> Option<Address> {
        if let Some(&address) = self.aliases.get(token) {
            return Some(address);
        }
        let upper = token.to_ascii_uppercase();
        if upper.starts_with("DB") {
            for (alias, &address) in &self.aliases {
                if alias.eq_ignore_ascii_case(&upper) {
                    return Some(address);
                }
            }
        }
        None
    }

    /// Resolves an instance selector by symbol (`U1`) or DB number (`DB1`).
    pub fn resolve_instance(&self, token: &str) -> Option<&DbInstance> {
        if let Some(instance) = self.instances.get(token) {
            return Some(instance);
        }
        let rest = token
            .strip_prefix("DB")
            .or_else(|| token.strip_prefix("db"))?;
        let number: u32 = rest.parse().ok()?;
        let name = self.by_number.get(&number)?;
        self.instances.get(name)
    }

    /// Canonical label of an instance DB field for the active profile.
    pub fn label(&self, address: Address, profile: &Profile) -> Option<String> {
        self.fields_by_address
            .get(&address)
            .map(|field| field.label(profile))
    }

    pub(crate) fn register_instance(
        &mut self,
        number: u32,
        name: &str,
        type_name: &str,
    ) -> Result<(), String> {
        if self.instances.contains_key(name) {
            return Err(format!("Instância duplicada: {name}"));
        }
        self.by_number.insert(number, name.to_owned());
        self.instances.insert(
            name.to_owned(),
            DbInstance {
                number,
                name: name.to_owned(),
                type_name: type_name.to_owned(),
                fields: BTreeMap::new(),
                timers: Vec::new(),
                counters: Vec::new(),
            },
        );
        Ok(())
    }

    pub(crate) fn add_timer(&mut self, instance: &str, label: String) {
        if let Some(db) = self.instances.get_mut(instance) {
            db.timers.push(label);
        }
    }

    pub(crate) fn add_counter(&mut self, instance: &str, label: String) {
        if let Some(db) = self.instances.get_mut(instance) {
            db.counters.push(label);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add_field(
        &mut self,
        instance: &str,
        db: u32,
        name: &str,
        section: PouSection,
        ty: PouType,
        address: Address,
        byte: usize,
        bit: u8,
        initial: Value,
        siemens_alias: bool,
    ) -> Result<(), String> {
        let symbol = format!("{instance}.{name}");
        let field = DbField {
            instance: instance.to_owned(),
            db,
            name: name.to_owned(),
            section,
            ty,
            address,
            byte,
            bit,
            symbol: symbol.clone(),
            initial,
        };
        if self.aliases.contains_key(&symbol) {
            return Err(format!("Campo de instância duplicado: {symbol}"));
        }
        self.aliases.insert(symbol, address);
        if siemens_alias {
            self.aliases.insert(field.siemens_label(), address);
            let upper = field.siemens_label().to_ascii_uppercase();
            self.aliases.entry(upper).or_insert(address);
        }
        self.fields_by_address.insert(address, field.clone());
        if let Some(db) = self.instances.get_mut(instance) {
            db.fields.insert(name.to_owned(), field);
        }
        Ok(())
    }
}

/// One queued POU body to compile after call sites were discovered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PouJob {
    pub id: usize,
    pub key: String,
    pub pou_name: String,
    pub kind: PouKind,
    pub body: PouBody,
    pub interface: PouInterface,
    pub bindings: PouBindings,
    pub target: usize,
    pub db: Option<u32>,
}

/// Temporary check that a POU name can be used as a user type.
pub fn validate_pou_type_name(name: &str, profile: &Profile) -> Result<(), String> {
    if !identifier(name) || literal(name).is_some() || profile.address(name).is_ok() {
        return Err(format!("Tipo de POU inválido: '{name}'"));
    }
    if PouType::reserved_word(name) {
        return Err(format!("Tipo de POU reservado: '{name}'"));
    }
    if profile
        .instructions
        .iter()
        .any(|op| op.eq_ignore_ascii_case(name))
    {
        return Err(format!("Tipo de POU reservado: '{name}'"));
    }
    Ok(())
}
