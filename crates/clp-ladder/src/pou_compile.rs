//! Project compiler/linker for user POUs and their instance DBs.
use crate::compile::{Compiled, compile_with_context, identifier, literal};
use crate::control::{HiddenSlots, InternalInstances};
use crate::pou::{
    BoundVar, FbInstance, InstanceDbs, Pou, PouBindings, PouBody, PouCallArg, PouCallBlock,
    PouCallHost, PouInterface, PouJob, PouKind, PouSection, PouType, PouVar, is_pou_call_target,
    pou_call_id, pou_call_target, validate_pous,
};
use crate::{Diagram, Element, Error, Rung, Tags, UdtDefs};
use clp_core::{
    Address, Area, DataType, Layout, Network, Node, Operand, Operation, Program, Registry, Routine,
    Value,
};
use clp_profiles::Profile;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Result of compiling all POUs of a project into one `clp_core::Program`.
pub struct LinkedProgram {
    pub program: Program,
    pub layout: Layout,
    pub addresses: BTreeSet<Address>,
    pub warnings: Vec<String>,
    pub internal_instances: InternalInstances,
    pub instance_dbs: InstanceDbs,
    pub st_bindings: BTreeMap<String, Address>,
}

impl LinkedProgram {
    /// Initial values of every instance DB field, for simulation startup.
    pub fn db_initials(&self) -> BTreeMap<Address, Value> {
        self.instance_dbs
            .fields()
            .map(|field| (field.address, field.initial))
            .collect()
    }
}

struct Image {
    program: Program,
    main_len: usize,
    addresses: BTreeSet<Address>,
    warnings: Vec<String>,
    bindings: BTreeMap<String, Address>,
}

struct Fragment {
    program: Program,
    addresses: BTreeSet<Address>,
    warnings: Vec<String>,
}

struct WrapperSpec {
    id: usize,
    diagram: Diagram,
    bounds: BTreeMap<String, BoundVar>,
    tokens: BTreeMap<String, Address>,
}

struct Preprocessed {
    diagram: Diagram,
    wrappers: Vec<WrapperSpec>,
}

/// Allocates and links user POUs, their instance DBs and call routines.
pub struct PouCompiler {
    profile: Profile,
    tags: Tags,
    udts: UdtDefs,
    pous: BTreeMap<String, Pou>,
    layout: Layout,
    slots: HiddenSlots,
    next_db: u32,
    next_id: usize,
    next_fc: usize,
    internal: InternalInstances,
    dbs: InstanceDbs,
    instances: BTreeMap<String, FbInstance>,
    pending_ids: VecDeque<usize>,
    jobs: BTreeMap<usize, PouJob>,
    resets: BTreeMap<usize, Vec<(Address, Value)>>,
    expected_ids: Vec<usize>,
    fragments: BTreeMap<usize, Fragment>,
    transparent_wrappers: BTreeMap<usize, String>,
    main_ladder: Option<Image>,
    main_st: Option<Image>,
    scope: String,
}

impl PouCompiler {
    pub fn new(
        profile: &Profile,
        tags: &Tags,
        udts: &UdtDefs,
        pous: &[Pou],
    ) -> Result<Self, Error> {
        validate_pous(pous, profile)?;
        let mut map = BTreeMap::new();
        for pou in pous {
            if map.insert(pou.name.clone(), pou.clone()).is_some() {
                return Err(Error::Invalid(format!("POU duplicado: '{}'", pou.name)));
            }
        }
        for pou in map.values() {
            for (_, var) in pou.interface.iter() {
                if let PouType::Named(type_name) = &var.ty {
                    let Some(target) = map.get(type_name) else {
                        return Err(Error::Invalid(format!(
                            "POU '{}' declara '{}' com tipo de FB desconhecido '{}'",
                            pou.name, var.name, type_name
                        )));
                    };
                    if target.kind != PouKind::FunctionBlock {
                        return Err(Error::Invalid(format!(
                            "'{}' não é um bloco de função (FB) para a instância '{}' de '{}'",
                            type_name, var.name, pou.name
                        )));
                    }
                }
            }
        }
        Ok(Self {
            profile: profile.clone(),
            tags: tags.clone(),
            udts: udts.clone(),
            pous: map,
            layout: profile.memory.clone(),
            slots: HiddenSlots::new(profile),
            next_db: 0,
            next_id: 0,
            next_fc: 0,
            internal: InternalInstances::default(),
            dbs: InstanceDbs::default(),
            instances: BTreeMap::new(),
            pending_ids: VecDeque::new(),
            jobs: BTreeMap::new(),
            resets: BTreeMap::new(),
            expected_ids: Vec::new(),
            fragments: BTreeMap::new(),
            transparent_wrappers: BTreeMap::new(),
            main_ladder: None,
            main_st: None,
            scope: String::new(),
        })
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn instance_dbs(&self) -> &InstanceDbs {
        &self.dbs
    }

    /// Every address already occupied by Main and queued POU data, for the
    /// Structured Text compiler's reservation set.
    pub fn reserved_addresses(&self) -> BTreeSet<Address> {
        let mut reserved = BTreeSet::new();
        if let Some(image) = &self.main_ladder {
            reserved.extend(image.addresses.iter().copied());
        }
        if let Some(image) = &self.main_st {
            reserved.extend(image.addresses.iter().copied());
        }
        for fragment in self.fragments.values() {
            reserved.extend(fragment.addresses.iter().copied());
        }
        reserved.extend(self.dbs.addresses());
        for (address, _) in self.internal.iter() {
            reserved.insert(address);
        }
        for job in self.jobs.values() {
            for bound in job.bindings.vars.values() {
                reserved.insert(bound.address);
            }
            for instance in job.bindings.instances.values() {
                for bound in instance.vars.values() {
                    reserved.insert(bound.address);
                }
            }
        }
        reserved
    }

    pub fn pou(&self, name: &str) -> Option<&Pou> {
        self.pous.get(name)
    }

    /// Next queued POU body to compile (FIFO, deterministic creation order).
    pub fn next_job(&mut self) -> Option<PouJob> {
        let id = self.pending_ids.pop_front()?;
        self.jobs.get(&id).cloned()
    }

    /// Compiles the legacy Ladder Main diagram, lowering user FB/FC calls into
    /// wrappers and queued routines. Legacy inline `FB`/`USE` stay untouched.
    pub fn compile_main_ladder(&mut self, diagram: &Diagram) -> Result<(), Error> {
        if self.main_ladder.is_some() {
            return Err(Error::Invalid("Main Ladder já compilado".into()));
        }
        let scope = String::new();
        let caller_bounds = PouBindings::default();
        let caller_tokens = BTreeMap::new();
        let pre = self.preprocess_ladder(diagram, &scope, &caller_bounds, &caller_tokens)?;
        let compiled =
            self.compile_ladder_diagram(&pre.diagram, &caller_bounds.vars, &caller_tokens)?;
        for wrapper in pre.wrappers {
            self.compile_wrapper(wrapper)?;
        }
        let Compiled {
            program,
            warnings,
            addresses,
            internal_instances,
            ..
        } = compiled;
        self.internal.merge(&internal_instances);
        let main_len = program.main_len;
        self.main_ladder = Some(Image {
            program,
            main_len,
            addresses,
            warnings,
            bindings: BTreeMap::new(),
        });
        Ok(())
    }

    /// Stores the Structured Text Main compiled with this compiler as host.
    pub fn append_st_main(
        &mut self,
        program: Program,
        addresses: BTreeSet<Address>,
        bindings: BTreeMap<String, Address>,
        warnings: Vec<String>,
    ) -> Result<(), Error> {
        if self.main_st.is_some() {
            return Err(Error::Invalid("Main ST já compilado".into()));
        }
        let main_len = program.main_len;
        self.main_st = Some(Image {
            program,
            main_len,
            addresses,
            warnings,
            bindings,
        });
        Ok(())
    }

    /// Compiles a queued Ladder POU body into a routine fragment.
    pub fn compile_ladder_job(&mut self, job: &PouJob) -> Result<(), Error> {
        let PouBody::Ladder(diagram) = &job.body else {
            return Err(Error::Invalid(format!(
                "POU '{}' não tem corpo Ladder",
                job.pou_name
            )));
        };
        if self.fragments.contains_key(&job.id) {
            return Ok(());
        }
        let previous_scope = std::mem::replace(&mut self.scope, job.key.clone());
        let caller_tokens = binding_tokens(&job.bindings);
        let pre = match self.preprocess_ladder(diagram, &job.key, &job.bindings, &caller_tokens) {
            Ok(pre) => pre,
            Err(error) => {
                self.scope = previous_scope;
                return Err(error);
            }
        };
        let compiled =
            match self.compile_ladder_diagram(&pre.diagram, &job.bindings.vars, &caller_tokens) {
                Ok(compiled) => compiled,
                Err(error) => {
                    self.scope = previous_scope;
                    return Err(error);
                }
            };
        for wrapper in pre.wrappers {
            if let Err(error) = self.compile_wrapper(wrapper) {
                self.scope = previous_scope;
                return Err(error);
            }
        }
        self.scope = previous_scope;
        let Compiled {
            program,
            warnings,
            addresses,
            internal_instances,
            ..
        } = compiled;
        self.internal.merge(&internal_instances);
        let resets = self.resets.get(&job.id).cloned().unwrap_or_default();
        self.finalize_fragment(job.id, program, addresses, warnings, &resets)
    }

    /// Stores a Structured Text POU body compiled with this compiler as host.
    pub fn add_st_job(
        &mut self,
        job: &PouJob,
        program: Program,
        addresses: BTreeSet<Address>,
        warnings: Vec<String>,
    ) -> Result<(), Error> {
        if self.fragments.contains_key(&job.id) {
            return Ok(());
        }
        let resets = self.resets.get(&job.id).cloned().unwrap_or_default();
        self.finalize_fragment(job.id, program, addresses, warnings, &resets)
    }

    /// Runs `f` with the call host scope set to the job instance path.
    pub fn with_body_scope<T>(
        &mut self,
        job: &PouJob,
        f: impl FnOnce(&mut dyn PouCallHost) -> T,
    ) -> T {
        let previous = std::mem::replace(&mut self.scope, job.key.clone());
        let result = f(self as &mut dyn PouCallHost);
        self.scope = previous;
        result
    }

    /// Queues a throwaway instance or call for every project POU not reached
    /// from Main yet, so a diagnostics-only compiler checks every body,
    /// including uncalled POUs. Do not call before linking a runnable program:
    /// the synthetic instances allocate DBs and addresses.
    pub fn enqueue_pou_checks(&mut self) -> Result<(), Error> {
        let pending: Vec<(String, PouKind)> = self
            .pous
            .values()
            .filter(|pou| pou.kind != PouKind::Program)
            .map(|pou| (pou.name.clone(), pou.kind))
            .collect();
        for (name, kind) in pending {
            if self.jobs.values().any(|job| job.pou_name == name) {
                continue;
            }
            match kind {
                PouKind::FunctionBlock => {
                    let mut instance_name = format!("__diag_{name}");
                    let mut suffix = 0usize;
                    while self.instances.contains_key(&instance_name) {
                        suffix = suffix.saturating_add(1);
                        instance_name = format!("__diag_{name}_{suffix}");
                    }
                    self.declare_fb_scope(&name, &instance_name, "", false)
                        .map_err(Error::Invalid)?;
                }
                PouKind::Function => {
                    self.declare_function_call(&name).map_err(Error::Invalid)?;
                }
                PouKind::Program => {}
            }
        }
        Ok(())
    }

    fn compile_ladder_diagram(
        &mut self,
        diagram: &Diagram,
        bounds: &BTreeMap<String, BoundVar>,
        tokens: &BTreeMap<String, Address>,
    ) -> Result<Compiled, Error> {
        compile_with_context(
            diagram,
            &self.profile,
            &self.tags,
            &self.udts,
            &Registry::standard(),
            &mut self.slots,
            bounds,
            tokens,
        )
    }

    fn compile_wrapper(&mut self, wrapper: WrapperSpec) -> Result<(), Error> {
        if self.fragments.contains_key(&wrapper.id) {
            return Ok(());
        }
        let compiled =
            self.compile_ladder_diagram(&wrapper.diagram, &wrapper.bounds, &wrapper.tokens)?;
        let Compiled {
            program,
            warnings,
            addresses,
            internal_instances,
            ..
        } = compiled;
        self.internal.merge(&internal_instances);
        self.finalize_fragment(wrapper.id, program, addresses, warnings, &[])
    }

    fn finalize_fragment(
        &mut self,
        id: usize,
        mut program: Program,
        addresses: BTreeSet<Address>,
        warnings: Vec<String>,
        resets: &[(Address, Value)],
    ) -> Result<(), Error> {
        let mut prologue = Vec::new();
        let registry = Registry::standard();
        for &(address, value) in resets {
            let block = registry
                .create("MOVE", &[Operand::Literal(value), Operand::Ref(address)])
                .map_err(|error| Error::Invalid(format!("Prólogo de POU inválido: {error}")))?;
            prologue.push(Network {
                nodes: vec![Node::new(Operation::Block(block))],
                source: 0,
                powered: false,
                visited: false,
            });
        }
        if !prologue.is_empty() {
            let offset = prologue.len();
            program.remap_targets(|target| {
                if is_pou_call_target(target) {
                    target
                } else {
                    target.saturating_add(offset)
                }
            });
            prologue.extend(program.networks);
            program.networks = prologue;
        }
        let ret = registry
            .create("RET", &[])
            .map_err(|error| Error::Invalid(format!("RET interno inválido: {error}")))?;
        program.networks.push(Network {
            nodes: vec![Node::new(Operation::Block(ret))],
            source: 0,
            powered: false,
            visited: false,
        });
        program.main_len = program.networks.len();
        let routine = if let Some(job) = self.jobs.get(&id) {
            let name = match job.kind {
                PouKind::FunctionBlock => job.key.clone(),
                PouKind::Function | PouKind::Program => job.pou_name.clone(),
            };
            Some(Routine::new(0, name))
        } else {
            self.transparent_wrappers
                .get(&id)
                .map(|name| Routine::transparent(0, name.clone()))
        };
        if let Some(routine) = routine {
            program.routines.push(routine);
            program.routines.sort_by_key(|routine| routine.entry);
        }
        self.fragments.insert(
            id,
            Fragment {
                program,
                addresses,
                warnings,
            },
        );
        Ok(())
    }

    fn new_id(&mut self) -> Result<usize, Error> {
        let id = self.next_id;
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or_else(|| Error::Invalid("Limite de rotinas de POU excedido".into()))?;
        if id >= 100_000_000 {
            return Err(Error::Invalid("Limite de rotinas de POU excedido".into()));
        }
        Ok(id)
    }

    fn set_layout_count(&mut self, area: Area, count: usize) -> Result<(), Error> {
        match area {
            Area::Input => self.layout.inputs = self.layout.inputs.max(count),
            Area::Output => self.layout.outputs = self.layout.outputs.max(count),
            Area::Marker => self.layout.markers = self.layout.markers.max(count),
            Area::AnalogInput => self.layout.analog_inputs = self.layout.analog_inputs.max(count),
            Area::AnalogOutput => {
                self.layout.analog_outputs = self.layout.analog_outputs.max(count)
            }
            Area::Word => self.layout.words = self.layout.words.max(count),
            Area::DWord => self.layout.dwords = self.layout.dwords.max(count),
            Area::Real => self.layout.reals = self.layout.reals.max(count),
            Area::Time => self.layout.times = self.layout.times.max(count),
            Area::TimerQ | Area::TimerIn | Area::TimerPt | Area::TimerEt => {
                self.layout.timers = self.layout.timers.max(count);
            }
            Area::CounterQ | Area::CounterCv | Area::CounterDown => {
                self.layout.counters = self.layout.counters.max(count);
            }
            Area::System => {
                return Err(Error::Invalid(
                    "Dados de instância não podem ocupar bits de sistema".into(),
                ));
            }
        }
        Ok(())
    }

    fn alloc_hidden(&mut self, area: Area) -> Result<Address, Error> {
        let index = self.layout.count(area);
        if index >= 65_536 {
            return Err(Error::Invalid(
                "Limite de memória para dados de instância excedido".into(),
            ));
        }
        self.set_layout_count(area, index.saturating_add(1))?;
        Ok(Address::new(area, index))
    }

    fn alloc_timer(&mut self) -> Result<Address, Error> {
        let index = self.slots.next_timer;
        if index >= 65_536 {
            return Err(Error::Invalid(
                "Limite de temporizadores de instância excedido".into(),
            ));
        }
        self.slots.next_timer += 1;
        self.set_layout_count(Area::TimerQ, index.saturating_add(1))?;
        Ok(Address::new(Area::TimerQ, index))
    }

    fn alloc_counter(&mut self) -> Result<Address, Error> {
        let index = self.slots.next_counter;
        if index >= 65_536 {
            return Err(Error::Invalid(
                "Limite de contadores de instância excedido".into(),
            ));
        }
        self.slots.next_counter += 1;
        self.set_layout_count(Area::CounterQ, index.saturating_add(1))?;
        Ok(Address::new(Area::CounterQ, index))
    }

    fn alloc_for_type(&mut self, ty: &PouType) -> Result<Address, Error> {
        if let Some(kind) = ty.data_type() {
            let area = scalar_area(kind);
            return self.alloc_hidden(area);
        }
        if ty.is_timer() {
            return self.alloc_timer();
        }
        if ty.is_counter() {
            return self.alloc_counter();
        }
        if ty.is_edge() || ty.is_latch() {
            return self.alloc_hidden(Area::Marker);
        }
        Err(Error::Invalid(format!(
            "Tipo de variável não ocupa memória: {ty}"
        )))
    }

    fn declare_fb_scope(
        &mut self,
        type_name: &str,
        instance_name: &str,
        scope: &str,
        fresh: bool,
    ) -> Result<FbInstance, String> {
        if !identifier(instance_name) || literal(instance_name).is_some() {
            return Err(format!("Nome de instância inválido: '{instance_name}'"));
        }
        if !identifier(type_name) {
            return Err(format!("Nome de tipo de FB inválido: '{type_name}'"));
        }
        if scope.matches('.').count() >= 16 {
            return Err(format!(
                "Aninhamento de POUs excedido na instância '{instance_name}'"
            ));
        }
        let key = scoped_key(scope, instance_name);
        if key.matches('.').count() > 16 {
            return Err(format!(
                "Aninhamento de instâncias de FB excedido em '{key}'"
            ));
        }
        if let Some(existing) = self.instances.get(&key) {
            if existing.type_name != type_name {
                return Err(format!(
                    "Instância '{key}' já existe com o tipo {}",
                    existing.type_name
                ));
            }
            if fresh {
                return Err(format!("Instância duplicada: {instance_name}"));
            }
            return Ok(existing.clone());
        }
        let Some(pou) = self.pous.get(type_name).cloned() else {
            return Err(format!("FB desconhecido: {type_name}"));
        };
        if pou.kind != PouKind::FunctionBlock {
            return Err(format!("'{type_name}' não é um bloco de função (FB)"));
        }
        self.next_db = self
            .next_db
            .checked_add(1)
            .ok_or_else(|| "Limite de DBs de instância excedido".to_owned())?;
        let db = self.next_db;
        self.dbs.register_instance(db, &key, type_name)?;
        let mut vars = BTreeMap::new();
        let mut external_vars = BTreeMap::new();
        let mut nested = BTreeMap::new();
        let mut resets = Vec::new();
        let mut byte = 0usize;
        let mut bit = 0u8;
        let siemens_alias = self.profile.syntax == clp_profiles::Syntax::Siemens;
        for (section, var) in pou.interface.iter() {
            match &var.ty {
                ty if ty.is_scalar() || ty.is_edge() || ty.is_latch() => {
                    let address = self
                        .alloc_for_type(ty)
                        .map_err(|error| format!("Instância {key}: {error}"))?;
                    let initial = var
                        .initial_value()
                        .map_err(|error| format!("Instância {key}.{}: {error}", var.name))?
                        .unwrap_or_else(|| {
                            ty.data_type().map_or(Value::Bool(false), DataType::zero)
                        });
                    let bound = BoundVar {
                        ty: ty.clone(),
                        address,
                    };
                    vars.insert(var.name.clone(), bound.clone());
                    if section == PouSection::Temp {
                        resets.extend(reset_entries(var, address, initial));
                    } else {
                        let (field_byte, field_bit) = if ty.is_edge() || ty.is_latch() {
                            next_offset(DataType::Bool, &mut byte, &mut bit)
                        } else {
                            let kind = ty.data_type().unwrap_or(DataType::Bool);
                            next_offset(kind, &mut byte, &mut bit)
                        };
                        self.dbs
                            .add_field(
                                &key,
                                db,
                                &var.name,
                                section,
                                ty.clone(),
                                address,
                                field_byte,
                                field_bit,
                                initial,
                                siemens_alias,
                            )
                            .map_err(|error| format!("Instância {key}: {error}"))?;
                        external_vars.insert(var.name.clone(), bound);
                    }
                }
                ty if ty.is_timer() || ty.is_counter() => {
                    if matches!(
                        section,
                        PouSection::Input | PouSection::Output | PouSection::InOut
                    ) {
                        return Err(format!(
                            "Pino '{}' do FB {type_name} precisa ser escalar",
                            var.name
                        ));
                    }
                    let address = self
                        .alloc_for_type(ty)
                        .map_err(|error| format!("Instância {key}: {error}"))?;
                    let label = format!("{key}.{}", var.name);
                    self.internal.define(address, label.clone());
                    if ty.is_timer() {
                        self.dbs.add_timer(&key, label);
                    } else {
                        self.dbs.add_counter(&key, label);
                    }
                    let bound = BoundVar {
                        ty: ty.clone(),
                        address,
                    };
                    vars.insert(var.name.clone(), bound.clone());
                    if section == PouSection::Temp {
                        resets.extend(reset_entries(var, address, Value::Bool(false)));
                    } else {
                        external_vars.insert(var.name.clone(), bound);
                    }
                }
                PouType::Named(nested_type) => {
                    if section != PouSection::Local {
                        return Err(format!(
                            "Instância '{}' de tipo {nested_type} só pode ser declarada em VAR local",
                            var.name
                        ));
                    }
                    let child = self.declare_fb_scope(nested_type, &var.name, &key, false)?;
                    nested.insert(var.name.clone(), child);
                }
                other => {
                    return Err(format!(
                        "Tipo não suportado na interface de {type_name}: {other}"
                    ));
                }
            }
        }
        let job_id = self.new_id().map_err(|error| error.to_string())?;
        let target = pou_call_target(job_id);
        let instance = FbInstance {
            key: key.clone(),
            type_name: type_name.to_owned(),
            interface: pou.interface.clone(),
            vars: external_vars,
            target,
            db,
        };
        let bindings = PouBindings {
            vars,
            instances: nested,
        };
        let job = PouJob {
            id: job_id,
            key: key.clone(),
            pou_name: pou.name.clone(),
            kind: PouKind::FunctionBlock,
            body: pou.body.clone(),
            interface: pou.interface.clone(),
            bindings,
            target,
            db: Some(db),
        };
        self.jobs.insert(job_id, job);
        self.pending_ids.push_back(job_id);
        self.expected_ids.push(job_id);
        self.resets.insert(job_id, resets);
        self.instances.insert(key, instance.clone());
        Ok(instance)
    }

    fn declare_function_call(
        &mut self,
        callee: &str,
    ) -> Result<(FbInstance, PouInterface), String> {
        if self.scope.matches('.').count() >= 16 {
            return Err(format!(
                "Aninhamento de POUs excedido na chamada de {callee}"
            ));
        }
        let Some(pou) = self.pous.get(callee).cloned() else {
            return Err(format!("FC desconhecido: {callee}"));
        };
        if pou.kind != PouKind::Function {
            return Err(format!("'{callee}' não é uma função (FC)"));
        }
        self.next_fc = self
            .next_fc
            .checked_add(1)
            .ok_or_else(|| "Limite de chamadas de FC excedido".to_owned())?;
        let fc_key = scoped_key(&self.scope, &format!("FC{}", self.next_fc));
        let mut vars = BTreeMap::new();
        let mut nested = BTreeMap::new();
        let mut resets = Vec::new();
        for (section, var) in pou.interface.iter() {
            match &var.ty {
                ty if ty.is_scalar() || ty.is_edge() || ty.is_latch() => {
                    let address = self
                        .alloc_for_type(ty)
                        .map_err(|error| format!("Chamada {callee}: {error}"))?;
                    let initial = var
                        .initial_value()
                        .map_err(|error| format!("Chamada {callee}.{}: {error}", var.name))?
                        .unwrap_or_else(|| {
                            ty.data_type().map_or(Value::Bool(false), DataType::zero)
                        });
                    vars.insert(
                        var.name.clone(),
                        BoundVar {
                            ty: ty.clone(),
                            address,
                        },
                    );
                    if matches!(
                        section,
                        PouSection::Output | PouSection::Local | PouSection::Temp
                    ) {
                        // FC calls keep no state: outputs start from their declared
                        // initial every call, while inputs/in-outs are copied in by
                        // the call wrapper before the body runs.
                        resets.extend(reset_entries(var, address, initial));
                    }
                }
                ty if ty.is_timer() || ty.is_counter() => {
                    if matches!(
                        section,
                        PouSection::Input | PouSection::Output | PouSection::InOut
                    ) {
                        return Err(format!(
                            "Pino '{}' da FC {callee} precisa ser escalar",
                            var.name
                        ));
                    }
                    let address = self
                        .alloc_for_type(ty)
                        .map_err(|error| format!("Chamada {callee}: {error}"))?;
                    let label = format!("{fc_key}.{}", var.name);
                    self.internal.define(address, label);
                    vars.insert(
                        var.name.clone(),
                        BoundVar {
                            ty: ty.clone(),
                            address,
                        },
                    );
                    if matches!(section, PouSection::Local | PouSection::Temp) {
                        resets.extend(reset_entries(var, address, Value::Bool(false)));
                    }
                }
                PouType::Named(nested_type) => {
                    if section != PouSection::Local {
                        return Err(format!(
                            "Instância '{}' de tipo {nested_type} só pode ser declarada em VAR local",
                            var.name
                        ));
                    }
                    let child = self.declare_fb_scope(nested_type, &var.name, &fc_key, false)?;
                    nested.insert(var.name.clone(), child);
                }
                other => {
                    return Err(format!(
                        "Tipo não suportado na interface de {callee}: {other}"
                    ));
                }
            }
        }
        let job_id = self.new_id().map_err(|error| error.to_string())?;
        let target = pou_call_target(job_id);
        let instance = FbInstance {
            key: fc_key.clone(),
            type_name: callee.to_owned(),
            interface: pou.interface.clone(),
            vars: vars.clone(),
            target,
            db: 0,
        };
        let bindings = PouBindings {
            vars,
            instances: nested,
        };
        let job = PouJob {
            id: job_id,
            key: fc_key,
            pou_name: pou.name.clone(),
            kind: PouKind::Function,
            body: pou.body.clone(),
            interface: pou.interface.clone(),
            bindings,
            target,
            db: None,
        };
        self.jobs.insert(job_id, job);
        self.pending_ids.push_back(job_id);
        self.expected_ids.push(job_id);
        self.resets.insert(job_id, resets);
        Ok((instance, pou.interface))
    }

    fn preprocess_ladder(
        &mut self,
        diagram: &Diagram,
        scope: &str,
        caller_bindings: &PouBindings,
        caller_tokens: &BTreeMap<String, Address>,
    ) -> Result<Preprocessed, Error> {
        let mut inline_fbs = BTreeSet::new();
        for rung in &diagram.rungs {
            if let [Element::Block { op, args }] = rung.elements.as_slice()
                && op == "FB"
                && let Some(name) = args.first()
            {
                inline_fbs.insert(name.clone());
            }
        }
        let mut out_rungs = Vec::with_capacity(diagram.rungs.len());
        let mut wrappers = Vec::new();
        for (index, rung) in diagram.rungs.iter().enumerate() {
            let Some(last) = rung.elements.last() else {
                out_rungs.push(rung.clone());
                continue;
            };
            let Element::Block { op, args } = last else {
                out_rungs.push(rung.clone());
                continue;
            };
            let is_use = op == "USE"
                && args.get(1).is_some_and(|callee| {
                    !inline_fbs.contains(callee) && self.pous.contains_key(callee)
                });
            let is_fc = op == "FC";
            if !is_use && !is_fc {
                if op == "USE"
                    && let Some(callee) = args.get(1)
                    && let Some(pou) = self.pous.get(callee)
                    && pou.kind != PouKind::FunctionBlock
                {
                    return Err(Error::Compile {
                        rung: rung_source(rung, index),
                        reason: format!("'{callee}' não é um bloco de função (FB)"),
                    });
                }
                out_rungs.push(rung.clone());
                continue;
            }
            if args.is_empty() {
                return Err(Error::Compile {
                    rung: rung_source(rung, index),
                    reason: if is_use {
                        "Use USE(instância, tipo, parâmetros...)".into()
                    } else {
                        "Use FC(nome, parâmetros...)".into()
                    },
                });
            }
            let source = rung_source(rung, index) + 1;
            let (instance_name, callee, actuals) = if is_use {
                if args.len() < 2 {
                    return Err(Error::Compile {
                        rung: source,
                        reason: "Use USE(instância, tipo, parâmetros...)".into(),
                    });
                }
                (Some(args[0].clone()), args[1].clone(), args[2..].to_vec())
            } else {
                (None, args[0].clone(), args[1..].to_vec())
            };
            let Some(pou) = self.pous.get(&callee).cloned() else {
                if is_fc {
                    return Err(Error::Compile {
                        rung: source,
                        reason: format!("FC desconhecido: {callee}"),
                    });
                }
                out_rungs.push(rung.clone());
                continue;
            };
            let expected = if is_use {
                if pou.kind != PouKind::FunctionBlock {
                    return Err(Error::Compile {
                        rung: source,
                        reason: format!("'{callee}' não é um bloco de função (FB)"),
                    });
                }
                pou.interface.pin_count()
            } else {
                if pou.kind != PouKind::Function {
                    return Err(Error::Compile {
                        rung: source,
                        reason: format!("'{callee}' não é uma função (FC)"),
                    });
                }
                pou.interface.pin_count()
            };
            if actuals.len() != expected {
                return Err(Error::Compile {
                    rung: source,
                    reason: format!(
                        "Quantidade de argumentos inválida para {callee}: esperado {expected}, recebido {}",
                        actuals.len()
                    ),
                });
            }
            let (instance, interface) = if let Some(instance_name) = instance_name {
                let existing = caller_bindings.instances.get(&instance_name);
                let inst = if let Some(existing) = existing {
                    if existing.type_name != callee {
                        return Err(Error::Compile {
                            rung: source,
                            reason: format!(
                                "Instância '{instance_name}' é do tipo {}, não {callee}",
                                existing.type_name
                            ),
                        });
                    }
                    existing.clone()
                } else {
                    self.declare_fb_scope(&callee, &instance_name, scope, true)
                        .map_err(|reason| Error::Compile {
                            rung: source,
                            reason,
                        })?
                };
                (Some(inst), pou.interface.clone())
            } else {
                let (inst, interface) =
                    self.declare_function_call(&callee)
                        .map_err(|reason| Error::Compile {
                            rung: source,
                            reason,
                        })?;
                (Some(inst), interface)
            };
            let Some(instance) = instance else {
                continue;
            };
            let wrapper_id = self.new_id()?;
            self.expected_ids.push(wrapper_id);
            self.transparent_wrappers.insert(
                wrapper_id,
                if is_use {
                    instance.key.clone()
                } else {
                    callee.clone()
                },
            );
            let mut tokens = caller_tokens.clone();
            let mut before = Vec::new();
            let mut after = Vec::new();
            let mut pin_index = 0usize;
            for (section, formal) in interface.pins() {
                let actual = &actuals[pin_index];
                pin_index += 1;
                let Some(bound) = instance.vars.get(&formal.name) else {
                    return Err(Error::Compile {
                        rung: source,
                        reason: format!(
                            "Campo '{}' ausente na instância {}",
                            formal.name, instance.key
                        ),
                    });
                };
                let field_token = format!("@pou_field_{wrapper_id}_{pin_index}");
                tokens.insert(field_token.clone(), bound.address);
                match section {
                    PouSection::Input => {
                        before.push(Element::block("MOVE", [actual.clone(), field_token]))
                    }
                    PouSection::Output => {
                        after.push(Element::block("MOVE", [field_token, actual.clone()]))
                    }
                    PouSection::InOut => {
                        before.push(Element::block(
                            "MOVE",
                            [actual.clone(), field_token.clone()],
                        ));
                        after.push(Element::block("MOVE", [field_token, actual.clone()]));
                    }
                    _ => {}
                }
            }
            let mut rows = Vec::new();
            for element in before {
                rows.push(Rung {
                    elements: vec![element],
                    comment: String::new(),
                });
            }
            rows.push(Rung {
                elements: vec![Element::block(
                    "CALL",
                    [format!("@pou:{}", call_id_of(instance.target))],
                )],
                comment: String::new(),
            });
            for element in after {
                rows.push(Rung {
                    elements: vec![element],
                    comment: String::new(),
                });
            }
            let wrapper_diagram = Diagram { rungs: rows };
            wrappers.push(WrapperSpec {
                id: wrapper_id,
                diagram: wrapper_diagram,
                bounds: caller_bindings.vars.clone(),
                tokens,
            });
            let mut transformed = rung.clone();
            if let Some(last) = transformed.elements.last_mut() {
                *last = Element::block("CALL", [format!("@pou:{}", wrapper_id)]);
            }
            out_rungs.push(transformed);
        }
        Ok(Preprocessed {
            diagram: Diagram { rungs: out_rungs },
            wrappers,
        })
    }

    pub fn finish(mut self) -> Result<LinkedProgram, Error> {
        if !self.pending_ids.is_empty() {
            return Err(Error::Invalid(format!(
                "Faltam compilar {} corpos de POU",
                self.pending_ids.len()
            )));
        }
        for id in &self.expected_ids {
            if !self.fragments.contains_key(id) {
                let name = self
                    .jobs
                    .get(id)
                    .map(|job| job.pou_name.as_str())
                    .unwrap_or("?");
                return Err(Error::Invalid(format!(
                    "Corpo da POU '{name}' não foi compilado"
                )));
            }
        }
        let ladder = self.main_ladder.take().unwrap_or_else(|| Image {
            program: Program {
                networks: Vec::new(),
                main_len: 0,
                routines: Vec::new(),
            },
            main_len: 0,
            addresses: BTreeSet::new(),
            warnings: Vec::new(),
            bindings: BTreeMap::new(),
        });
        let st = self.main_st.take().unwrap_or_else(|| Image {
            program: Program {
                networks: Vec::new(),
                main_len: 0,
                routines: Vec::new(),
            },
            main_len: 0,
            addresses: BTreeSet::new(),
            warnings: Vec::new(),
            bindings: BTreeMap::new(),
        });
        let lm = ladder.main_len.min(ladder.program.networks.len());
        let st_main = st.main_len.min(st.program.networks.len());
        let st_total = st.program.networks.len();
        let Image {
            program: ladder_program,
            addresses: ladder_addresses,
            warnings: ladder_warnings,
            ..
        } = ladder;
        let Image {
            program: st_program,
            addresses: st_addresses,
            warnings: st_warnings,
            bindings: st_bindings,
            ..
        } = st;
        let Program {
            networks: mut ladder_networks,
            routines: ladder_routines,
            ..
        } = ladder_program;
        let legacy: Vec<Network> = ladder_networks.split_off(lm);
        let fragments: Vec<(usize, Fragment)> =
            std::mem::take(&mut self.fragments).into_iter().collect();
        let mut starts = BTreeMap::new();
        let mut cursor = lm.saturating_add(st_total).saturating_add(legacy.len());
        for (id, fragment) in &fragments {
            starts.insert(*id, cursor);
            cursor = cursor.saturating_add(fragment.program.networks.len());
        }
        let start_of = |target: usize| -> Option<usize> {
            pou_call_id(target).and_then(|id| starts.get(&id).copied())
        };
        let mut ladder_main = Program {
            networks: ladder_networks,
            main_len: lm,
            routines: ladder_routines,
        };
        ladder_main.remap_targets(|target| {
            if is_pou_call_target(target) {
                start_of(target).unwrap_or(target)
            } else if target >= lm {
                target.saturating_add(st_total)
            } else {
                target
            }
        });
        let mut st_program = st_program;
        st_program.remap_targets(|target| {
            if is_pou_call_target(target) {
                start_of(target).unwrap_or(target)
            } else {
                target.saturating_add(lm)
            }
        });
        let mut routines = std::mem::take(&mut ladder_main.routines);
        routines.extend(std::mem::take(&mut st_program.routines));
        // Legacy Ladder routines (SUBROUTINE/FB bodies) sit after the ST main in
        // the final layout, so their own internal targets must shift by the ST
        // size just like targets into them from the Ladder main already did.
        let mut legacy_program = Program {
            networks: legacy,
            main_len: 0,
            routines: Vec::new(),
        };
        legacy_program.remap_targets(|target| {
            if is_pou_call_target(target) {
                start_of(target).unwrap_or(target)
            } else if target >= lm {
                target.saturating_add(st_total)
            } else {
                target
            }
        });
        let legacy = legacy_program.networks;
        let ladder_main_networks = ladder_main.networks;
        let max_source = ladder_main_networks
            .iter()
            .chain(legacy.iter())
            .map(|network| network.source)
            .max();
        let mut next_source = max_source.map_or(0, |source| source.saturating_add(1));
        for network in &mut st_program.networks {
            network.source = next_source;
            next_source = next_source.saturating_add(1);
        }
        let mut networks = Vec::new();
        networks.extend(ladder_main_networks);
        networks.extend(st_program.networks);
        networks.extend(legacy);
        let mut addresses = BTreeSet::new();
        addresses.extend(ladder_addresses);
        addresses.extend(st_addresses);
        let mut warnings = Vec::new();
        warnings.extend(ladder_warnings);
        warnings.extend(st_warnings);
        for (id, mut fragment) in fragments {
            let start = starts.get(&id).copied().unwrap_or(0);
            fragment.program.remap_targets(|target| {
                if is_pou_call_target(target) {
                    start_of(target).unwrap_or(target)
                } else {
                    target.saturating_add(start)
                }
            });
            for network in &mut fragment.program.networks {
                network.source = next_source;
                next_source = next_source.saturating_add(1);
            }
            routines.extend(std::mem::take(&mut fragment.program.routines));
            networks.extend(fragment.program.networks);
            addresses.extend(fragment.addresses);
            warnings.extend(fragment.warnings);
        }
        routines.sort_by_key(|routine| routine.entry);
        self.layout.timers = self.layout.timers.max(self.slots.next_timer);
        self.layout.counters = self.layout.counters.max(self.slots.next_counter);
        addresses.extend(self.dbs.addresses());
        for (address, _) in self.internal.iter() {
            addresses.insert(address);
        }
        Ok(LinkedProgram {
            program: Program {
                networks,
                main_len: lm.saturating_add(st_main),
                routines,
            },
            layout: self.layout,
            addresses,
            warnings,
            internal_instances: self.internal,
            instance_dbs: self.dbs,
            st_bindings,
        })
    }
}

fn rung_source(_rung: &Rung, index: usize) -> usize {
    index
}

fn call_id_of(target: usize) -> usize {
    pou_call_id(target).unwrap_or(0)
}

fn scoped_key(scope: &str, name: &str) -> String {
    if scope.is_empty() {
        name.to_owned()
    } else {
        format!("{scope}.{name}")
    }
}

fn scalar_area(kind: DataType) -> Area {
    match kind {
        DataType::Bool => Area::Marker,
        DataType::Int => Area::Word,
        DataType::DInt => Area::DWord,
        DataType::Real => Area::Real,
        DataType::Time => Area::Time,
    }
}

fn next_offset(kind: DataType, byte: &mut usize, bit: &mut u8) -> (usize, u8) {
    if kind == DataType::Bool {
        let at = (*byte, *bit);
        *bit = bit.saturating_add(1);
        if *bit >= 8 {
            *bit = 0;
            *byte = byte.saturating_add(1);
        }
        return at;
    }
    if *bit != 0 {
        *bit = 0;
        *byte = byte.saturating_add(1);
    }
    if !(*byte).is_multiple_of(2) {
        *byte = byte.saturating_add(1);
    }
    let at = (*byte, 0);
    *byte = byte.saturating_add(if kind == DataType::Int { 2 } else { 4 });
    at
}

fn reset_entries(var: &PouVar, address: Address, initial: Value) -> Vec<(Address, Value)> {
    if var.ty.is_timer() {
        return vec![
            (
                Address::new(Area::TimerQ, address.index),
                Value::Bool(false),
            ),
            (
                Address::new(Area::TimerIn, address.index),
                Value::Bool(false),
            ),
            (Address::new(Area::TimerPt, address.index), Value::Time(0)),
            (Address::new(Area::TimerEt, address.index), Value::Time(0)),
        ];
    }
    if var.ty.is_counter() {
        return vec![
            (
                Address::new(Area::CounterQ, address.index),
                Value::Bool(false),
            ),
            (Address::new(Area::CounterCv, address.index), Value::Int(0)),
            (
                Address::new(Area::CounterDown, address.index),
                Value::Bool(false),
            ),
        ];
    }
    vec![(address, initial)]
}

fn binding_tokens(bindings: &PouBindings) -> BTreeMap<String, Address> {
    let mut tokens = BTreeMap::new();
    for (instance_name, instance) in &bindings.instances {
        for (var_name, bound) in &instance.vars {
            let base = format!("{instance_name}.{var_name}");
            tokens.insert(base.clone(), bound.address);
            let index = bound.address.index;
            if bound.ty.is_timer() {
                tokens.insert(format!("{base}.Q"), Address::new(Area::TimerQ, index));
                tokens.insert(format!("{base}.IN"), Address::new(Area::TimerIn, index));
                tokens.insert(format!("{base}.PT"), Address::new(Area::TimerPt, index));
                tokens.insert(format!("{base}.ET"), Address::new(Area::TimerEt, index));
            } else if bound.ty.is_counter() {
                tokens.insert(format!("{base}.Q"), Address::new(Area::CounterQ, index));
                tokens.insert(format!("{base}.QU"), Address::new(Area::CounterQ, index));
                tokens.insert(format!("{base}.CV"), Address::new(Area::CounterCv, index));
                tokens.insert(format!("{base}.QD"), Address::new(Area::CounterDown, index));
            } else if bound.ty.is_edge() {
                tokens.insert(format!("{base}.Q"), bound.address);
            } else if bound.ty.is_latch() {
                tokens.insert(format!("{base}.Q1"), bound.address);
            }
        }
    }
    tokens
}

fn operand_kind(operand: &Operand) -> Option<DataType> {
    match operand {
        Operand::Literal(value) => Some(value.kind()),
        Operand::Ref(address) => Some(address.area.kind()),
        Operand::Array(access) => Some(access.base.area.kind()),
        Operand::Target(_) => None,
    }
}

fn is_lvalue(operand: &Operand) -> bool {
    matches!(operand, Operand::Ref(_) | Operand::Array(_))
}

fn move_block(source: Operand, destination: Operand) -> PouCallBlock {
    PouCallBlock {
        op: "MOVE".into(),
        operands: vec![source, destination],
    }
}

fn lower_call(
    interface: &PouInterface,
    vars: &BTreeMap<String, BoundVar>,
    target: usize,
    args: Vec<PouCallArg>,
    is_function: bool,
) -> Result<Vec<PouCallBlock>, String> {
    let mut seen = BTreeSet::new();
    let mut before = Vec::new();
    let mut after = Vec::new();
    for arg in args {
        if !seen.insert(arg.name.clone()) {
            return Err(format!("Argumento '{}' repetido", arg.name));
        }
        let Some((section, formal)) = interface.get(&arg.name) else {
            return Err(format!(
                "Argumento '{}' não existe na interface da POU",
                arg.name
            ));
        };
        match section {
            PouSection::Input | PouSection::Output | PouSection::InOut => {}
            _ => {
                return Err(format!(
                    "Variável '{}' ({}) não é um parâmetro da POU",
                    formal.name, section
                ));
            }
        }
        let Some(field) = vars.get(&formal.name).map(|bound| bound.address) else {
            return Err(format!("Campo '{}' sem endereço de instância", formal.name));
        };
        let Some(expected) = formal.ty.data_type() else {
            return Err(format!(
                "Parâmetro '{}' precisa ser escalar, não {}",
                formal.name, formal.ty
            ));
        };
        match section {
            PouSection::Input => {
                if arg.output.is_some() {
                    return Err(format!("VAR_INPUT '{}' não aceita saída =>", formal.name));
                }
                let Some(source) = arg.input else {
                    return Err(format!("Falta valor para VAR_INPUT '{}'", formal.name));
                };
                check_value_type(&source, expected, &formal.name)?;
                before.push(move_block(source, Operand::Ref(field)));
            }
            PouSection::Output => {
                if arg.input.is_some() {
                    return Err(format!("VAR_OUTPUT '{}' precisa usar =>", formal.name));
                }
                if let Some(destination) = arg.output {
                    check_output_type(&destination, expected, &formal.name)?;
                    after.push(move_block(Operand::Ref(field), destination));
                }
            }
            PouSection::InOut => {
                let source = arg
                    .input
                    .or(arg.output)
                    .ok_or_else(|| format!("Falta valor para VAR_IN_OUT '{}'", formal.name))?;
                let destination = arg
                    .output
                    .or(arg.input)
                    .ok_or_else(|| format!("Falta destino para VAR_IN_OUT '{}'", formal.name))?;
                check_output_type(&source, expected, &formal.name)?;
                check_output_type(&destination, expected, &formal.name)?;
                before.push(move_block(source, Operand::Ref(field)));
                after.push(move_block(Operand::Ref(field), destination));
            }
            _ => {}
        }
    }
    if is_function {
        // The ST compiler may omit a function input that declares an initial
        // value; supply it at the call site (before CALL) so explicit inputs
        // copied by the caller are never overwritten by the routine prologue.
        for (section, formal) in interface.pins() {
            if section != PouSection::Input || seen.contains(&formal.name) {
                continue;
            }
            let Some(field) = vars.get(&formal.name).map(|bound| bound.address) else {
                return Err(format!("Campo '{}' sem endereço de instância", formal.name));
            };
            let initial = formal
                .initial_value()
                .map_err(|error| format!("Parâmetro '{}': {error}", formal.name))?;
            let Some(initial) = initial else {
                return Err(format!("Falta valor para VAR_INPUT '{}'", formal.name));
            };
            before.push(move_block(Operand::Literal(initial), Operand::Ref(field)));
        }
    }
    before.push(PouCallBlock {
        op: "CALL".into(),
        operands: vec![Operand::Target(target)],
    });
    before.extend(after);
    Ok(before)
}

fn check_value_type(operand: &Operand, expected: DataType, name: &str) -> Result<(), String> {
    let Some(actual) = operand_kind(operand) else {
        return Err(format!("Operando inválido para '{}'", name));
    };
    if actual != expected {
        return Err(format!(
            "Tipo incompatível em '{name}': esperado {expected:?}, encontrado {actual:?}"
        ));
    }
    Ok(())
}

fn check_output_type(operand: &Operand, expected: DataType, name: &str) -> Result<(), String> {
    if !is_lvalue(operand) {
        return Err(format!(
            "Destino de '{}' precisa ser um endereço ou variável gravável",
            name
        ));
    }
    check_value_type(operand, expected, name)
}

impl PouCallHost for PouCompiler {
    fn has_pou(&self, name: &str) -> bool {
        self.pous.contains_key(name)
    }

    fn pou(&self, name: &str) -> Option<&Pou> {
        self.pous.get(name)
    }

    fn declare_fb_instance(
        &mut self,
        type_name: &str,
        instance_name: &str,
    ) -> Result<FbInstance, String> {
        let scope = self.scope.clone();
        self.declare_fb_scope(type_name, instance_name, &scope, false)
    }

    fn call_fb_instance(
        &mut self,
        instance: &FbInstance,
        args: Vec<PouCallArg>,
    ) -> Result<Vec<PouCallBlock>, String> {
        lower_call(
            &instance.interface,
            &instance.vars,
            instance.target,
            args,
            false,
        )
    }

    fn call_function(
        &mut self,
        callee: &str,
        args: Vec<PouCallArg>,
    ) -> Result<Vec<PouCallBlock>, String> {
        let (instance, interface) = self.declare_function_call(callee)?;
        lower_call(&interface, &instance.vars, instance.target, args, true)
    }
}
