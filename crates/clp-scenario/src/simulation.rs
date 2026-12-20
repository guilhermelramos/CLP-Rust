use super::{Action, Error, Event, Project, RecipeChange, Result, parse_initial_value};
use crate::alarms::{
    AlarmCounts, AlarmEvent, AlarmEventKind, AlarmRow, AlarmRuntime, AlarmSnapshot, AlarmState,
};
use crate::diagnostics::{DiagnosticBuffer, DiagnosticCode, DiagnosticOrigin, DiagnosticSnapshot};
use crate::force_table::{ForceEntry, ForceTable};
use clp_core::{Address, Area, Layout, Mode, Outcome, Plc, ProcessImage, Value};
use clp_ladder::pou::{InstanceDbs, PouBody};
use clp_ladder::{
    InternalInstances, PouCompiler, Tags, compile_with_udts, resolve_typed,
    resolve_typed_with_index,
};
use clp_plant::{
    Direction, Engine, Fault, Interlock, IoKind, IoPanel, Signals, TerminalFault, Variation,
};
use clp_profiles::Profile;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone)]
pub enum Variable {
    Address(Address),
    Port(String),
    State(String),
    Powered,
}

pub struct Simulation {
    pub plc: Plc,
    pub plant: Engine,
    pub profile: Profile,
    pub tags: Tags,
    pub udts: clp_ladder::UdtDefs,
    /// Hidden timers and counters owned by each used FB instance (`U1.T1`, `U1.C0`).
    pub internal_instances: InternalInstances,
    /// Instance DB metadata and field labels of user FB calls.
    pub instance_dbs: InstanceDbs,
    /// Address bound to each Structured Text declaration, when the project has ST.
    pub st_bindings: BTreeMap<String, Address>,
    /// Initial values (`:=`) declared in the Main ST source; applied on startup,
    /// cold/warm starts and STOP→RUN like tag and DB field initials.
    st_initials: BTreeMap<Address, Value>,
    pub used: BTreeSet<Address>,
    pub warnings: Vec<String>,
    pub now_ms: u64,
    pub next_scan_ms: u64,
    pub state: Signals,
    pub links: BTreeMap<String, Address>,
    /// Field devices of a free I/O panel, for drawing them; `None` for the ready-made plants.
    pub panel: Option<IoPanel>,
    /// Project last loaded or downloaded into this PLC, used by online comparison and upload.
    machine_project: Project,
    inputs: Vec<(String, Address)>,
    initials: Vec<(Address, Value)>,
    retained: BTreeSet<Address>,
    commands: Signals,
    restore_mode: Mode,
    /// The PLC was in RUN but paused (Pause or Step) when the power went out.
    restore_paused: bool,
    /// How to build the plant again at the start of the scenario (see `restart`).
    blueprint: Blueprint,
    diagnostics: DiagnosticBuffer,
    force_table: ForceTable,
    alarms: AlarmRuntime,
    backend: String,
    /// Last observed `$OVERFLOW` and `$DIV0` system bits, to log rising edges.
    math_faults: [bool; 2],
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Program => "PROGRAM",
        Mode::Stop => "STOP",
        Mode::Run => "RUN",
    }
}

fn st_origin(message: &str) -> DiagnosticOrigin {
    message
        .strip_prefix("Linha ")
        .and_then(|rest| {
            let digits: String = rest
                .chars()
                .take_while(|character| character.is_ascii_digit())
                .collect();
            digits.parse::<usize>().ok()
        })
        .map_or_else(DiagnosticOrigin::default, DiagnosticOrigin::line)
}

fn hot_swap_origin(error: &Error) -> DiagnosticOrigin {
    match error {
        Error::Ladder(clp_ladder::Error::Compile { rung, .. }) => {
            DiagnosticOrigin::network(rung.saturating_sub(1))
        }
        Error::Ladder(clp_ladder::Error::Syntax { line, .. }) => DiagnosticOrigin::line(*line),
        Error::St(message) => st_origin(message),
        _ => DiagnosticOrigin::default(),
    }
}

/// What `Project::engine` used to build the plant, kept to rebuild it on restart.
#[derive(Debug, Clone)]
struct Blueprint {
    plant: String,
    seed: u64,
    step_ms: u64,
    variation: Variation,
    interlocks: Vec<Interlock>,
}

impl Blueprint {
    fn build(&self, panel: Option<&IoPanel>) -> Result<Engine> {
        let mut engine = if self.plant == super::FREE {
            let panel = panel.ok_or_else(|| {
                Error::Invalid("O projeto livre precisa de um painel de E/S".into())
            })?;
            Engine::free(panel, self.seed, self.step_ms, self.variation)?
        } else {
            Engine::builtin(&self.plant, self.seed, self.step_ms, self.variation)?
        };
        for rule in &self.interlocks {
            engine.add_interlock(&rule.coil, &rule.series_nc)?;
        }
        Ok(engine)
    }
}

struct CompiledPrograms {
    program: clp_core::Program,
    layout: Layout,
    internal_instances: InternalInstances,
    instance_dbs: InstanceDbs,
    addresses: BTreeSet<Address>,
    st_bindings: BTreeMap<String, Address>,
    st_initials: BTreeMap<Address, Value>,
    warnings: Vec<String>,
}

fn st_error(diagnostics: &[clp_st::Diagnostic]) -> Error {
    Error::St(
        diagnostics
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(" · "),
    )
}

/// Compiles the Ladder program and, when present, the Structured Text source
/// into one program: Ladder main networks first, then ST networks, keeping
/// Ladder subroutines out of the main path. ST automatic allocation skips
/// every address already used by Ladder.
fn compile_programs(project: &Project, profile: &Profile) -> Result<CompiledPrograms> {
    if !project.pous.is_empty() {
        return compile_pou_programs(project, profile);
    }
    let ladder = compile_with_udts(&project.program, profile, &project.tags, &project.udts)?;
    let mut program = ladder.program;
    let mut addresses = ladder.addresses;
    let mut warnings = ladder.warnings;
    let internal_instances = ladder.internal_instances;
    let mut st_bindings = BTreeMap::new();
    let mut st_initials = BTreeMap::new();
    if let Some(source) = project
        .st
        .as_deref()
        .filter(|source| !source.trim().is_empty())
    {
        let mut reserved = addresses.clone();
        for (address, _) in internal_instances.iter() {
            reserved.insert(address);
        }
        let compiled_st = clp_st::compile_with_reservations(
            source,
            profile,
            &project.tags,
            &project.udts,
            &reserved,
        )
        .map_err(|errors| st_error(&errors))?;
        let st_program = compiled_st.program;
        let st_addresses = compiled_st.addresses;
        let st_warnings = compiled_st.warnings;
        program.append_main(st_program);
        addresses.extend(st_addresses);
        warnings.extend(st_warnings.iter().map(ToString::to_string));
        st_bindings = compiled_st.bindings;
        st_initials = compiled_st.initials;
    }
    Ok(CompiledPrograms {
        program,
        layout: profile.memory.clone(),
        internal_instances,
        instance_dbs: InstanceDbs::default(),
        addresses,
        st_bindings,
        st_initials,
        warnings,
    })
}

fn compile_pou_programs(project: &Project, profile: &Profile) -> Result<CompiledPrograms> {
    let mut compiler = PouCompiler::new(profile, &project.tags, &project.udts, &project.pous)?;
    compiler.compile_main_ladder(&project.program)?;
    let mut st_initials = BTreeMap::new();
    if let Some(source) = project
        .st
        .as_deref()
        .filter(|source| !source.trim().is_empty())
    {
        let reserved = compiler.reserved_addresses();
        let compiled_st = clp_st::compile_with_host(
            source,
            profile,
            &project.tags,
            &project.udts,
            &reserved,
            &mut compiler,
        )
        .map_err(|errors| st_error(&errors))?;
        st_initials = compiled_st.initials;
        compiler.append_st_main(
            compiled_st.program,
            compiled_st.addresses,
            compiled_st.bindings,
            compiled_st
                .warnings
                .iter()
                .map(ToString::to_string)
                .collect(),
        )?;
    }
    while let Some(job) = compiler.next_job() {
        match &job.body {
            PouBody::Ladder(_) => compiler.compile_ladder_job(&job)?,
            PouBody::St(source) => {
                let reserved = compiler.reserved_addresses();
                let compiled_st = compiler.with_body_scope(&job, |host| {
                    clp_st::compile_pou_body_with_host(
                        source,
                        &job.interface,
                        &job.bindings,
                        profile,
                        &project.tags,
                        &project.udts,
                        &reserved,
                        host,
                    )
                });
                let compiled_st = compiled_st.map_err(|errors| st_error(&errors))?;
                compiler.add_st_job(
                    &job,
                    compiled_st.program,
                    compiled_st.addresses,
                    compiled_st
                        .warnings
                        .iter()
                        .map(ToString::to_string)
                        .collect(),
                )?;
            }
        }
    }
    let linked = compiler.finish()?;
    Ok(CompiledPrograms {
        program: linked.program,
        layout: linked.layout,
        internal_instances: linked.internal_instances,
        instance_dbs: linked.instance_dbs,
        addresses: linked.addresses,
        st_bindings: linked.st_bindings,
        st_initials,
        warnings: linked.warnings,
    })
}

impl Simulation {
    pub fn new(project: &Project) -> Result<Self> {
        Self::with_plant(project, project.engine()?)
    }

    pub fn with_plant(project: &Project, mut plant: Engine) -> Result<Self> {
        let scenario = project.scenario()?;
        scenario.validate()?;
        for rule in &scenario.interlocks {
            plant.add_interlock(&rule.coil, &rule.series_nc)?;
        }
        let profile = &project.profile;
        profile.validate()?;
        project.validate_hardware()?;
        let compiled = compile_programs(project, profile)?;
        let CompiledPrograms {
            program,
            layout,
            internal_instances,
            instance_dbs,
            addresses: compiled_addresses,
            st_bindings,
            st_initials,
            warnings: compiled_warnings,
        } = compiled;
        let mut plc = Plc::new(&layout, program, profile.timing(scenario.scan_ms))?;
        let mut used = compiled_addresses;
        let mut occupied = BTreeSet::new();
        let mut links = BTreeMap::new();
        let mut inputs = vec![];
        for name in project.wiring.keys() {
            plant.port(name)?;
        }
        for p in plant.ports() {
            let name = p.name;
            let token = project
                .wiring
                .get(name)
                .ok_or_else(|| Error::Invalid(format!("Falta ligar a porta '{name}'")))?;
            let address = resolve_typed(profile, &project.tags, &project.udts, token)?;
            let area = address.area;
            if area.kind() != p.kind()
                || !(if p.direction == Direction::Actuator {
                    area.is_output()
                } else {
                    area.is_input()
                })
            {
                return Err(Error::Invalid(format!(
                    "Fiação incompatível: {name} → {token}"
                )));
            }
            if p.direction != Direction::Actuator {
                if !occupied.insert(address) {
                    return Err(Error::Invalid(format!("Dois sensores ligados a {token}")));
                }
                inputs.push((name.to_string(), address));
            }
            links.insert(name.to_string(), address);
            used.insert(address);
        }
        let mut retained = BTreeSet::new();
        for token in &scenario.retain {
            let mut targets = Vec::new();
            if let Some(address) = internal_instances.resolve(token) {
                targets.push(address);
            } else if let Some(address) = instance_dbs.resolve(token) {
                targets.push(address);
            } else if let Some(instance) = instance_dbs.resolve_instance(token) {
                targets.extend(instance.fields.values().map(|field| field.address));
                for label in instance.timers.iter().chain(instance.counters.iter()) {
                    if let Some(address) = internal_instances.resolve(label) {
                        targets.push(address);
                    }
                }
            } else {
                targets.push(resolve_typed(profile, &project.tags, &project.udts, token)?);
            }
            for address in targets {
                plc.memory.retain(address, true)?;
                retained.insert(address);
                used.insert(address);
            }
        }
        let mut initials = Vec::new();
        for (name, meta) in &project.tag_meta {
            let Some(raw) = meta
                .initial
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let base = name
                .split_once(['.', '['])
                .map_or(name.as_str(), |(base, _)| base);
            let address = if project.tags.contains_key(base) {
                resolve_typed(profile, &project.tags, &project.udts, name)?
            } else {
                continue;
            };
            if address.area == Area::System {
                return Err(Error::Invalid(format!(
                    "Bit de sistema '{name}' não aceita valor inicial"
                )));
            }
            let value = parse_initial_value(raw, address.area.kind())?;
            initials.push((address, value));
            used.insert(address);
        }
        for field in instance_dbs.fields() {
            if !initials
                .iter()
                .any(|(address, _)| *address == field.address)
            {
                initials.push((field.address, field.initial));
            }
            used.insert(field.address);
        }
        let state = plant.state();
        let commands = plant.applied().clone();
        let alarms = AlarmRuntime::new(project)?;
        let mut sim = Self {
            plc,
            plant,
            used,
            links,
            panel: project.panel.clone(),
            machine_project: project.clone(),
            inputs,
            initials,
            retained,
            commands,
            state,
            profile: profile.clone(),
            tags: project.tags.clone(),
            udts: project.udts.clone(),
            internal_instances,
            instance_dbs,
            st_bindings,
            st_initials,
            warnings: compiled_warnings,
            now_ms: 0,
            next_scan_ms: 0,
            restore_mode: Mode::Stop,
            restore_paused: false,
            blueprint: Blueprint {
                plant: scenario.plant.clone(),
                seed: scenario.seed,
                step_ms: scenario.step_ms,
                variation: scenario.variation,
                interlocks: scenario.interlocks.clone(),
            },
            diagnostics: DiagnosticBuffer::default(),
            force_table: ForceTable::default(),
            alarms,
            backend: "Rust embarcado".into(),
            math_faults: [false; 2],
        };
        sim.apply_initials(true)?;
        sim.read_inputs()?;
        Ok(sim)
    }

    fn apply_initials(&mut self, cold: bool) -> Result<()> {
        self.apply_initial_values(cold, true)
    }

    /// Write the initial values of tags, DB fields and Main ST declarations;
    /// `inputs` false leaves the input tags as they are.
    fn apply_initial_values(&mut self, cold: bool, inputs: bool) -> Result<()> {
        let mut values: Vec<(Address, Value)> = self.initials.clone();
        values.extend(
            self.st_initials
                .iter()
                .map(|(&address, &value)| (address, value)),
        );
        for (address, value) in values {
            if !cold && self.retained.contains(&address) {
                continue;
            }
            if !inputs && address.area.is_input() {
                continue;
            }
            if address.area.is_input() {
                if !self.links.values().any(|&linked| linked == address) {
                    self.plc.memory.set_input(address, value)?;
                }
            } else {
                self.plc.memory.write(address, value)?;
            }
        }
        Ok(())
    }

    /// Copy of the CPU diagnostic circular buffer, oldest first. Reading it
    /// never waits for a scan; on the desktop the same snapshot travels in
    /// [`crate::runtime::FrameSnapshot`].
    pub fn diagnostics(&self) -> DiagnosticSnapshot {
        self.diagnostics.snapshot()
    }

    /// Empties the CPU diagnostic buffer without touching the PLC state.
    pub fn clear_diagnostics(&mut self) {
        self.diagnostics.clear();
    }

    pub fn diagnostic_capacity(&self) -> usize {
        self.diagnostics.capacity()
    }

    pub fn diagnostic_count(&self) -> usize {
        self.diagnostics.len()
    }

    /// Alarm rows and bounded history, oldest event first.
    pub fn alarm_snapshot(&self) -> AlarmSnapshot {
        self.alarms.snapshot()
    }

    /// Current state of every alarm object configured in the project, in project order.
    pub fn alarms(&self) -> Vec<AlarmRow> {
        self.alarms.snapshot().rows
    }

    /// Bounded alarm history, oldest first.
    pub fn alarm_history(&self) -> Vec<AlarmEvent> {
        self.alarms.snapshot().history
    }

    /// Empties the alarm history without changing alarm states.
    pub fn clear_alarm_history(&mut self) {
        self.alarms.clear_history();
    }

    /// Acknowledges one alarm by name. Returns `true` when an acknowledgment
    /// was recorded, `false` when the alarm was already acknowledged and an
    /// error when no alarm with that name exists.
    pub fn ack_alarm(&mut self, name: &str) -> Result<bool> {
        let clock = self.plc.clock;
        let Some(event) = self.alarms.acknowledge(name, clock)? else {
            return Ok(false);
        };
        self.record_alarm_events(vec![event]);
        Ok(true)
    }

    /// Acknowledges every pending alarm, returning how many were acknowledged.
    pub fn ack_all_alarms(&mut self) -> usize {
        let clock = self.plc.clock;
        let events = self.alarms.acknowledge_all(clock);
        let count = events.len();
        self.record_alarm_events(events);
        count
    }

    pub(crate) fn alarm_counts(&self) -> AlarmCounts {
        self.alarms.counts()
    }

    pub(crate) fn alarm_state(&self, name: &str) -> Result<AlarmState> {
        self.alarms.state(name)
    }

    fn evaluate_alarms(&mut self) {
        let clock = self.plc.clock;
        let events = {
            let memory = &self.plc.memory;
            self.alarms.evaluate(
                |address| match memory.read(address) {
                    Ok(Value::Bool(value)) => Some(value),
                    _ => None,
                },
                clock,
            )
        };
        self.record_alarm_events(events);
    }

    fn record_alarm_events(&mut self, events: Vec<AlarmEvent>) {
        for event in events {
            let (code, message) = match event.kind {
                AlarmEventKind::Activated => (
                    DiagnosticCode::AlarmActivated,
                    format!(
                        "Alarme '{}' ativado ({}): {}",
                        event.alarm,
                        event.priority.label(),
                        event.message
                    ),
                ),
                AlarmEventKind::Acknowledged => (
                    DiagnosticCode::AlarmAcknowledged,
                    format!("Alarme '{}' reconhecido", event.alarm),
                ),
                AlarmEventKind::Cleared => (
                    DiagnosticCode::AlarmCleared,
                    format!("Alarme '{}' normalizado", event.alarm),
                ),
            };
            self.record_diagnostic(code, message, DiagnosticOrigin::default());
        }
    }

    /// Name of the active execution backend (`Rust embarcado` by default).
    pub fn backend_name(&self) -> &str {
        &self.backend
    }

    /// Records a backend switch in the CPU diagnostic buffer. Backends call
    /// this when they replace the default in-process engine; repeating the
    /// same name is a no-op.
    pub fn switch_backend(&mut self, name: &str) {
        let next = name.trim();
        if next.is_empty() || next == self.backend {
            return;
        }
        let previous = std::mem::replace(&mut self.backend, next.to_owned());
        self.record_diagnostic(
            DiagnosticCode::BackendChanged,
            format!("Backend alterado de {previous} para {next}"),
            DiagnosticOrigin::default(),
        );
    }

    /// Project last loaded or downloaded into this PLC.
    pub fn machine_project(&self) -> &Project {
        &self.machine_project
    }

    /// Copy of the project in the PLC for upload into the offline editor.
    pub fn upload(&self) -> Project {
        self.machine_project.clone()
    }

    /// Compares an offline project with the project loaded in this PLC.
    pub fn compare_with_machine(&self, offline: &Project) -> crate::online::ProjectDiff {
        crate::online::compare_projects(offline, &self.machine_project)
    }

    /// Downloads a full project to the PLC. Refused in RUN; in STOP or
    /// PROGRAM the controller is reprogrammed with the new project and
    /// starts a new deterministic run with clock and forces at zero.
    pub fn download(&mut self, project: &Project) -> Result<()> {
        let mode = self.plc.mode();
        if mode == Mode::Run {
            let message = "Download recusado: coloque o CLP em STOP antes de baixar o projeto";
            self.record_diagnostic(
                DiagnosticCode::DownloadRefused,
                message,
                DiagnosticOrigin::default(),
            );
            return Err(Error::Invalid(message.into()));
        }
        let mut fresh = match Simulation::new(project) {
            Ok(sim) => sim,
            Err(error) => {
                self.record_diagnostic(
                    DiagnosticCode::DownloadRefused,
                    format!("Download recusado: {error}"),
                    DiagnosticOrigin::default(),
                );
                return Err(error);
            }
        };
        if mode != Mode::Stop
            && let Err(error) = fresh.mode(mode)
        {
            self.record_diagnostic(
                DiagnosticCode::DownloadRefused,
                format!("Download recusado: {error}"),
                DiagnosticOrigin::default(),
            );
            return Err(error);
        }
        fresh.record_diagnostic(
            DiagnosticCode::DownloadAccepted,
            "Projeto baixado para o CLP",
            DiagnosticOrigin::default(),
        );
        *self = fresh;
        Ok(())
    }

    /// Loads a saved recipe directly into the running PLC: every parameter is
    /// written to its tag address, kept in the project's initial values and
    /// reflected in the machine project used by upload and comparison.
    pub fn apply_recipe(&mut self, name: &str) -> Result<Vec<RecipeChange>> {
        let recipe = self.machine_project.recipe(name)?.clone();
        if recipe.plant != self.blueprint.plant {
            return Err(Error::Invalid(format!(
                "Receita '{}' é da planta '{}', mas o CLP executa '{}'",
                recipe.name, recipe.plant, self.blueprint.plant
            )));
        }
        let resolved = self.machine_project.resolve_recipe(&recipe)?;
        let mut changes = Vec::with_capacity(resolved.len());
        for parameter in resolved {
            self.plc.memory.write(parameter.address, parameter.value)?;
            if let Some(existing) = self
                .initials
                .iter_mut()
                .find(|(address, _)| *address == parameter.address)
            {
                existing.1 = parameter.value;
            } else {
                self.initials.push((parameter.address, parameter.value));
            }
            let previous = self
                .machine_project
                .tag_meta
                .get(&parameter.tag)
                .and_then(|meta| meta.initial.clone());
            self.machine_project
                .tag_meta
                .entry(parameter.tag.clone())
                .or_default()
                .initial = Some(parameter.raw.clone());
            changes.push(RecipeChange {
                tag: parameter.tag,
                previous,
                value: parameter.raw,
            });
        }
        self.write_outputs()?;
        Ok(changes)
    }

    /// Records an online-edit refusal detected before `hot_swap` (for example
    /// a draft that does not compile while the PLC keeps the last valid program).
    pub fn record_hot_swap_refused(&mut self, reason: &str) {
        self.record_diagnostic(
            DiagnosticCode::HotSwapRefused,
            format!("Online edit recusado: {reason}"),
            DiagnosticOrigin::default(),
        );
    }

    pub fn clock(&self) -> clp_core::Clock {
        self.plc.clock
    }

    pub(crate) fn record_diagnostic(
        &mut self,
        code: DiagnosticCode,
        message: impl Into<String>,
        origin: DiagnosticOrigin,
    ) {
        let clock = self.plc.clock;
        self.diagnostics.record(code, message, clock, origin);
    }

    pub fn variable(&self, name: &str) -> Result<Variable> {
        if let Some(key) = name.strip_prefix("state.")
            && self.state.contains_key(key)
        {
            return Ok(Variable::State(key.into()));
        }
        if let Some(key) = name.strip_prefix("port.")
            && self.plant.port(key).is_ok()
        {
            return Ok(Variable::Port(key.into()));
        }
        if name == "powered" {
            return Ok(Variable::Powered);
        }
        if let Some(address) = self.internal_instances.resolve(name) {
            return Ok(Variable::Address(address));
        }
        if let Some(address) = self.instance_dbs.resolve(name) {
            return Ok(Variable::Address(address));
        }
        if let Some(&address) = self.st_bindings.get(name) {
            return Ok(Variable::Address(address));
        }
        Ok(Variable::Address(resolve_typed_with_index(
            &self.profile,
            &self.tags,
            &self.udts,
            name,
            &|address| self.plc.memory.read(address),
        )?))
    }

    /// Readable label for monitoring: internal FB instances (`U1.T1`), instance
    /// DB fields (`DB1.DBX0.0` on Siemens, `U1.Count` elsewhere) or the profile address.
    pub fn label(&self, address: Address) -> String {
        self.internal_instances
            .label(address)
            .or_else(|| self.instance_dbs.label(address, &self.profile))
            .unwrap_or_else(|| self.profile.format(address))
    }

    pub fn observe(&self, var: &Variable) -> Result<Value> {
        Ok(match var {
            Variable::Address(addr) => self.plc.memory.read(*addr)?,
            Variable::Port(key) => self.plant.signal(key)?,
            Variable::State(key) => *self
                .state
                .get(key)
                .ok_or_else(|| Error::Invalid(format!("Estado ausente: {key}")))?,
            Variable::Powered => Value::Bool(self.plant.powered()),
        })
    }

    pub fn mode(&mut self, mode: Mode) -> Result<()> {
        if !self.plant.powered() {
            self.restore_mode = mode;
            self.restore_paused = false;
            return Ok(());
        }
        let previous = self.plc.mode();
        let was_paused = self.plc.paused();
        let starting = mode == Mode::Run && previous != Mode::Run;
        self.plc.set_mode(mode)?;
        if previous != mode || (mode == Mode::Run && was_paused) {
            let message = if mode == Mode::Run && previous == Mode::Run {
                "Execução retomada em RUN (PAUSE → RUN)".to_owned()
            } else {
                format!(
                    "Modo alterado de {} para {}",
                    mode_name(previous),
                    mode_name(mode)
                )
            };
            self.record_diagnostic(DiagnosticCode::Mode, message, DiagnosticOrigin::default());
        }
        if starting {
            self.warm_start()?;
            self.read_inputs()?;
        }
        self.write_outputs()
    }

    /// Pauses automatic scans in RUN and records the PAUSE event.
    pub fn pause(&mut self) {
        let was_paused = self.plc.paused();
        self.plc.pause();
        if !was_paused && self.plc.mode() == Mode::Run {
            self.record_diagnostic(
                DiagnosticCode::Pause,
                "Execução pausada (PAUSE)",
                DiagnosticOrigin::default(),
            );
        }
    }

    /// STOP to RUN is a warm start: what is not retentive begins again, the process goes on.
    fn warm_start(&mut self) -> Result<()> {
        self.plc.warm_start();
        self.apply_initial_values(false, false)
    }

    /// Power-cycle the PLC and take the scenario back to its start: the virtual clock
    /// returns to zero and the plant is rebuilt (same seed, so the run repeats exactly).
    /// A warm start keeps the retained memory; a cold start does not. Faults already
    /// injected stay, because restarting a PLC does not repair a broken sensor.
    pub fn restart(&mut self, cold: bool) -> Result<()> {
        let previous_mode = self.plc.mode();
        let cleared_forces = if cold {
            self.force_table
                .len()
                .max(self.plc.memory.active_forces().len())
        } else {
            0
        };
        if cold {
            self.force_table.clear();
        }
        let mut plant = self.blueprint.build(self.panel.as_ref())?;
        for (name, fault) in self.plant.faults() {
            plant.inject(name, Some(*fault))?;
        }
        self.plant = plant;
        self.state = self.plant.state();
        self.commands = self.plant.applied().clone();
        self.now_ms = 0;
        self.next_scan_ms = 0;
        self.plc.restart(cold);
        self.math_faults = [false; 2];
        self.alarms.reset();
        if previous_mode != Mode::Stop {
            let kind = if cold { "frio" } else { "quente" };
            self.record_diagnostic(
                DiagnosticCode::Mode,
                format!(
                    "Modo alterado de {} para STOP (reinício {kind})",
                    mode_name(previous_mode)
                ),
                DiagnosticOrigin::default(),
            );
        }
        if cleared_forces > 0 {
            self.record_diagnostic(
                DiagnosticCode::ForcesCleared,
                format!("Forçamentos limpos pelo reinício frio ({cleared_forces} removido(s))"),
                DiagnosticOrigin::default(),
            );
        }
        self.apply_initials(cold)?;
        self.read_inputs()?;
        self.restore_mode = Mode::Stop;
        self.restore_paused = false;
        self.write_outputs()
    }

    /// Replaces the compiled program between two scans in RUN, keeping the
    /// plant, wiring, process image, forces, clock and retained values. Only
    /// the program (and symbol declarations used by it) may differ; a changed
    /// profile, plant or wiring is refused so the live process stays the same.
    /// Every accepted or refused online edit is recorded in the CPU buffer.
    pub fn hot_swap(&mut self, project: &Project) -> Result<()> {
        match self.hot_swap_inner(project) {
            Ok(()) => {
                self.record_diagnostic(
                    DiagnosticCode::HotSwapAccepted,
                    "Online edit aceito: programa trocado entre scans",
                    DiagnosticOrigin::default(),
                );
                Ok(())
            }
            Err(error) => {
                self.record_diagnostic(
                    DiagnosticCode::HotSwapRefused,
                    format!("Online edit recusado: {error}"),
                    hot_swap_origin(&error),
                );
                Err(error)
            }
        }
    }

    fn hot_swap_inner(&mut self, project: &Project) -> Result<()> {
        if project.profile != self.profile {
            return Err(Error::Invalid(
                "Hot-swap exige o mesmo perfil do CLP".into(),
            ));
        }
        if project.alarms != self.machine_project.alarms {
            return Err(Error::Invalid(
                "Hot-swap não altera a lista de alarmes".into(),
            ));
        }
        if project.hardware != self.machine_project.hardware {
            return Err(Error::Invalid(
                "Hot-swap não altera a configuração de hardware".into(),
            ));
        }
        project.validate_hardware()?;
        self.alarms.validate_hot_swap(project)?;
        if project.scenario()?.plant != self.blueprint.plant
            || project.wiring.len() != self.links.len()
        {
            return Err(Error::Invalid(
                "Hot-swap não altera a planta nem a fiação".into(),
            ));
        }
        for (name, &address) in &self.links {
            let token = project
                .wiring
                .get(name)
                .ok_or_else(|| Error::Invalid(format!("Falta ligar a porta '{name}'")))?;
            if resolve_typed(&self.profile, &project.tags, &project.udts, token)? != address {
                return Err(Error::Invalid(format!(
                    "Hot-swap não altera a fiação da porta '{name}'"
                )));
            }
        }
        let compiled = compile_programs(project, &self.profile)?;
        self.plc.hot_swap(compiled.program)?;
        self.internal_instances = compiled.internal_instances;
        self.instance_dbs = compiled.instance_dbs;
        self.st_bindings = compiled.st_bindings;
        self.st_initials = compiled.st_initials;
        self.warnings = compiled.warnings;
        self.tags = project.tags.clone();
        self.udts = project.udts.clone();
        self.machine_project.program = project.program.clone();
        self.machine_project.pous = project.pous.clone();
        self.machine_project.st = project.st.clone();
        self.machine_project.tags = project.tags.clone();
        self.machine_project.tag_meta = project.tag_meta.clone();
        self.machine_project.udts = project.udts.clone();
        self.machine_project.recipes = project.recipes.clone();
        self.machine_project.alarms = project.alarms.clone();
        self.machine_project.hardware = project.hardware.clone();
        let mut used = compiled.addresses;
        used.extend(self.links.values().copied());
        used.extend(self.retained.iter().copied());
        used.extend(self.initials.iter().map(|(address, _)| *address));
        used.extend(self.st_initials.keys().copied());
        self.used = used;
        Ok(())
    }

    /// Every position of the selector switch that `port` belongs to, `port` included; empty when
    /// the port is not a selector position. This is the one place that knows which ports are
    /// sibling positions: the Manual/Auto switch of the control panel lesson and each selector
    /// device of a free panel. Only one position of a selector is closed at a time.
    pub fn selector_positions(&self, port: &str) -> Vec<String> {
        if let Some(panel) = &self.panel {
            return panel
                .elements
                .iter()
                .filter(|element| matches!(element.kind, IoKind::Selector { .. }))
                .map(|element| element.ports())
                .find(|ports| ports.iter().any(|p| p.name == port))
                .map(|ports| ports.into_iter().map(|p| p.name).collect())
                .unwrap_or_default();
        }
        match port {
            "sel_manual" | "sel_auto" => vec!["sel_manual".into(), "sel_auto".into()],
            _ => vec![],
        }
    }

    /// Set a command of the plant. Closing a position of a selector opens the other positions
    /// first, so no path (panel click, scenario event, Modbus write) leaves two closed.
    pub fn set_control(&mut self, name: &str, value: Value) -> Result<()> {
        if value == Value::Bool(true) {
            for other in self.selector_positions(name) {
                if other != name
                    && self.plant.controls().get(other.as_str()) == Some(&Value::Bool(true))
                {
                    self.plant.set_control(&other, Value::Bool(false))?;
                }
            }
        }
        Ok(self.plant.set_control(name, value)?)
    }

    pub fn input(&mut self, address: Address, value: Value) -> Result<()> {
        if let Some(name) = self
            .inputs
            .iter()
            .find(|(_, addr)| *addr == address)
            .map(|(name, _)| name.clone())
        {
            self.set_control(&name, value)?;
            self.read_inputs()
        } else {
            Ok(self.plc.memory.set_input(address, value)?)
        }
    }

    /// Forces or releases an I/O address and sends the resulting outputs to
    /// the plant right away. In STOP, a forced output keeps its forced value
    /// in the field and plant; releasing it drives the output to zero.
    pub fn force(&mut self, address: Address, value: Option<Value>) -> Result<()> {
        self.force_with_reason(address, value, "")
    }

    /// Forces or releases an I/O address and records `reason` in the global
    /// force table. An empty reason keeps the existing row's reason, or uses
    /// "Manual" for a new row.
    pub fn force_with_reason(
        &mut self,
        address: Address,
        value: Option<Value>,
        reason: &str,
    ) -> Result<()> {
        self.plc.memory.force(address, value)?;
        let label = self.profile.format(address);
        let origin = DiagnosticOrigin::address(label.clone());
        match value {
            Some(value) => {
                let clean = reason.trim();
                let reason = if clean.is_empty() {
                    self.force_table
                        .get(address)
                        .map(|entry| entry.reason.clone())
                        .unwrap_or_else(|| "Manual".into())
                } else {
                    clean.to_owned()
                };
                self.force_table.insert(ForceEntry {
                    address,
                    value,
                    enabled: true,
                    at_ms: self.plc.clock.now_ms,
                    reason,
                });
                self.record_diagnostic(
                    DiagnosticCode::ForceOn,
                    format!("Forçamento ligado em {label} = {value}"),
                    origin,
                );
            }
            None => {
                self.force_table.remove(address);
                self.record_diagnostic(
                    DiagnosticCode::ForceOff,
                    format!("Forçamento desligado em {label}"),
                    origin,
                );
            }
        }
        self.write_outputs()
    }

    /// Global force table rows, active and disabled, in stable I/O order.
    pub fn force_table(&self) -> Vec<ForceEntry> {
        self.force_table.entries()
    }

    /// One force-table row for `address`, active or disabled.
    pub fn force_entry(&self, address: Address) -> Option<&ForceEntry> {
        self.force_table.get(address)
    }

    /// Number of rows in the global force table (active plus disabled).
    pub fn force_table_len(&self) -> usize {
        self.force_table.len()
    }

    /// Enables or disables one row without removing it from the force table.
    /// Disabling releases the core force; enabling re-applies the stored value.
    pub fn set_force_enabled(&mut self, address: Address, enabled: bool) -> Result<()> {
        let label = self.profile.format(address);
        let Some(entry) = self.force_table.get(address).cloned() else {
            return Err(Error::Invalid(format!(
                "Endereço {label} não está na tabela de forçamentos"
            )));
        };
        if entry.enabled == enabled {
            return Ok(());
        }
        if enabled {
            self.plc.memory.force(address, Some(entry.value))?;
        } else {
            self.plc.memory.force(address, None)?;
        }
        if let Some(row) = self.force_table.get_mut(address) {
            row.enabled = enabled;
            if enabled {
                row.at_ms = self.plc.clock.now_ms;
            }
        }
        let origin = DiagnosticOrigin::address(label.clone());
        if enabled {
            self.record_diagnostic(
                DiagnosticCode::ForceOn,
                format!("Forçamento reativado em {label} = {}", entry.value),
                origin,
            );
        } else {
            self.record_diagnostic(
                DiagnosticCode::ForceOff,
                format!("Forçamento desativado em {label}"),
                origin,
            );
        }
        self.write_outputs()
    }

    /// Enables or disables every row of the force table in one step.
    pub fn set_all_forces_enabled(&mut self, enabled: bool) -> Result<()> {
        let changed: Vec<ForceEntry> = self
            .force_table
            .entries()
            .into_iter()
            .filter(|entry| entry.enabled != enabled)
            .collect();
        if changed.is_empty() {
            return Ok(());
        }
        for entry in &changed {
            let value = enabled.then_some(entry.value);
            self.plc.memory.force(entry.address, value)?;
        }
        for entry in &changed {
            if let Some(row) = self.force_table.get_mut(entry.address) {
                row.enabled = enabled;
                if enabled {
                    row.at_ms = self.plc.clock.now_ms;
                }
            }
        }
        let count = changed.len();
        if enabled {
            self.record_diagnostic(
                DiagnosticCode::ForceOn,
                format!("Todos os forçamentos ativados ({count})"),
                DiagnosticOrigin::default(),
            );
        } else {
            self.record_diagnostic(
                DiagnosticCode::ForceOff,
                format!("Todos os forçamentos desativados ({count})"),
                DiagnosticOrigin::default(),
            );
        }
        self.write_outputs()
    }

    /// Replaces the reason shown for a force-table row.
    pub fn set_force_reason(&mut self, address: Address, reason: impl AsRef<str>) -> Result<()> {
        let label = self.profile.format(address);
        let clean = reason.as_ref().trim();
        let reason = if clean.is_empty() {
            "Manual".to_owned()
        } else {
            clean.to_owned()
        };
        let Some(row) = self.force_table.get_mut(address) else {
            return Err(Error::Invalid(format!(
                "Endereço {label} não está na tabela de forçamentos"
            )));
        };
        row.reason = reason;
        Ok(())
    }

    /// Real scan measurements, separate from the deterministic virtual clock.
    pub fn metrics(&self) -> clp_core::ScanMetrics {
        self.plc.metrics()
    }

    /// Active input and output forces in stable address order.
    pub fn active_forces(&self) -> Vec<(Address, Value)> {
        self.plc.memory.active_forces()
    }

    /// Number of active input and output forces.
    pub fn forced_count(&self) -> usize {
        self.plc.memory.active_forces().len()
    }

    /// Releases every active force, removes all force-table rows (including
    /// disabled ones) and sends the resulting outputs to the plant.
    pub fn clear_forces(&mut self) -> Result<()> {
        let active = self.plc.memory.active_forces().len();
        let removed = self.force_table.len().max(active);
        self.force_table.clear();
        self.plc.memory.clear_forces();
        if removed > 0 {
            self.record_diagnostic(
                DiagnosticCode::ForcesCleared,
                format!("Todos os forçamentos limpos ({removed} removido(s))"),
                DiagnosticOrigin::default(),
            );
        }
        self.write_outputs()
    }

    pub fn inject(&mut self, name: &str, fault: Option<Fault>) -> Result<()> {
        let before = self.plant.powered();
        self.plant.inject(name, fault)?;
        if before && !self.plant.powered() {
            self.restore_mode = self.plc.mode();
            self.restore_paused = self.plc.mode() == Mode::Run && self.plc.paused();
            self.plc.restart(false);
            self.math_faults = [false; 2];
        } else if !before && self.plant.powered() {
            // Power coming back is a warm start in every mode, not only RUN: what is not
            // retentive begins again with the initial values of the tags, and no scan runs.
            // The PLC returns in the mode it had, still paused if it was paused.
            self.plc.set_mode(self.restore_mode)?;
            self.warm_start()?;
            if self.restore_paused {
                self.plc.pause();
            }
        }
        self.read_inputs()?;
        self.write_outputs()
    }

    pub fn inject_terminal(&mut self, name: &str, fault: TerminalFault) -> Result<()> {
        self.inject(name, fault.to_fault())
    }

    /// Advance intervening plant ticks before injecting a scripted event.
    pub fn scheduled_event(&mut self, e: &Event) -> Result<()> {
        self.advance_to(e.at_ms)?;
        self.event(e)
    }

    fn event_address(&self, token: &str) -> Result<Address> {
        if let Some(a) = self.links.get(token) {
            Ok(*a)
        } else if let Some(a) = self.internal_instances.resolve(token) {
            Ok(a)
        } else if let Some(a) = self.instance_dbs.resolve(token) {
            Ok(a)
        } else {
            Ok(resolve_typed(&self.profile, &self.tags, &self.udts, token)?)
        }
    }

    /// Checks that the event can be applied to this simulation, without changing it.
    pub fn validate_event(&self, event: &Event) -> Result<()> {
        let token = &event.target;
        match event.action {
            Action::Ack => {
                self.alarms.state(token)?;
                Ok(())
            }
            Action::AckAll => {
                if !token.is_empty() {
                    return Err(Error::Invalid(format!(
                        "Evento ack_all não aceita target '{}'",
                        event.target
                    )));
                }
                Ok(())
            }
            Action::Fault | Action::Clear => {
                self.plant.validate_injection(token, event.fault)?;
                Ok(())
            }
            Action::Set | Action::Force | Action::Release => {
                let a = self.event_address(token)?;
                let value = event.value.map(|v| v.value(a.area.kind())).transpose()?;
                match event.action {
                    Action::Set => {
                        let _ = value.ok_or_else(|| Error::Invalid("SET sem valor".into()))?;
                        if let Some((name, _)) = self.inputs.iter().find(|(_, addr)| *addr == a) {
                            if !self.plant.controls().contains_key(name.as_str()) {
                                return Err(clp_plant::Error::Port(format!(
                                    "'{name}' não é um comando da planta"
                                ))
                                .into());
                            }
                            Ok(())
                        } else if a.area.is_input() || (a.area.writable() && !a.area.is_output()) {
                            Ok(())
                        } else {
                            Err(Error::Invalid(format!(
                                "Use force para E/S de saída. SET inválido em {token}"
                            )))
                        }
                    }
                    Action::Force | Action::Release => {
                        if a.area.is_input() || a.area.is_output() {
                            Ok(())
                        } else {
                            Err(Error::Invalid("Somente E/S permitem forçamento".into()))
                        }
                    }
                    _ => unreachable!(),
                }
            }
        }
    }

    pub fn event(&mut self, e: &Event) -> Result<()> {
        let token = &e.target;
        match e.action {
            Action::Ack => {
                self.ack_alarm(token)?;
                Ok(())
            }
            Action::AckAll => {
                if !token.is_empty() {
                    return Err(Error::Invalid(format!(
                        "Evento ack_all não aceita target '{}'",
                        e.target
                    )));
                }
                self.ack_all_alarms();
                Ok(())
            }
            Action::Fault | Action::Clear => self.inject(token, e.fault),
            Action::Set | Action::Force | Action::Release => {
                let a = self.event_address(token)?;
                let value = e.value.map(|v| v.value(a.area.kind())).transpose()?;
                match e.action {
                    Action::Set => {
                        let v = value.ok_or_else(|| Error::Invalid("SET sem valor".into()))?;
                        if a.area.is_input() {
                            self.input(a, v)?;
                        } else if a.area.writable() && !a.area.is_output() {
                            self.plc.memory.write(a, v)?;
                        } else {
                            return Err(Error::Invalid(format!(
                                "Use force para E/S de saída. SET inválido em {token}"
                            )));
                        }
                    }
                    Action::Force | Action::Release => {
                        self.force_with_reason(a, value, "Cenário")?
                    }
                    _ => unreachable!(),
                }
                self.used.insert(a);
                Ok(())
            }
        }
    }

    fn read_inputs(&mut self) -> Result<()> {
        for (name, address) in &self.inputs {
            self.plc
                .memory
                .set_input(*address, self.plant.signal(name)?)?;
        }
        Ok(())
    }

    /// Refresh the virtual field inputs and return every input address with
    /// its effective value (after input forces). Used by external runtime
    /// backends before exchanging the field image with a remote PLC.
    #[cfg(all(feature = "modbus-backend", not(target_arch = "wasm32")))]
    pub(crate) fn external_inputs(&mut self) -> Result<Vec<(Address, Value)>> {
        self.read_inputs()?;
        self.plc.memory.latch_inputs();
        let mut values = Vec::new();
        for area in [Area::Input, Area::AnalogInput] {
            for index in 0..self.profile.memory.count(area) {
                let address = Address::new(area, index);
                values.push((address, self.plc.memory.effective(address)?));
            }
        }
        Ok(values)
    }

    /// Commit outputs read from a remote PLC into the local process image,
    /// publish them to the field honoring output forces, stamp changes and
    /// drive the virtual plant actuators.
    #[cfg(all(feature = "modbus-backend", not(target_arch = "wasm32")))]
    pub(crate) fn external_commit(
        &mut self,
        outputs: &[(Address, Value)],
        clock: clp_core::Clock,
    ) -> Result<()> {
        for &(address, value) in outputs {
            if !address.area.is_output() {
                return Err(Error::Invalid(format!(
                    "Saída externa inválida para {:?}",
                    address.area
                )));
            }
            self.plc.memory.write(address, value)?;
        }
        self.plc.memory.publish_outputs(true);
        self.plc.clock = clock;
        self.plc.memory.stamp_changes(clock);
        self.write_outputs()
    }

    pub(crate) fn write_outputs(&mut self) -> Result<()> {
        for (name, value) in &mut self.commands {
            *value = self.plc.memory.field(self.links[name])?;
        }
        Ok(self.plant.drive(&self.commands)?)
    }

    pub(crate) fn advance_to(&mut self, t: u64) -> Result<()> {
        if t < self.now_ms || t > self.next_scan_ms {
            return Err(Error::Invalid(
                "Avanço de tempo fora do intervalo de scan".into(),
            ));
        }
        let previous = self.plant.time_ms;
        if self.plant.step_ms == 0 {
            return Err(Error::Invalid("O passo da planta deve ser positivo".into()));
        }
        while self
            .plant
            .time_ms
            .checked_add(self.plant.step_ms)
            .is_some_and(|next| next <= t)
        {
            self.plant.step()?;
        }
        if previous != self.plant.time_ms {
            self.state = self.plant.state();
        }
        self.now_ms = t;
        Ok(())
    }

    /// Advances one observable phase of a scan, matching the headless GUI:
    /// entering RUN first, advancing the plant and sampling inputs before a
    /// new scan, and driving the outputs when the last phase finishes.
    pub fn step_phase(&mut self) -> Result<clp_core::PhaseOutcome> {
        let overruns = self.plc.metrics.overrun_count;
        if self.plc.mode() != Mode::Run {
            self.mode(Mode::Run)?;
        }
        if !self.plant.powered() {
            return Ok(clp_core::PhaseOutcome::Idle);
        }
        if !self.plc.phase_active() {
            let t = self.next_scan_ms;
            self.advance_to(t)?;
            self.read_inputs()?;
        }
        let outcome = match self.plc.step_phase() {
            Ok(outcome) => outcome,
            Err(error) => {
                let error = Error::from(error);
                self.record_execution_fault(&error);
                self.observe_arithmetic_flags(false);
                self.record_scan_overrun_since(overruns);
                return Err(error);
            }
        };
        self.observe_arithmetic_flags(true);
        if matches!(
            outcome,
            clp_core::PhaseOutcome::Phase(clp_core::ScanPhase::WriteOutputs)
        ) {
            let write_result = self.write_outputs();
            if let Err(error) = &write_result {
                self.record_execution_fault(error);
            }
            if let Err(error) = write_result {
                self.record_scan_overrun_since(overruns);
                return Err(error);
            }
            self.next_scan_ms = self.next_scan_ms.saturating_add(self.plc.timing.period_ms);
            self.evaluate_alarms();
        }
        self.record_scan_overrun_since(overruns);
        Ok(outcome)
    }

    /// Executes one debugger step (enter, over or out) inside a scan already
    /// paused at a breakpoint, phase or previous step. Plant time and physical
    /// outputs stay frozen while the step leaves the scan partial; outputs are
    /// driven, the scan period advances and alarms are evaluated only when the
    /// step completes the scan.
    pub fn step_debug(&mut self, kind: clp_core::StepKind) -> Result<clp_core::StepOutcome> {
        let overruns = self.plc.metrics.overrun_count;
        if self.plc.mode() != Mode::Run || !self.plant.powered() {
            return Ok(clp_core::StepOutcome::Idle);
        }
        let outcome = match self.plc.step_debug(kind) {
            Ok(outcome) => outcome,
            Err(error) => {
                let error = Error::from(error);
                self.record_execution_fault(&error);
                self.observe_arithmetic_flags(false);
                self.record_scan_overrun_since(overruns);
                return Err(error);
            }
        };
        if matches!(outcome, clp_core::StepOutcome::Idle) {
            return Ok(outcome);
        }
        self.observe_arithmetic_flags(true);
        if matches!(outcome, clp_core::StepOutcome::Complete) {
            let write_result = self.write_outputs();
            if let Err(error) = &write_result {
                self.record_execution_fault(error);
            }
            if let Err(error) = write_result {
                self.record_scan_overrun_since(overruns);
                return Err(error);
            }
            self.next_scan_ms = self.next_scan_ms.saturating_add(self.plc.timing.period_ms);
            self.evaluate_alarms();
        }
        self.record_scan_overrun_since(overruns);
        Ok(outcome)
    }

    /// Advance to the next PLC tick. A breakpoint keeps the same timestamp
    /// until the suspended scan commits, even if controls change meanwhile.
    pub fn tick(&mut self, single_step: bool) -> Result<Outcome> {
        if !single_step
            && self.plant.powered()
            && (self.plc.mode() != Mode::Run || self.plc.paused())
        {
            return Ok(Outcome::Idle);
        }
        let overruns = self.plc.metrics.overrun_count;
        let previous_mode = self.plc.mode();
        self.advance_to(self.next_scan_ms)?;
        self.read_inputs()?;
        let result = if !self.plant.powered() {
            Ok(Outcome::Idle)
        } else if single_step {
            // A single step from STOP also enters RUN, so it starts warm like any other STOP to RUN.
            if self.plc.mode() == Mode::Stop && self.plc.fault().is_none() {
                self.warm_start()?;
            }
            self.plc.step().map_err(Error::from)
        } else {
            self.plc.scan().map_err(Error::from)
        };
        let failed = result.is_err();
        if let Err(error) = &result {
            self.record_execution_fault(error);
        }
        let write_result = self.write_outputs();
        if let Err(error) = &write_result
            && !failed
        {
            self.record_execution_fault(error);
        }
        if let Err(error) = write_result {
            self.observe_arithmetic_flags(false);
            self.record_scan_overrun_since(overruns);
            return Err(error);
        }
        self.observe_arithmetic_flags(!failed);
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(error) => {
                self.record_scan_overrun_since(overruns);
                return Err(error);
            }
        };
        if single_step && matches!(outcome, Outcome::Complete) {
            if previous_mode != Mode::Run && self.plc.mode() == Mode::Run {
                self.record_diagnostic(
                    DiagnosticCode::Mode,
                    format!(
                        "Modo alterado de {} para RUN (passo único)",
                        mode_name(previous_mode)
                    ),
                    DiagnosticOrigin::default(),
                );
            }
            self.note_step(previous_mode);
        }
        if !matches!(outcome, Outcome::Breakpoint(_)) {
            self.next_scan_ms = self.next_scan_ms.saturating_add(self.plc.timing.period_ms);
        }
        if !matches!(outcome, Outcome::Idle | Outcome::Breakpoint(_)) {
            self.evaluate_alarms();
        }
        self.record_scan_overrun_since(overruns);
        Ok(outcome)
    }

    fn record_execution_fault(&mut self, error: &Error) {
        let (code, origin) = match error {
            Error::Plc(clp_core::Error::Watchdog { rung, .. }) => (
                DiagnosticCode::Watchdog,
                DiagnosticOrigin::network(rung.saturating_sub(1)),
            ),
            Error::Plc(clp_core::Error::Arithmetic(_)) => {
                (DiagnosticCode::ArithmeticFault, DiagnosticOrigin::default())
            }
            _ => (DiagnosticCode::ScanFault, DiagnosticOrigin::default()),
        };
        self.record_diagnostic(code, error.to_string(), origin);
    }

    pub(crate) fn record_scan_overrun_since(&mut self, before: u64) {
        let metrics = self.plc.metrics();
        if metrics.overrun_count > before {
            let duration_us = metrics.last_scan_us;
            let period_ms = self.plc.timing.period_ms;
            self.record_diagnostic(
                DiagnosticCode::ScanOverrun,
                format!("Estouro de scan: {duration_us} µs excederam o ciclo de {period_ms} ms"),
                DiagnosticOrigin::default(),
            );
        }
    }

    fn observe_arithmetic_flags(&mut self, warn: bool) {
        for (index, address) in [clp_core::OVERFLOW, clp_core::DIV_ZERO]
            .into_iter()
            .enumerate()
        {
            let active = matches!(self.plc.memory.read(address), Ok(Value::Bool(true)));
            if active && !self.math_faults[index] && warn {
                let message = if index == 0 {
                    "Estouro aritmético sinalizado ($OVERFLOW)"
                } else {
                    "Divisão ou MOD por zero sinalizado ($DIV0)"
                };
                self.record_diagnostic(
                    DiagnosticCode::ArithmeticWarning,
                    message,
                    DiagnosticOrigin::default(),
                );
            }
            self.math_faults[index] = active;
        }
    }

    pub(crate) fn note_step(&mut self, previous_mode: Mode) {
        let message = if previous_mode != Mode::Run {
            format!(
                "Passo único executado (STEP, {} → RUN)",
                mode_name(previous_mode)
            )
        } else {
            "Passo único executado (STEP)".to_owned()
        };
        self.record_diagnostic(DiagnosticCode::Step, message, DiagnosticOrigin::default());
    }

    pub fn monitored(&self) -> BTreeSet<Address> {
        let mut addresses = self.used.clone();
        for a in &self.used {
            let fields: &[Area] = match a.area {
                Area::TimerQ => &[Area::TimerIn, Area::TimerPt, Area::TimerEt],
                Area::CounterQ => &[Area::CounterCv, Area::CounterDown],
                _ => &[],
            };
            for &area in fields {
                addresses.insert(Address::new(area, a.index));
            }
        }
        addresses
    }
}
