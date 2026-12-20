//! Declarative lessons in TOML (F5).
//!
//! A lesson is a self-contained `.toml` file with stable metadata, field
//! terminals, tiered hints, optional starter/solution code and one or more
//! virtual-clock test scenarios. The plan's step list is compiled to the same
//! [`Scenario`] events and assertions used by the existing runner, so the
//! evaluator and the rest of the simulator share one execution path.
use crate::tours::TourTarget;
use crate::{AlarmConfig, Error, Project, Result, Scalar, Scenario};
use clp_ladder::{Diagram, Tags};
use clp_plant::{ContactForm, FieldDevice, IoElement, IoKind};
use clp_profiles::Profile;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// Pedagogical level of a lesson.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub enum LessonLevel {
    #[serde(rename = "basico", alias = "basic")]
    #[default]
    Basic,
    #[serde(rename = "intermediario", alias = "intermediate")]
    Intermediate,
    #[serde(rename = "avancado", alias = "advanced")]
    Advanced,
}

/// Language of the lesson code blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LessonLanguage {
    #[serde(rename = "ladder", alias = "lad")]
    #[default]
    Ladder,
    #[serde(rename = "st", alias = "texto_estruturado")]
    St,
}

/// Physical contact form of a field terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PhysicalContact {
    #[serde(rename = "NA", alias = "na", alias = "normally_open")]
    NormallyOpen,
    #[serde(rename = "NF", alias = "nf", alias = "normally_closed")]
    NormallyClosed,
}

impl From<PhysicalContact> for ContactForm {
    fn from(value: PhysicalContact) -> Self {
        match value {
            PhysicalContact::NormallyOpen => Self::NormallyOpen,
            PhysicalContact::NormallyClosed => Self::NormallyClosed,
        }
    }
}

impl From<ContactForm> for PhysicalContact {
    fn from(value: ContactForm) -> Self {
        match value {
            ContactForm::NormallyOpen => Self::NormallyOpen,
            ContactForm::NormallyClosed => Self::NormallyClosed,
        }
    }
}

/// Field device kind of a terminal declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BorneKind {
    Pulsante,
    Trava,
    Chave,
    Seletora,
    Potenciometro,
    SensorPnp,
    SensorNpn,
    FimDeCurso,
    ReleTermico,
    ContatoAuxiliar,
    Transmissor,
    Bobina,
    Lampada,
    Buzina,
    Motor,
    #[serde(alias = "valvula")]
    Solenoide,
    Display,
    Cilindro,
    Atuador,
}

impl BorneKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pulsante => "Botoeira pulsante",
            Self::Trava => "Botoeira com trava",
            Self::Chave => "Chave",
            Self::Seletora => "Seletora",
            Self::Potenciometro => "Potenciômetro",
            Self::SensorPnp => "Sensor PNP",
            Self::SensorNpn => "Sensor NPN",
            Self::FimDeCurso => "Fim de curso",
            Self::ReleTermico => "Relé térmico",
            Self::ContatoAuxiliar => "Contato auxiliar",
            Self::Transmissor => "Transmissor analógico",
            Self::Bobina => "Bobina de contator",
            Self::Lampada => "Lâmpada",
            Self::Buzina => "Buzina",
            Self::Motor => "Motor",
            Self::Solenoide => "Válvula ou solenoide",
            Self::Display => "Display",
            Self::Cilindro => "Cilindro",
            Self::Atuador => "Atuador analógico",
        }
    }

    pub fn from_field_device(device: FieldDevice) -> Self {
        match device {
            FieldDevice::PushButton => Self::Pulsante,
            FieldDevice::EmergencyStop => Self::Trava,
            FieldDevice::Selector => Self::Seletora,
            FieldDevice::LimitSwitch => Self::FimDeCurso,
            FieldDevice::PnpSensor => Self::SensorPnp,
            FieldDevice::NpnSensor => Self::SensorNpn,
            FieldDevice::ContactorAux => Self::ContatoAuxiliar,
            FieldDevice::ThermalRelay => Self::ReleTermico,
            FieldDevice::AnalogTransmitter => Self::Transmissor,
            FieldDevice::ContactorCoil => Self::Bobina,
            FieldDevice::Lamp => Self::Lampada,
            FieldDevice::Horn => Self::Buzina,
            FieldDevice::Solenoid => Self::Solenoide,
            FieldDevice::Drive => Self::Atuador,
        }
    }

    pub fn from_io_kind(kind: IoKind) -> Self {
        match kind {
            IoKind::Button { form, latching } => {
                if latching && form == ContactForm::NormallyClosed {
                    Self::Trava
                } else {
                    Self::Pulsante
                }
            }
            IoKind::Switch => Self::Chave,
            IoKind::Selector { .. } => Self::Seletora,
            IoKind::Potentiometer => Self::Potenciometro,
            IoKind::Lamp => Self::Lampada,
            IoKind::Buzzer => Self::Buzina,
            IoKind::Display => Self::Display,
            IoKind::Motor => Self::Motor,
            IoKind::Cylinder { .. } => Self::Cilindro,
        }
    }

    fn free_kind(
        self,
        contact: Option<PhysicalContact>,
        latching: Option<bool>,
        positions: Option<u8>,
    ) -> Result<IoKind> {
        let form = contact.map(ContactForm::from);
        match self {
            Self::Pulsante => Ok(IoKind::Button {
                form: form.unwrap_or(ContactForm::NormallyOpen),
                latching: latching.unwrap_or(false),
            }),
            Self::Trava => Ok(IoKind::Button {
                form: form.unwrap_or(ContactForm::NormallyClosed),
                latching: latching.unwrap_or(true),
            }),
            Self::Chave => Ok(IoKind::Switch),
            Self::Seletora => Ok(IoKind::Selector {
                positions: positions.unwrap_or(3),
            }),
            Self::Potenciometro => Ok(IoKind::Potentiometer),
            Self::Lampada => Ok(IoKind::Lamp),
            Self::Buzina => Ok(IoKind::Buzzer),
            Self::Display => Ok(IoKind::Display),
            Self::Motor => Ok(IoKind::Motor),
            Self::Cilindro => Ok(IoKind::Cylinder {
                limit_switches: true,
            }),
            other => Err(Error::Invalid(format!(
                "no painel livre, o tipo '{}' não é um dispositivo de E/S suportado",
                other.label()
            ))),
        }
    }
}

/// Declarative lesson metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LessonMeta {
    pub id: String,
    #[serde(rename = "titulo")]
    pub title: String,
    #[serde(rename = "objetivo")]
    pub objective: String,
    #[serde(default)]
    pub nivel: LessonLevel,
    #[serde(rename = "marca_padrao", default = "default_profile_id")]
    pub default_profile: String,
    pub planta: String,
    #[serde(default)]
    pub linguagem: LessonLanguage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duracao: Option<String>,
    #[serde(
        rename = "aula_relacionada",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub related_lesson: Option<String>,
}

fn default_profile_id() -> String {
    "iec".into()
}

/// Theory and tiered hints shown with the lesson.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LessonTheory {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub resumo: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dicas: Vec<String>,
}

impl LessonTheory {
    fn is_empty(&self) -> bool {
        self.resumo.trim().is_empty() && self.dicas.is_empty()
    }
}

/// A field terminal (or free-panel device) declared by the lesson.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Borne {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub porta: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entrada: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saida: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub simbolo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tipo: Option<BorneKind>,
    #[serde(
        rename = "contato_fisico",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub contact: Option<PhysicalContact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub posicoes: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub travamento: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub papel: Option<String>,
}

impl Borne {
    fn address(&self) -> Option<&str> {
        self.entrada.as_deref().or(self.saida.as_deref())
    }
}

/// Code block of a lesson (starter or reference solution).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodeBlock {
    pub formato: LessonLanguage,
    pub conteudo: String,
}

/// Timing and plant variation shared by the lesson test scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationSpec {
    pub seed: u64,
    pub scan_ms: u64,
    pub step_ms: u64,
    #[serde(skip_serializing_if = "VariationSpec::is_zero")]
    pub variation: VariationSpec,
}

impl Default for SimulationSpec {
    fn default() -> Self {
        Self {
            seed: 42,
            scan_ms: 10,
            step_ms: 5,
            variation: VariationSpec::default(),
        }
    }
}

/// Plant variation values; zero fields are omitted from serialized lessons.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VariationSpec {
    #[serde(skip_serializing_if = "is_zero")]
    pub spread: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub noise: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub drift_per_s: f64,
}

fn is_zero(value: &f64) -> bool {
    *value == 0.0
}

impl VariationSpec {
    fn is_zero(&self) -> bool {
        self.spread == 0.0 && self.noise == 0.0 && self.drift_per_s == 0.0
    }

    pub fn to_variation(self) -> clp_plant::Variation {
        clp_plant::Variation {
            spread: self.spread,
            noise: self.noise,
            drift_per_s: self.drift_per_s,
        }
    }

    pub fn from_variation(value: clp_plant::Variation) -> Self {
        Self {
            spread: value.spread,
            noise: value.noise,
            drift_per_s: value.drift_per_s,
        }
    }
}

/// One step of a test scenario: an action or an assertion.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acao: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assercao: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alvo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub borne: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valor: Option<Scalar>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub esperado: Option<Scalar>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duracao_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub falha: Option<String>,
    #[serde(default, alias = "expressao", skip_serializing_if = "Option::is_none")]
    pub expr: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tipo: Option<String>,
    #[serde(default, alias = "at_ms", skip_serializing_if = "Option::is_none")]
    pub em_ms: Option<u64>,
    #[serde(default, alias = "message", skip_serializing_if = "Option::is_none")]
    pub mensagem: Option<String>,
    #[serde(default, alias = "hints", skip_serializing_if = "Vec::is_empty")]
    pub dicas: Vec<String>,
}

/// A virtual-clock test scenario of a lesson.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestScenario {
    pub nome: String,
    #[serde(default)]
    pub falha_msg: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duracao_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dicas: Vec<String>,
    #[serde(default)]
    pub passos: Vec<Step>,
}

/// Result of compiling a test scenario's steps for the shared runner.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledScenario {
    pub events: Vec<crate::Event>,
    pub assertions: Vec<crate::Assertion>,
    pub duration_ms: u64,
}

/// One failed assertion of a test scenario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScenarioFailure {
    /// Assertion message declared by the lesson step, when present.
    pub mensagem: String,
    /// Expected condition (the compiled assertion expression).
    pub esperado: String,
    /// Values observed by the runner when the assertion failed.
    pub observado: Vec<String>,
    /// Virtual time of the failed assertion, in milliseconds.
    pub em_ms: u64,
}

/// Result of one test scenario validated on the virtual clock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScenarioResult {
    pub nome: String,
    pub passed: bool,
    /// Pedagogical failure message from the lesson; `None` when the scenario passed.
    pub falha_msg: Option<String>,
    /// Percentage of assertions passed in this scenario (0..=100).
    pub nota: u8,
    pub checks_passed: u32,
    pub checks_total: u32,
    /// Virtual time of the first failed assertion, when one failed.
    pub failed_at_ms: Option<u64>,
    /// Values observed by the failed assertions.
    pub observed: Vec<String>,
    /// Structured details of each failed assertion.
    pub failures: Vec<ScenarioFailure>,
    /// Scenario-level hints declared by the lesson (`[[cenarios_teste]].dicas`).
    pub dicas: Vec<String>,
}

/// Result of running every test scenario of a lesson against a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LessonReport {
    pub lesson_id: String,
    pub scenarios: Vec<ScenarioResult>,
    /// 0 when any scenario fails; otherwise 3 without hints, 2 with one hint, 1 with two or more.
    pub stars: u8,
    pub hints_used: u32,
    pub checks_passed: u32,
    pub checks_total: u32,
    /// First compilation/execution error when a scenario could not run.
    pub error: Option<String>,
    pub feedback: String,
}

impl LessonReport {
    /// True when every test scenario ran and all assertions passed.
    pub fn passed(&self) -> bool {
        self.error.is_none()
            && !self.scenarios.is_empty()
            && self.checks_total > 0
            && self.scenarios.iter().all(|scenario| scenario.passed)
    }

    /// Number of test scenarios that passed.
    pub fn completed(&self) -> usize {
        self.scenarios
            .iter()
            .filter(|scenario| scenario.passed)
            .count()
    }
}

fn to_u32(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

impl TestScenario {
    /// Checks and compiles the step list, resolving fault targets against `base` when present.
    fn compile_steps(&self, base: Option<&Project>) -> Result<CompiledScenario> {
        let context = base.map(CompileContext::from_project).transpose()?;
        let mut events = Vec::new();
        let mut assertions = Vec::new();
        let mut now = 0u64;
        for (index, step) in self.passos.iter().enumerate() {
            let where_ = format!("passo {}", index + 1);
            match (&step.acao, &step.assercao) {
                (Some(_), Some(_)) => {
                    return Err(Error::Invalid(format!(
                        "{where_}: use 'acao' ou 'assercao', não os dois"
                    )));
                }
                (None, None) => {
                    return Err(Error::Invalid(format!(
                        "{where_}: falta 'acao' ou 'assercao'"
                    )));
                }
                (Some(action), None) => {
                    let action = normalize_action(action)?;
                    match action {
                        ActionName::Advance => {
                            let ms = step.ms.ok_or_else(|| {
                                Error::Invalid(format!("{where_}: 'avancar_tempo' precisa de 'ms'"))
                            })?;
                            now = now.checked_add(ms).ok_or_else(|| {
                                Error::Invalid(format!("{where_}: tempo grande demais"))
                            })?;
                        }
                        ActionName::Press => {
                            let target = step_target(step, &where_)?;
                            events.push(crate::Event {
                                at_ms: now,
                                action: crate::Action::Set,
                                target,
                                value: Some(Scalar::Boolean(true)),
                                fault: None,
                            });
                            advance_by(step.duracao_ms, &mut now, &where_)?;
                        }
                        ActionName::ReleaseButton => {
                            let target = step_target(step, &where_)?;
                            events.push(crate::Event {
                                at_ms: now,
                                action: crate::Action::Set,
                                target,
                                value: Some(Scalar::Boolean(false)),
                                fault: None,
                            });
                            advance_by(step.duracao_ms, &mut now, &where_)?;
                        }
                        ActionName::Set => {
                            let target = step_target(step, &where_)?;
                            let value = step.valor.ok_or_else(|| {
                                Error::Invalid(format!("{where_}: 'set' precisa de 'valor'"))
                            })?;
                            events.push(crate::Event {
                                at_ms: now,
                                action: crate::Action::Set,
                                target,
                                value: Some(value),
                                fault: None,
                            });
                        }
                        ActionName::Force => {
                            let target = step_target(step, &where_)?;
                            let value = step.valor.ok_or_else(|| {
                                Error::Invalid(format!("{where_}: 'force' precisa de 'valor'"))
                            })?;
                            events.push(crate::Event {
                                at_ms: now,
                                action: crate::Action::Force,
                                target,
                                value: Some(value),
                                fault: None,
                            });
                        }
                        ActionName::Release => {
                            let target = step_target(step, &where_)?;
                            events.push(crate::Event {
                                at_ms: now,
                                action: crate::Action::Release,
                                target,
                                value: None,
                                fault: None,
                            });
                        }
                        ActionName::Fault => {
                            let raw = step_target_raw(step, &where_)?;
                            let target = context
                                .as_ref()
                                .map_or_else(|| Ok(raw.clone()), |ctx| ctx.port_target(&raw))?;
                            let fault = parse_fault(step.falha.as_deref().ok_or_else(|| {
                                Error::Invalid(format!(
                                    "{where_}: 'injetar_falha' precisa de 'falha'"
                                ))
                            })?)?;
                            events.push(crate::Event {
                                at_ms: now,
                                action: crate::Action::Fault,
                                target,
                                value: None,
                                fault: Some(fault),
                            });
                        }
                        ActionName::Clear => {
                            let raw = step_target_raw(step, &where_)?;
                            let target = context
                                .as_ref()
                                .map_or_else(|| Ok(raw.clone()), |ctx| ctx.port_target(&raw))?;
                            events.push(crate::Event {
                                at_ms: now,
                                action: crate::Action::Clear,
                                target,
                                value: None,
                                fault: None,
                            });
                        }
                        ActionName::Ack => {
                            let target = step_target(step, &where_)?;
                            if let Some(ctx) = &context
                                && !ctx.alarms.contains(target.trim())
                            {
                                return Err(Error::Invalid(format!(
                                    "{where_}: alarme '{target}' não existe"
                                )));
                            }
                            events.push(crate::Event {
                                at_ms: now,
                                action: crate::Action::Ack,
                                target,
                                value: None,
                                fault: None,
                            });
                        }
                        ActionName::AckAll => {
                            events.push(crate::Event {
                                at_ms: now,
                                action: crate::Action::AckAll,
                                target: String::new(),
                                value: None,
                                fault: None,
                            });
                        }
                    }
                }
                (None, Some(assertion)) => {
                    let assertion = normalize_assertion(assertion)?;
                    let expr = match assertion {
                        AssertionName::Expression => step
                            .expr
                            .as_deref()
                            .map(str::trim)
                            .filter(|expr| !expr.is_empty())
                            .map(str::to_owned)
                            .ok_or_else(|| {
                                Error::Invalid(format!(
                                    "{where_}: asserção de expressão precisa de 'expr'"
                                ))
                            })?,
                        AssertionName::Equals => {
                            let target = step.alvo.as_deref().ok_or_else(|| {
                                Error::Invalid(format!(
                                    "{where_}: asserção 'saida_igual' precisa de 'alvo'"
                                ))
                            })?;
                            let expected = step.esperado.ok_or_else(|| {
                                Error::Invalid(format!(
                                    "{where_}: asserção 'saida_igual' precisa de 'esperado'"
                                ))
                            })?;
                            format!("{target} == {}", scalar_literal(expected)?)
                        }
                    };
                    if step.dicas.iter().any(|hint| hint.trim().is_empty()) {
                        return Err(Error::Invalid(format!("{where_}: dica vazia na asserção")));
                    }
                    let (kind, at_ms) = assertion_time(step, now, &where_)?;
                    assertions.push(crate::Assertion {
                        kind,
                        at_ms,
                        expr,
                        message: step.mensagem.clone().unwrap_or_default(),
                        hints: step.dicas.clone(),
                    });
                }
            }
        }
        if assertions.is_empty() {
            return Err(Error::Invalid(
                "O cenário precisa de ao menos uma asserção".into(),
            ));
        }
        let latest_assertion = assertions
            .iter()
            .filter_map(|assertion| assertion.at_ms)
            .max()
            .unwrap_or(0);
        let latest_event = events.iter().map(|event| event.at_ms).max().unwrap_or(0);
        let duration_ms = self
            .duracao_ms
            .unwrap_or_else(|| now.max(latest_assertion).max(latest_event));
        if duration_ms == 0 {
            return Err(Error::Invalid(
                "A duração do cenário precisa ser maior que zero".into(),
            ));
        }
        for event in &events {
            if event.at_ms > duration_ms {
                return Err(Error::Invalid(format!(
                    "Evento em {} ms depois do fim do cenário ({} ms)",
                    event.at_ms, duration_ms
                )));
            }
        }
        for assertion in &assertions {
            if let Some(at_ms) = assertion.at_ms
                && at_ms > duration_ms
            {
                return Err(Error::Invalid(format!(
                    "Asserção em {at_ms} ms depois do fim do cenário ({duration_ms} ms)"
                )));
            }
        }
        Ok(CompiledScenario {
            events,
            assertions,
            duration_ms,
        })
    }

    /// Compiles this scenario to the runner's events and assertions.
    /// `base` provides the lesson wiring to resolve faults named by terminal address.
    pub fn compile(&self, base: &Project) -> Result<CompiledScenario> {
        self.compile_steps(Some(base))
    }
}

struct CompileContext {
    profile: Profile,
    tags: Tags,
    udts: clp_ladder::UdtDefs,
    port_by_address: BTreeMap<clp_core::Address, String>,
    alarms: BTreeSet<String>,
}

impl CompileContext {
    fn from_project(project: &Project) -> Result<Self> {
        let mut port_by_address = BTreeMap::new();
        for (port, token) in &project.wiring {
            let address =
                clp_ladder::resolve_typed(&project.profile, &project.tags, &project.udts, token)?;
            port_by_address.insert(address, port.clone());
        }
        Ok(Self {
            profile: project.profile.clone(),
            tags: project.tags.clone(),
            udts: project.udts.clone(),
            port_by_address,
            alarms: project
                .alarms
                .iter()
                .map(|alarm| alarm.name.trim().to_owned())
                .collect(),
        })
    }

    /// Fault/clear events name a plant port; an address or tag is translated through wiring.
    fn port_target(&self, token: &str) -> Result<String> {
        if token == "power" || self.port_by_address.values().any(|port| port == token) {
            return Ok(token.to_owned());
        }
        let address = clp_ladder::resolve_typed(&self.profile, &self.tags, &self.udts, token)
            .map_err(|_| {
                Error::Invalid(format!(
                    "Alvo de falha '{token}' não é uma porta da planta nem um endereço ligado"
                ))
            })?;
        self.port_by_address.get(&address).cloned().ok_or_else(|| {
            Error::Invalid(format!(
                "Alvo de falha '{token}' não está ligado a nenhuma porta da planta"
            ))
        })
    }
}

enum ActionName {
    Advance,
    Press,
    ReleaseButton,
    Set,
    Force,
    Release,
    Fault,
    Clear,
    Ack,
    AckAll,
}

fn normalize_action(text: &str) -> Result<ActionName> {
    let key = text.trim().to_ascii_lowercase();
    Ok(match key.as_str() {
        "avancar_tempo" | "avancar" | "advance" => ActionName::Advance,
        "pressionar" | "press" | "acionar" => ActionName::Press,
        "soltar" | "desacionar" | "release_button" => ActionName::ReleaseButton,
        "set" | "setar" | "definir" => ActionName::Set,
        "force" | "forcar" => ActionName::Force,
        "release" | "liberar" => ActionName::Release,
        "fault" | "falha" | "injetar_falha" => ActionName::Fault,
        "clear" | "limpar_falha" => ActionName::Clear,
        "reconhecer" | "reconhecer_alarme" | "ack" | "acknowledge" => ActionName::Ack,
        "reconhecer_todos" | "reconhecer_alarmes" | "ack_all" | "acknowledge_all" => {
            ActionName::AckAll
        }
        other => {
            return Err(Error::Invalid(format!(
                "Ação desconhecida no passo: '{other}'"
            )));
        }
    })
}

enum AssertionName {
    Expression,
    Equals,
}

fn normalize_assertion(text: &str) -> Result<AssertionName> {
    let key = text.trim().to_ascii_lowercase();
    Ok(match key.as_str() {
        "expressao" | "expressao_logica" | "expression" | "expr" => AssertionName::Expression,
        "saida_igual" | "valor_igual" | "igual" | "saida" => AssertionName::Equals,
        other => {
            return Err(Error::Invalid(format!(
                "Asserção desconhecida no passo: '{other}'"
            )));
        }
    })
}

fn step_target_raw(step: &Step, where_: &str) -> Result<String> {
    step.alvo
        .clone()
        .or_else(|| step.borne.clone())
        .filter(|target| !target.trim().is_empty())
        .ok_or_else(|| Error::Invalid(format!("{where_}: falta 'alvo' (ou 'borne')")))
}

fn step_target(step: &Step, where_: &str) -> Result<String> {
    step_target_raw(step, where_)
}

fn advance_by(delta: Option<u64>, now: &mut u64, where_: &str) -> Result<()> {
    if let Some(delta) = delta {
        *now = now
            .checked_add(delta)
            .ok_or_else(|| Error::Invalid(format!("{where_}: tempo grande demais")))?;
    }
    Ok(())
}

fn scalar_literal(value: Scalar) -> Result<String> {
    Ok(match value {
        Scalar::Boolean(value) => value.to_string(),
        Scalar::Integer(value) => value.to_string(),
        Scalar::Number(value) if value.is_finite() => format!("{value}"),
        Scalar::Number(_) => {
            return Err(Error::Invalid(
                "Valor esperado inválido: número não finito".into(),
            ));
        }
    })
}

fn assertion_time(
    step: &Step,
    now: u64,
    where_: &str,
) -> Result<(crate::AssertionKind, Option<u64>)> {
    let kind = step
        .tipo
        .as_deref()
        .map(|raw| {
            let key = raw.trim().to_ascii_lowercase();
            match key.as_str() {
                "at" | "pontual" => Ok(crate::AssertionKind::At),
                "always" | "sempre" | "invariante" => Ok(crate::AssertionKind::Always),
                "by" | "prazo" => Ok(crate::AssertionKind::By),
                other => Err(Error::Invalid(format!(
                    "{where_}: tipo de asserção desconhecido '{other}'"
                ))),
            }
        })
        .transpose()?;
    match kind {
        Some(crate::AssertionKind::Always) => {
            if step.em_ms.is_some() {
                return Err(Error::Invalid(format!(
                    "{where_}: asserção 'sempre' não usa 'em_ms'"
                )));
            }
            Ok((crate::AssertionKind::Always, None))
        }
        Some(crate::AssertionKind::By) => {
            let at_ms = step.em_ms.ok_or_else(|| {
                Error::Invalid(format!("{where_}: asserção de prazo precisa de 'em_ms'"))
            })?;
            Ok((crate::AssertionKind::By, Some(at_ms)))
        }
        Some(crate::AssertionKind::At) => {
            Ok((crate::AssertionKind::At, Some(step.em_ms.unwrap_or(now))))
        }
        None => Ok((crate::AssertionKind::At, Some(step.em_ms.unwrap_or(now)))),
    }
}

fn parse_fault(text: &str) -> Result<clp_plant::Fault> {
    let compact: String = text
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .collect();
    let mapped = match compact.as_str() {
        "fiorompido" | "cabopartido" | "circuitoaberto" => Some(clp_plant::Fault::BrokenWire),
        "curtoa24v" | "curto24v" | "shortto24v" => Some(clp_plant::Fault::ShortTo24V),
        "sensortravado" | "sensorcongelado" | "congelado" => Some(clp_plant::Fault::Frozen),
        "sobrecarga" | "termico" => Some(clp_plant::Fault::Overload),
        "quedadeenergia" | "faltaenergia" => Some(clp_plant::Fault::PowerLoss),
        "valvulapresa" | "valvulatravada" => Some(clp_plant::Fault::ValveStuck),
        "intermitente" => Some(clp_plant::Fault::Intermittent),
        "travadoem0" | "travado0" => Some(clp_plant::Fault::StuckLow),
        "travadoem1" | "travado1" => Some(clp_plant::Fault::StuckHigh),
        "semresposta" => Some(clp_plant::Fault::Unresponsive),
        _ => None,
    };
    if let Some(fault) = mapped {
        return Ok(fault);
    }
    text.parse::<clp_plant::Fault>()
        .map_err(|_| Error::Invalid(format!("Falha desconhecida '{text}'")))
}

/// Optional hands-on challenge of a plant mini-lesson.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PracticalChallenge {
    pub titulo: String,
    pub enunciado: String,
    pub dica: String,
    pub alvo: TourTarget,
}

/// A complete declarative lesson parsed from a `.toml` file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LessonSpec {
    pub meta: LessonMeta,
    #[serde(default, skip_serializing_if = "LessonTheory::is_empty")]
    pub teoria: LessonTheory,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bornes: Vec<Borne>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tags: BTreeMap<String, String>,
    #[serde(default)]
    pub simulacao: SimulationSpec,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codigo_inicial: Option<CodeBlock>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solucao: Option<CodeBlock>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desafio_pratico: Option<PracticalChallenge>,
    #[serde(default, alias = "alarms", skip_serializing_if = "Vec::is_empty")]
    pub alarmes: Vec<AlarmConfig>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cenarios_teste: Vec<TestScenario>,
}

impl LessonSpec {
    /// Parses and structurally validates a lesson `.toml`.
    pub fn parse(source: &str) -> Result<Self> {
        let spec: Self = toml::from_str(source)
            .map_err(|error| Error::Invalid(format!("Aula .toml inválida: {error}")))?;
        spec.validate()?;
        Ok(spec)
    }

    fn bad(&self, message: impl Into<String>) -> Error {
        Error::Invalid(format!("Aula '{}': {}", self.meta.id, message.into()))
    }

    pub fn validate(&self) -> Result<()> {
        let meta = &self.meta;
        if meta.id.is_empty()
            || meta
                .id
                .chars()
                .any(|c| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-'))
        {
            return Err(self.bad("id deve usar só minúsculas, dígitos, '_' ou '-'"));
        }
        if meta.title.trim().is_empty() || meta.objective.trim().is_empty() {
            return Err(self.bad("título e objetivo são obrigatórios"));
        }
        if meta.planta != crate::FREE && !clp_plant::PLANTS.iter().any(|(id, _)| *id == meta.planta)
        {
            return Err(self.bad(format!("planta desconhecida '{}'", meta.planta)));
        }
        Profile::builtin(&meta.default_profile)
            .map_err(|error| self.bad(format!("perfil padrão inválido: {error}")))?;
        if self.bornes.is_empty() {
            return Err(self.bad("declare ao menos um borne"));
        }
        if self.simulacao.scan_ms == 0 || self.simulacao.step_ms == 0 {
            return Err(self.bad("scan_ms e step_ms precisam ser positivos"));
        }
        crate::alarms::validate_alarm_definitions(&self.alarmes)
            .map_err(|error| self.bad(error.to_string()))?;
        if !self.simulacao.variation.spread.is_finite()
            || !self.simulacao.variation.noise.is_finite()
            || !self.simulacao.variation.drift_per_s.is_finite()
        {
            return Err(self.bad("valores de variação precisam ser finitos"));
        }
        let mut ports = BTreeSet::new();
        let mut symbols = BTreeSet::new();
        for (index, borne) in self.bornes.iter().enumerate() {
            let at = format!("borne {}", index + 1);
            if borne.entrada.is_some() && borne.saida.is_some() {
                return Err(self.bad(format!("{at}: use 'entrada' ou 'saida', não os dois")));
            }
            if borne
                .entrada
                .as_deref()
                .is_some_and(|s| s.trim().is_empty())
                || borne.saida.as_deref().is_some_and(|s| s.trim().is_empty())
                || borne.porta.as_deref().is_some_and(|s| s.trim().is_empty())
                || borne
                    .simbolo
                    .as_deref()
                    .is_some_and(|s| s.trim().is_empty())
            {
                return Err(self.bad(format!("{at}: porta, endereço ou símbolo vazio")));
            }
            if let Some(port) = &borne.porta
                && !ports.insert(port.clone())
            {
                return Err(self.bad(format!("{at}: porta '{port}' repetida")));
            }
            if let Some(symbol) = &borne.simbolo
                && !symbols.insert(symbol.clone())
            {
                return Err(self.bad(format!("{at}: símbolo '{symbol}' repetido")));
            }
            if let Some(positions) = borne.posicoes
                && !(2..=6).contains(&positions)
            {
                return Err(self.bad(format!("{at}: seletora aceita de 2 a 6 posições")));
            }
            if let Some(role) = &borne.papel
                && role.trim().is_empty()
            {
                return Err(self.bad(format!("{at}: papel vazio")));
            }
            if meta.planta == crate::FREE
                && borne.tipo.is_none()
                && (borne.porta.is_some() || borne.entrada.is_some() || borne.saida.is_some())
            {
                return Err(self.bad(format!(
                    "{at}: no painel livre, declare 'tipo' para cada dispositivo"
                )));
            }
            if meta.planta != crate::FREE && borne.address().is_none() {
                return Err(self.bad(format!("{at}: borne precisa de 'entrada' ou 'saida'")));
            }
        }
        for (symbol, token) in &self.tags {
            if symbol.trim().is_empty() || token.trim().is_empty() {
                return Err(self.bad("etiqueta com símbolo ou endereço vazio"));
            }
            if symbol.contains(char::is_whitespace) || token.contains(char::is_whitespace) {
                return Err(self.bad(format!("etiqueta '{symbol}' tem espaço")));
            }
        }
        for (name, block) in [
            ("codigo_inicial", self.codigo_inicial.as_ref()),
            ("solucao", self.solucao.as_ref()),
        ] {
            if let Some(block) = block {
                if block.formato != meta.linguagem {
                    return Err(self.bad(format!(
                        "'{name}' usa formato incompatível com a linguagem da aula"
                    )));
                }
                if meta.linguagem == LessonLanguage::Ladder && !block.conteudo.trim().is_empty() {
                    let profile = Profile::builtin(&meta.default_profile)
                        .map_err(|error| self.bad(error.to_string()))?;
                    Diagram::parse_for_profile(&block.conteudo, &profile)
                        .map_err(|error| self.bad(format!("'{name}': {error}")))?;
                }
            }
        }
        if self.teoria.dicas.iter().any(|hint| hint.trim().is_empty()) {
            return Err(self.bad("teoria: dica vazia"));
        }
        if let Some(challenge) = &self.desafio_pratico
            && (challenge.titulo.trim().is_empty()
                || challenge.enunciado.trim().is_empty()
                || challenge.dica.trim().is_empty())
        {
            return Err(self.bad("desafio_pratico incompleto"));
        }
        if self.cenarios_teste.is_empty() {
            return Err(self.bad("declare ao menos um cenário de teste"));
        }
        let mut names = BTreeSet::new();
        for (index, scenario) in self.cenarios_teste.iter().enumerate() {
            let label = format!("cenário {}", index + 1);
            if scenario.nome.trim().is_empty() {
                return Err(self.bad(format!("{label}: nome vazio")));
            }
            if !names.insert(scenario.nome.clone()) {
                return Err(self.bad(format!("{label}: nome repetido")));
            }
            if scenario.falha_msg.trim().is_empty() {
                return Err(self.bad(format!("{label}: falha_msg é obrigatória")));
            }
            if scenario.duracao_ms == Some(0) {
                return Err(self.bad(format!("{label}: duração precisa ser positiva")));
            }
            if scenario.dicas.iter().any(|hint| hint.trim().is_empty()) {
                return Err(self.bad(format!("{label}: dica vazia")));
            }
            scenario
                .compile_steps(None)
                .map_err(|error| self.bad(format!("{label}: {error}")))?;
        }
        Ok(())
    }

    /// Default built-in profile declared by the lesson.
    pub fn profile(&self) -> Result<Profile> {
        Ok(Profile::builtin(&self.meta.default_profile)?)
    }

    fn build(&self, code: Option<&CodeBlock>) -> Result<Project> {
        let profile = self.profile()?;
        let (program, st) = self.parse_code(code, &profile)?;
        let simulation = &self.simulacao;
        let variation = simulation.variation.to_variation();
        let mut project = if self.meta.planta == crate::FREE {
            let mut project = Project::free(&self.meta.title, &self.meta.default_profile)?;
            let free_bornes: Vec<&Borne> = self
                .bornes
                .iter()
                .filter(|borne| borne.porta.is_some() && borne.tipo.is_some())
                .collect();
            for borne in free_bornes {
                let Some(name) = borne.porta.as_deref() else {
                    continue;
                };
                let kind = borne
                    .tipo
                    .ok_or_else(|| self.bad(format!("borne '{name}' sem tipo")))?
                    .free_kind(borne.contact, borne.travamento, borne.posicoes)
                    .map_err(|error| self.bad(error.to_string()))?;
                let ports = IoElement::new(name, kind).ports();
                project
                    .add_io(IoElement::new(name, kind))
                    .map_err(|error| self.bad(format!("borne '{name}': {error}")))?;
                if let Some(address) = borne.address() {
                    if ports.len() != 1 {
                        return Err(self.bad(format!(
                            "borne '{name}': um dispositivo com várias portas não aceita um único endereço"
                        )));
                    }
                    let token = project
                        .wiring
                        .get(name)
                        .cloned()
                        .ok_or_else(|| self.bad(format!("borne '{name}': fiação ausente")))?;
                    if token != address {
                        project
                            .rewire(name, address)
                            .map_err(|error| self.bad(format!("borne '{name}': {error}")))?;
                    }
                }
                if let Some(symbol) = &borne.simbolo {
                    if ports.len() != 1 {
                        return Err(self.bad(format!(
                            "borne '{name}': símbolo único não vale para um dispositivo com várias portas"
                        )));
                    }
                    let auto = name.to_ascii_uppercase();
                    if project.tags.contains_key(&auto) && &auto != symbol {
                        project
                            .rename_tag(&auto, symbol)
                            .map_err(|error| self.bad(format!("borne '{name}': {error}")))?;
                    }
                }
            }
            self.merge_tags(&mut project)?;
            project
        } else {
            let mut wiring = BTreeMap::new();
            let mut tags = Tags::new();
            for borne in &self.bornes {
                let Some(port) = &borne.porta else {
                    if let (Some(symbol), Some(address)) = (&borne.simbolo, borne.address()) {
                        insert_tag(&mut tags, symbol, address).map_err(|error| self.bad(error))?;
                    }
                    continue;
                };
                let address = borne
                    .address()
                    .ok_or_else(|| self.bad(format!("borne '{port}' sem 'entrada' ou 'saida'")))?;
                if wiring.insert(port.clone(), address.to_owned()).is_some() {
                    return Err(self.bad(format!("porta '{port}' repetida")));
                }
                if let Some(symbol) = &borne.simbolo {
                    insert_tag(&mut tags, symbol, address).map_err(|error| self.bad(error))?;
                }
            }
            for (symbol, token) in &self.tags {
                insert_tag(&mut tags, symbol, token).map_err(|error| self.bad(error))?;
            }
            let duration_ms = self
                .cenarios_teste
                .iter()
                .filter_map(|scenario| scenario.duracao_ms)
                .max()
                .unwrap_or(60_000);
            let scenario = Scenario {
                name: self.meta.title.clone(),
                description: self.meta.objective.clone(),
                profile: self.meta.default_profile.clone(),
                plant: self.meta.planta.clone(),
                seed: simulation.seed,
                program: PathBuf::from(format!("{}.ld", self.meta.id)),
                wiring,
                duration_ms,
                scan_ms: simulation.scan_ms,
                step_ms: simulation.step_ms,
                tags,
                retain: Vec::new(),
                variation,
                interlocks: Vec::new(),
                events: Vec::new(),
                assertions: Vec::new(),
                alarms: Vec::new(),
            };
            let mut project = Project::from_scenario(scenario, profile, program);
            project.st = st;
            project.alarms = self.alarmes.clone();
            return self.finish_project(project);
        };
        if let Some(scenario) = project.scenarios.get_mut(0) {
            scenario.name.clone_from(&self.meta.title);
            scenario.description.clone_from(&self.meta.objective);
            scenario.seed = simulation.seed;
            scenario.scan_ms = simulation.scan_ms;
            scenario.step_ms = simulation.step_ms;
            scenario.variation = variation;
            if scenario.duration_ms == 0 {
                scenario.duration_ms = 1000;
            }
        }
        project.program = program;
        project.st = st;
        project.alarms = self.alarmes.clone();
        self.finish_project(project)
    }

    fn finish_project(&self, project: Project) -> Result<Project> {
        // Reject broken wiring, missing plant ports or invalid code at build time.
        crate::Simulation::new(&project).map_err(|error| self.bad(error.to_string()))?;
        Ok(project)
    }

    fn merge_tags(&self, project: &mut Project) -> Result<()> {
        let mut tags = project.tags.clone();
        for (symbol, token) in &self.tags {
            insert_tag(&mut tags, symbol, token).map_err(|error| self.bad(error))?;
        }
        project.tags = tags;
        if let Some(scenario) = project.scenarios.get_mut(0) {
            scenario.tags = project.tags.clone();
        }
        Ok(())
    }

    fn parse_code(
        &self,
        code: Option<&CodeBlock>,
        profile: &Profile,
    ) -> Result<(Diagram, Option<String>)> {
        let Some(code) = code else {
            return Ok((Diagram::default(), None));
        };
        if code.formato != self.meta.linguagem {
            return Err(self.bad("formato do código incompatível com a linguagem da aula"));
        }
        match self.meta.linguagem {
            LessonLanguage::Ladder => {
                if code.conteudo.trim().is_empty() {
                    Ok((Diagram::default(), None))
                } else {
                    let program = Diagram::parse_for_profile(&code.conteudo, profile)
                        .map_err(|error| self.bad(error.to_string()))?;
                    Ok((program, None))
                }
            }
            LessonLanguage::St => Ok((Diagram::default(), Some(code.conteudo.clone()))),
        }
    }

    /// Project the student starts from (starter code or blank).
    pub fn starter(&self) -> Result<Project> {
        self.build(self.codigo_inicial.as_ref())
    }

    /// Starter project converted to another built-in or loaded profile.
    pub fn starter_in(&self, profile: Profile) -> Result<Project> {
        self.starter()?.converted(profile)
    }

    /// Practice project: same plant/panel/wiring/tags/profile as [`Self::starter`]
    /// but with a blank program (no `[codigo_inicial]`).
    pub fn practice_starter(&self) -> Result<Project> {
        self.build(None)
    }

    /// Practice project converted to another built-in or loaded profile.
    pub fn practice_starter_in(&self, profile: Profile) -> Result<Project> {
        self.practice_starter()?.converted(profile)
    }

    /// Reference solution project (`solucao`, falling back to `codigo_inicial`).
    pub fn solution(&self) -> Result<Project> {
        self.build(self.solucao.as_ref().or(self.codigo_inicial.as_ref()))
    }

    /// Reference solution converted to another profile.
    pub fn solution_in(&self, profile: Profile) -> Result<Project> {
        self.solution()?.converted(profile)
    }

    /// Hint tiers declared at lesson level.
    pub fn hint_levels(&self) -> usize {
        self.teoria.dicas.len()
    }

    /// Lesson-level hint for a tier, where 0 is the vaguest.
    pub fn hint(&self, level: usize) -> Option<&str> {
        self.teoria
            .dicas
            .get(level.min(self.teoria.dicas.len().saturating_sub(1)))
            .map(String::as_str)
    }

    /// The `Validar Solução` engine: runs every test scenario on the virtual
    /// clock against `project` and returns a result per scenario.
    pub fn validate_solution(&self, project: &Project) -> Result<LessonReport> {
        self.validate_solution_with_hints(project, 0)
    }

    /// Same as [`Self::validate_solution`], counting `hints_used` in the stars.
    pub fn validate_solution_with_hints(
        &self,
        project: &Project,
        hints_used: u32,
    ) -> Result<LessonReport> {
        let base = self.starter()?;
        let base_scenario = base.scenario()?.clone();
        let student = project.scenario()?;
        if student.plant != self.meta.planta {
            return Err(Error::Invalid(format!(
                "Este projeto usa a planta '{}', mas a aula é da planta '{}'",
                student.plant, self.meta.planta
            )));
        }
        let mut scenarios = Vec::new();
        let mut error: Option<String> = None;
        for test in &self.cenarios_teste {
            let compiled = test.compile(&base)?;
            let (events, assertions) = if project.profile == base.profile {
                (compiled.events, compiled.assertions)
            } else {
                let mut carrier = base.clone();
                carrier.program = clp_ladder::Diagram::default();
                carrier.st = None;
                carrier.scenarios[0].duration_ms = compiled.duration_ms;
                carrier.scenarios[0].events = compiled.events;
                carrier.scenarios[0].assertions = compiled.assertions;
                let converted = carrier.converted(project.profile.clone())?;
                let scenario = converted.scenario()?;
                (scenario.events.clone(), scenario.assertions.clone())
            };
            let scenario = Scenario {
                name: test.nome.clone(),
                description: test.falha_msg.clone(),
                profile: student.profile.clone(),
                plant: base_scenario.plant.clone(),
                seed: base_scenario.seed,
                program: base_scenario.program.clone(),
                wiring: project.wiring.clone(),
                duration_ms: compiled.duration_ms,
                scan_ms: base_scenario.scan_ms,
                step_ms: base_scenario.step_ms,
                tags: project.tags.clone(),
                retain: Vec::new(),
                variation: base_scenario.variation,
                interlocks: base_scenario.interlocks.clone(),
                events,
                assertions,
                alarms: Vec::new(),
            };
            let mut hidden = project.clone();
            hidden.panel.clone_from(&base.panel);
            hidden.scenarios = vec![scenario];
            hidden.active = 0;
            match crate::verify(&hidden) {
                Ok(report) => {
                    let total = report.checks.len();
                    let passed_count = report.checks.iter().filter(|check| check.passed).count();
                    let passed = total > 0 && report.passed();
                    let failed_at_ms = report
                        .checks
                        .iter()
                        .filter(|check| !check.passed)
                        .map(|check| check.time_ms)
                        .min();
                    let failures: Vec<ScenarioFailure> = report
                        .checks
                        .iter()
                        .filter(|check| !check.passed)
                        .map(|check| ScenarioFailure {
                            mensagem: check.assertion.message.clone(),
                            esperado: check.assertion.expr.clone(),
                            observado: check.observed.clone(),
                            em_ms: check.time_ms,
                        })
                        .collect();
                    let observed = failures
                        .iter()
                        .flat_map(|failure| failure.observado.iter().cloned())
                        .collect();
                    let nota = ((passed_count * 100 + total / 2)
                        .checked_div(total)
                        .unwrap_or(0))
                    .min(100) as u8;
                    scenarios.push(ScenarioResult {
                        nome: test.nome.clone(),
                        passed,
                        falha_msg: (!passed).then(|| test.falha_msg.clone()),
                        nota,
                        checks_passed: to_u32(passed_count),
                        checks_total: to_u32(total),
                        failed_at_ms,
                        observed,
                        failures,
                        dicas: test.dicas.clone(),
                    });
                }
                Err(err) => {
                    let message = err.to_string();
                    if error.is_none() {
                        error = Some(message.clone());
                    }
                    scenarios.push(ScenarioResult {
                        nome: test.nome.clone(),
                        passed: false,
                        falha_msg: Some(test.falha_msg.clone()),
                        nota: 0,
                        checks_passed: 0,
                        checks_total: 0,
                        failed_at_ms: None,
                        observed: vec![message],
                        failures: Vec::new(),
                        dicas: test.dicas.clone(),
                    });
                }
            }
        }
        let checks_passed = scenarios
            .iter()
            .map(|scenario| scenario.checks_passed)
            .sum();
        let checks_total = scenarios.iter().map(|scenario| scenario.checks_total).sum();
        let passed = error.is_none()
            && !scenarios.is_empty()
            && checks_total > 0
            && scenarios.iter().all(|scenario| scenario.passed);
        let stars = if !passed {
            0
        } else {
            match hints_used {
                0 => 3,
                1 => 2,
                _ => 1,
            }
        };
        let feedback = if let Some(message) = &error {
            format!("Não foi possível validar: {message}")
        } else if passed {
            format!(
                "{} de {} cenários atendidos · {} de 3 estrelas.",
                scenarios.len(),
                scenarios.len(),
                stars
            )
        } else {
            let done = scenarios.iter().filter(|scenario| scenario.passed).count();
            let first = scenarios
                .iter()
                .find(|scenario| !scenario.passed)
                .and_then(|scenario| scenario.falha_msg.clone())
                .unwrap_or_default();
            format!("{done}/{} cenários atendidos. {first}", scenarios.len())
        };
        Ok(LessonReport {
            lesson_id: self.meta.id.clone(),
            scenarios,
            stars,
            hints_used,
            checks_passed,
            checks_total,
            error,
            feedback,
        })
    }
}

fn insert_tag(tags: &mut Tags, symbol: &str, token: &str) -> std::result::Result<(), String> {
    if let Some(existing) = tags.get(symbol)
        && existing != token
    {
        return Err(format!(
            "etiqueta '{symbol}' aponta para '{existing}' e para '{token}'"
        ));
    }
    tags.insert(symbol.to_owned(), token.to_owned());
    Ok(())
}

/// Where a bundled lesson came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LessonCategory {
    /// One of the original guided lessons.
    Guided,
    /// One of the original programming challenges.
    Challenge,
    /// One of the original per-plant mini-lessons.
    Mini,
    /// A lesson of the new F5 progression track.
    Track,
}

/// A bundled lesson `.toml`, included in the binary for desktop and wasm.
#[derive(Debug, Clone, Copy)]
pub struct BundledLesson {
    pub id: &'static str,
    pub category: LessonCategory,
    pub source: &'static str,
}

impl BundledLesson {
    pub fn spec(&self) -> Result<LessonSpec> {
        LessonSpec::parse(self.source)
    }
}

/// The original guided lessons converted to the declarative format.
pub const GUIDED_LESSONS: &[BundledLesson] = &[
    BundledLesson {
        id: "motor",
        category: LessonCategory::Guided,
        source: include_str!("../../../lessons/converted/guided/motor.toml"),
    },
    BundledLesson {
        id: "star_delta",
        category: LessonCategory::Guided,
        source: include_str!("../../../lessons/converted/guided/star_delta.toml"),
    },
    BundledLesson {
        id: "panel",
        category: LessonCategory::Guided,
        source: include_str!("../../../lessons/converted/guided/panel.toml"),
    },
    BundledLesson {
        id: "conveyor",
        category: LessonCategory::Guided,
        source: include_str!("../../../lessons/converted/guided/conveyor.toml"),
    },
    BundledLesson {
        id: "traffic",
        category: LessonCategory::Guided,
        source: include_str!("../../../lessons/converted/guided/traffic.toml"),
    },
    BundledLesson {
        id: "tank",
        category: LessonCategory::Guided,
        source: include_str!("../../../lessons/converted/guided/tank.toml"),
    },
    BundledLesson {
        id: "tank_pid",
        category: LessonCategory::Guided,
        source: include_str!("../../../lessons/converted/guided/tank_pid.toml"),
    },
    BundledLesson {
        id: "pneumatic",
        category: LessonCategory::Guided,
        source: include_str!("../../../lessons/converted/guided/pneumatic.toml"),
    },
    BundledLesson {
        id: "elevator",
        category: LessonCategory::Guided,
        source: include_str!("../../../lessons/converted/guided/elevator.toml"),
    },
    BundledLesson {
        id: "mixer",
        category: LessonCategory::Guided,
        source: include_str!("../../../lessons/converted/guided/mixer.toml"),
    },
    BundledLesson {
        id: "oven",
        category: LessonCategory::Guided,
        source: include_str!("../../../lessons/converted/guided/oven.toml"),
    },
    BundledLesson {
        id: "gate",
        category: LessonCategory::Guided,
        source: include_str!("../../../lessons/converted/guided/gate.toml"),
    },
    BundledLesson {
        id: "parking",
        category: LessonCategory::Guided,
        source: include_str!("../../../lessons/converted/guided/parking.toml"),
    },
    BundledLesson {
        id: "diagnostic",
        category: LessonCategory::Guided,
        source: include_str!("../../../lessons/converted/guided/diagnostic.toml"),
    },
    BundledLesson {
        id: "pumps",
        category: LessonCategory::Guided,
        source: include_str!("../../../lessons/converted/guided/pumps.toml"),
    },
    BundledLesson {
        id: "filling",
        category: LessonCategory::Guided,
        source: include_str!("../../../lessons/converted/guided/filling.toml"),
    },
    BundledLesson {
        id: "coldroom",
        category: LessonCategory::Guided,
        source: include_str!("../../../lessons/converted/guided/coldroom.toml"),
    },
    BundledLesson {
        id: "bornes_emergencia",
        category: LessonCategory::Guided,
        source: include_str!("../../../lessons/converted/guided/bornes_emergencia.toml"),
    },
    BundledLesson {
        id: "alarmes",
        category: LessonCategory::Guided,
        source: include_str!("../../../lessons/converted/guided/alarmes.toml"),
    },
];

/// The original challenges converted to the declarative format.
pub const CHALLENGE_LESSONS: &[BundledLesson] = &[
    BundledLesson {
        id: "partida_direta",
        category: LessonCategory::Challenge,
        source: include_str!("../../../lessons/converted/challenges/partida_direta.toml"),
    },
    BundledLesson {
        id: "estrela_triangulo",
        category: LessonCategory::Challenge,
        source: include_str!("../../../lessons/converted/challenges/estrela_triangulo.toml"),
    },
    BundledLesson {
        id: "semaforo",
        category: LessonCategory::Challenge,
        source: include_str!("../../../lessons/converted/challenges/semaforo.toml"),
    },
    BundledLesson {
        id: "esteira_contagem",
        category: LessonCategory::Challenge,
        source: include_str!("../../../lessons/converted/challenges/esteira_contagem.toml"),
    },
    BundledLesson {
        id: "reversao",
        category: LessonCategory::Challenge,
        source: include_str!("../../../lessons/converted/challenges/reversao.toml"),
    },
    BundledLesson {
        id: "partida_sequencial",
        category: LessonCategory::Challenge,
        source: include_str!("../../../lessons/converted/challenges/partida_sequencial.toml"),
    },
    BundledLesson {
        id: "alarme_reconhecimento",
        category: LessonCategory::Challenge,
        source: include_str!("../../../lessons/converted/challenges/alarme_reconhecimento.toml"),
    },
    BundledLesson {
        id: "dosagem_tempo",
        category: LessonCategory::Challenge,
        source: include_str!("../../../lessons/converted/challenges/dosagem_tempo.toml"),
    },
];

/// The original per-plant mini-lessons converted to the declarative format.
pub const MINI_LESSONS: &[BundledLesson] = &[
    BundledLesson {
        id: "mini_motor",
        category: LessonCategory::Mini,
        source: include_str!("../../../lessons/converted/mini/motor.toml"),
    },
    BundledLesson {
        id: "mini_star_delta",
        category: LessonCategory::Mini,
        source: include_str!("../../../lessons/converted/mini/star_delta.toml"),
    },
    BundledLesson {
        id: "mini_panel",
        category: LessonCategory::Mini,
        source: include_str!("../../../lessons/converted/mini/panel.toml"),
    },
    BundledLesson {
        id: "mini_conveyor",
        category: LessonCategory::Mini,
        source: include_str!("../../../lessons/converted/mini/conveyor.toml"),
    },
    BundledLesson {
        id: "mini_traffic",
        category: LessonCategory::Mini,
        source: include_str!("../../../lessons/converted/mini/traffic.toml"),
    },
    BundledLesson {
        id: "mini_tank",
        category: LessonCategory::Mini,
        source: include_str!("../../../lessons/converted/mini/tank.toml"),
    },
    BundledLesson {
        id: "mini_pneumatic",
        category: LessonCategory::Mini,
        source: include_str!("../../../lessons/converted/mini/pneumatic.toml"),
    },
    BundledLesson {
        id: "mini_elevator",
        category: LessonCategory::Mini,
        source: include_str!("../../../lessons/converted/mini/elevator.toml"),
    },
    BundledLesson {
        id: "mini_mixer",
        category: LessonCategory::Mini,
        source: include_str!("../../../lessons/converted/mini/mixer.toml"),
    },
    BundledLesson {
        id: "mini_oven",
        category: LessonCategory::Mini,
        source: include_str!("../../../lessons/converted/mini/oven.toml"),
    },
    BundledLesson {
        id: "mini_gate",
        category: LessonCategory::Mini,
        source: include_str!("../../../lessons/converted/mini/gate.toml"),
    },
    BundledLesson {
        id: "mini_parking",
        category: LessonCategory::Mini,
        source: include_str!("../../../lessons/converted/mini/parking.toml"),
    },
    BundledLesson {
        id: "mini_pumps",
        category: LessonCategory::Mini,
        source: include_str!("../../../lessons/converted/mini/pumps.toml"),
    },
    BundledLesson {
        id: "mini_filling",
        category: LessonCategory::Mini,
        source: include_str!("../../../lessons/converted/mini/filling.toml"),
    },
    BundledLesson {
        id: "mini_coldroom",
        category: LessonCategory::Mini,
        source: include_str!("../../../lessons/converted/mini/coldroom.toml"),
    },
];

/// The new F5 progression track (populated as track files are added).
pub const TRACK_LESSONS: &[BundledLesson] = &[
    BundledLesson {
        id: "01_partida_direta_selo",
        category: LessonCategory::Track,
        source: include_str!("../../../lessons/01_partida_direta_selo.toml"),
    },
    BundledLesson {
        id: "02_partida_direta_protecoes",
        category: LessonCategory::Track,
        source: include_str!("../../../lessons/02_partida_direta_protecoes.toml"),
    },
    BundledLesson {
        id: "03_estrela_triangulo",
        category: LessonCategory::Track,
        source: include_str!("../../../lessons/03_estrela_triangulo.toml"),
    },
    BundledLesson {
        id: "04_semaforo_temporizadores",
        category: LessonCategory::Track,
        source: include_str!("../../../lessons/04_semaforo_temporizadores.toml"),
    },
    BundledLesson {
        id: "05_contador_esteira",
        category: LessonCategory::Track,
        source: include_str!("../../../lessons/05_contador_esteira.toml"),
    },
    BundledLesson {
        id: "06_bornes_emergencia_nf",
        category: LessonCategory::Track,
        source: include_str!("../../../lessons/06_bornes_emergencia_nf.toml"),
    },
    BundledLesson {
        id: "07_caca_falhas_bornes",
        category: LessonCategory::Track,
        source: include_str!("../../../lessons/07_caca_falhas_bornes.toml"),
    },
    BundledLesson {
        id: "08_texto_estruturado",
        category: LessonCategory::Track,
        source: include_str!("../../../lessons/08_texto_estruturado.toml"),
    },
];

/// Every bundled lesson in catalog order: track first, then legacy groups.
pub fn all() -> impl Iterator<Item = &'static BundledLesson> {
    TRACK_LESSONS
        .iter()
        .chain(GUIDED_LESSONS)
        .chain(CHALLENGE_LESSONS)
        .chain(MINI_LESSONS)
}

/// Finds a bundled lesson by its stable id.
pub fn find(id: &str) -> Option<&'static BundledLesson> {
    all().find(|lesson| lesson.id == id)
}
