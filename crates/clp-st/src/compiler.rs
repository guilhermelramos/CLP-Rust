//! Lowering of the Structured Text AST to `clp_core` IR.

use crate::ast::*;
use crate::{Compiled, Diagnostic};
use clp_core::{
    Address, Area, DataType, Network, Node, Operand, Operation, Program, Registry, Value,
};
use clp_ladder::pou::{
    FbInstance, PouBindings, PouCallArg, PouCallBlock, PouCallHost, PouInterface, PouKind,
    PouSection, PouType,
};
use clp_ladder::{Tags, UdtDefs};
use clp_profiles::{Profile, TimerBit};
use std::collections::{BTreeMap, BTreeSet};

const MAX_HIDDEN_INSTANCES: usize = 65_536;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TimerKind {
    Ton,
    Tof,
    Tp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CounterKind {
    Ctu,
    Ctd,
    Ctud,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EdgeKind {
    Rising,
    Falling,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LatchKind {
    Sr,
    Rs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VarKind {
    Scalar {
        ty: DataType,
        readonly: bool,
        from_input: bool,
    },
    Timer(TimerKind),
    Counter(CounterKind),
    Edge(EdgeKind),
    Latch(LatchKind),
    /// User FB instance stored in `Compiler::fb_instances`.
    UserFb(usize),
}

#[derive(Debug, Clone, Copy)]
struct VarInfo {
    kind: VarKind,
    address: Address,
}

#[derive(Debug, Clone, Copy)]
enum Resolved {
    Value { address: Address, ty: DataType },
    Timing(Address),
}

impl Resolved {
    fn ty(self) -> DataType {
        match self {
            Self::Value { ty, .. } => ty,
            Self::Timing(_) => DataType::Bool,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cmp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Cmp {
    fn name(self) -> &'static str {
        match self {
            Self::Eq => "EQ",
            Self::Ne => "NE",
            Self::Lt => "LT",
            Self::Le => "LE",
            Self::Gt => "GT",
            Self::Ge => "GE",
        }
    }

    fn flip(self) -> Self {
        match self {
            Self::Eq => Self::Ne,
            Self::Ne => Self::Eq,
            Self::Lt => Self::Ge,
            Self::Le => Self::Gt,
            Self::Gt => Self::Le,
            Self::Ge => Self::Lt,
        }
    }
}

#[derive(Debug, Clone)]
enum Leaf {
    Contact {
        operand: Operand,
        negated: bool,
        span: Span,
    },
    Compare {
        op: Cmp,
        lhs: Operand,
        rhs: Operand,
        span: Span,
    },
}

#[derive(Debug, Clone)]
enum Cond {
    Leaf(Leaf),
    And(Vec<Cond>),
    Or(Vec<Cond>),
}

#[derive(Debug, Clone)]
enum IrNode {
    Block {
        op: String,
        operands: Vec<Operand>,
        span: Span,
    },
    Parallel(Vec<Vec<IrNode>>),
    Jump(usize),
}

type Label = usize;
type PResult<T> = Result<T, Diagnostic>;

pub(crate) fn compile(
    ast: &Ast,
    profile: &Profile,
    tags: &Tags,
    udts: &UdtDefs,
    reserved: &BTreeSet<Address>,
) -> Result<Compiled, Vec<Diagnostic>> {
    compile_ast(ast, profile, tags, udts, reserved, None, None)
}

pub(crate) fn compile_with_host(
    ast: &Ast,
    profile: &Profile,
    tags: &Tags,
    udts: &UdtDefs,
    reserved: &BTreeSet<Address>,
    host: &mut dyn PouCallHost,
) -> Result<Compiled, Vec<Diagnostic>> {
    compile_ast(ast, profile, tags, udts, reserved, Some(host), None)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn compile_pou_body(
    ast: &Ast,
    interface: &PouInterface,
    bindings: &PouBindings,
    profile: &Profile,
    tags: &Tags,
    udts: &UdtDefs,
    reserved: &BTreeSet<Address>,
    host: &mut dyn PouCallHost,
) -> Result<Compiled, Vec<Diagnostic>> {
    compile_ast(
        ast,
        profile,
        tags,
        udts,
        reserved,
        Some(host),
        Some((interface, bindings)),
    )
}

fn compile_ast(
    ast: &Ast,
    profile: &Profile,
    tags: &Tags,
    udts: &UdtDefs,
    reserved: &BTreeSet<Address>,
    host: Option<&mut dyn PouCallHost>,
    pou: Option<(&PouInterface, &PouBindings)>,
) -> Result<Compiled, Vec<Diagnostic>> {
    if pou.is_some()
        && let Some(first) = ast.decls.first()
    {
        return Err(vec![Diagnostic {
            line: first.span.line,
            col: first.span.col,
            msg: "Declarações VAR_* não são aceitas no corpo de um POU em ST; a interface vem do POU."
                .into(),
        }]);
    }
    let mut compiler = Compiler {
        profile,
        tags,
        udts,
        host,
        fb_instances: Vec::new(),
        vars: BTreeMap::new(),
        bindings: BTreeMap::new(),
        reserved: BTreeMap::new(),
        addresses: BTreeSet::new(),
        initials: BTreeMap::new(),
        temps: Vec::new(),
        networks: Vec::new(),
        labels: Vec::new(),
    };
    for &address in reserved {
        compiler
            .reserved
            .entry(address.area)
            .or_default()
            .insert(address.index);
    }
    compiler.reserve_project(ast).map_err(|error| vec![error])?;
    match pou {
        Some((interface, bindings)) => compiler
            .bind_pou(interface, bindings)
            .map_err(|error| vec![error])?,
        None => compiler.bind_declarations(&ast.decls)?,
    }
    for stmt in &ast.stmts {
        compiler.compile_stmt(stmt).map_err(|error| vec![error])?;
    }
    let labels = compiler.resolve_labels().map_err(|error| vec![error])?;
    let ir = trace_networks(&compiler.networks, &labels);
    let program = compiler
        .build_program(&labels)
        .map_err(|error| vec![error])?;
    Ok(Compiled {
        program,
        bindings: compiler.bindings,
        addresses: compiler.addresses,
        initials: compiler.initials,
        warnings: Vec::new(),
        ir,
    })
}

fn type_name(ty: DataType) -> &'static str {
    match ty {
        DataType::Bool => "BOOL",
        DataType::Int => "INT",
        DataType::DInt => "DINT",
        DataType::Real => "REAL",
        DataType::Time => "TIME",
    }
}

fn area_bank_name(area: Area) -> &'static str {
    match area {
        Area::Input => "entradas",
        Area::Output => "saídas",
        Area::Marker => "marcas",
        Area::AnalogInput => "entradas analógicas",
        Area::AnalogOutput => "saídas analógicas",
        Area::Word => "palavras INT",
        Area::DWord => "palavras DINT",
        Area::Real => "REAL",
        Area::Time => "tempos",
        Area::TimerQ | Area::TimerIn | Area::TimerPt | Area::TimerEt => "temporizadores",
        Area::CounterQ | Area::CounterCv | Area::CounterDown => "contadores",
        Area::System => "bits de sistema",
    }
}

fn numeric_kind(ty: DataType) -> bool {
    matches!(ty, DataType::Int | DataType::DInt | DataType::Real)
}

fn numeric_convertible(from: DataType, to: DataType) -> bool {
    numeric_kind(from) && numeric_kind(to) && from != to
}

fn common_numeric(a: DataType, b: DataType) -> DataType {
    if a == DataType::Real || b == DataType::Real {
        DataType::Real
    } else if a == DataType::DInt || b == DataType::DInt {
        DataType::DInt
    } else {
        DataType::Int
    }
}

fn default_area_for_type(ty: DataType) -> Area {
    match ty {
        DataType::Bool => Area::Marker,
        DataType::Int => Area::Word,
        DataType::DInt => Area::DWord,
        DataType::Real => Area::Real,
        DataType::Time => Area::Time,
    }
}

fn coerce_literal(expr: &Expr, target: DataType) -> Option<Value> {
    match expr {
        Expr::Bool(value, _) if target == DataType::Bool => Some(Value::Bool(*value)),
        Expr::Real(value, _) if target == DataType::Real => Some(Value::Real(*value)),
        Expr::Time(value, _) if target == DataType::Time => Some(Value::Time(*value)),
        Expr::Int {
            value,
            explicit: None,
            ..
        } => match target {
            DataType::Int => i16::try_from(*value).ok().map(Value::Int),
            DataType::DInt => i32::try_from(*value).ok().map(Value::DInt),
            DataType::Real => {
                let real = *value as f32;
                real.is_finite().then_some(Value::Real(real))
            }
            _ => None,
        },
        Expr::Int {
            value,
            explicit: Some(LitKind::Int),
            ..
        } if target == DataType::Int => i16::try_from(*value).ok().map(Value::Int),
        Expr::Int {
            value,
            explicit: Some(LitKind::DInt),
            ..
        } if target == DataType::DInt => i32::try_from(*value).ok().map(Value::DInt),
        _ => None,
    }
}

fn decl_scalar(ty: &DeclType) -> Option<DataType> {
    Some(match ty {
        DeclType::Bool => DataType::Bool,
        DeclType::Int => DataType::Int,
        DeclType::DInt => DataType::DInt,
        DeclType::Real => DataType::Real,
        DeclType::Time => DataType::Time,
        _ => return None,
    })
}

enum InitialProblem {
    NotConstant,
    Incompatible,
}

enum ConstValue {
    Bool(bool),
    Int(i64, Option<LitKind>),
    Real(f32),
    Time(u64),
}

fn const_expr(expr: &Expr) -> Option<ConstValue> {
    match expr {
        Expr::Bool(value, _) => Some(ConstValue::Bool(*value)),
        Expr::Int {
            value, explicit, ..
        } => Some(ConstValue::Int(*value, *explicit)),
        Expr::Real(value, _) => Some(ConstValue::Real(*value)),
        Expr::Time(value, _) => Some(ConstValue::Time(*value)),
        Expr::Unary {
            op: UnOp::Pos,
            expr,
            ..
        } => const_expr(expr),
        Expr::Unary {
            op: UnOp::Neg,
            expr,
            ..
        } => match const_expr(expr)? {
            ConstValue::Int(value, explicit) => {
                Some(ConstValue::Int(value.checked_neg()?, explicit))
            }
            ConstValue::Real(value) => Some(ConstValue::Real(-value)),
            _ => None,
        },
        Expr::Unary { .. } | Expr::Binary { .. } | Expr::Ref(..) | Expr::Call { .. } => None,
    }
}

fn coerce_initial(expr: &Expr, target: DataType) -> Result<Value, InitialProblem> {
    let Some(constant) = const_expr(expr) else {
        return Err(InitialProblem::NotConstant);
    };
    let value = match constant {
        ConstValue::Bool(value) => Value::Bool(value),
        ConstValue::Real(value) => Value::Real(value),
        ConstValue::Time(value) => Value::Time(value),
        ConstValue::Int(value, explicit) => match explicit {
            Some(LitKind::Int) => {
                Value::Int(i16::try_from(value).map_err(|_| InitialProblem::Incompatible)?)
            }
            Some(LitKind::DInt) => {
                Value::DInt(i32::try_from(value).map_err(|_| InitialProblem::Incompatible)?)
            }
            None => {
                if let Ok(small) = i16::try_from(value) {
                    Value::Int(small)
                } else if let Ok(wide) = i32::try_from(value) {
                    Value::DInt(wide)
                } else {
                    return Err(InitialProblem::Incompatible);
                }
            }
        },
    };
    if value.kind() == target {
        return Ok(value);
    }
    match (value, target) {
        (Value::Int(0), DataType::Bool) | (Value::DInt(0), DataType::Bool) => {
            Ok(Value::Bool(false))
        }
        (Value::Int(1), DataType::Bool) | (Value::DInt(1), DataType::Bool) => Ok(Value::Bool(true)),
        (Value::Int(value), DataType::DInt) => Ok(Value::DInt(i32::from(value))),
        (Value::Int(value), DataType::Real) => Ok(Value::Real(f32::from(value))),
        (Value::Int(value), DataType::Time) if value >= 0 => Ok(Value::Time(value as u64)),
        (Value::DInt(value), DataType::Int) => i16::try_from(value)
            .map(Value::Int)
            .map_err(|_| InitialProblem::Incompatible),
        (Value::DInt(value), DataType::Real) => Ok(Value::Real(value as f32)),
        (Value::DInt(value), DataType::Time) if value >= 0 => Ok(Value::Time(value as u64)),
        _ => Err(InitialProblem::Incompatible),
    }
}

fn negate_cond(cond: Cond) -> Cond {
    match cond {
        Cond::And(items) => Cond::Or(items.into_iter().map(negate_cond).collect()),
        Cond::Or(items) => Cond::And(items.into_iter().map(negate_cond).collect()),
        Cond::Leaf(Leaf::Contact {
            operand,
            negated,
            span,
        }) => Cond::Leaf(Leaf::Contact {
            operand,
            negated: !negated,
            span,
        }),
        Cond::Leaf(Leaf::Compare { op, lhs, rhs, span }) => Cond::Leaf(Leaf::Compare {
            op: op.flip(),
            lhs,
            rhs,
            span,
        }),
    }
}

fn cond_nodes(cond: &Cond) -> Vec<IrNode> {
    match cond {
        Cond::Leaf(Leaf::Contact {
            operand,
            negated,
            span,
        }) => vec![IrNode::Block {
            op: if *negated { "NC" } else { "NO" }.to_string(),
            operands: vec![*operand],
            span: *span,
        }],
        Cond::Leaf(Leaf::Compare { op, lhs, rhs, span }) => vec![IrNode::Block {
            op: op.name().to_string(),
            operands: vec![*lhs, *rhs],
            span: *span,
        }],
        Cond::And(items) => {
            let mut nodes = Vec::new();
            for item in items {
                nodes.extend(cond_nodes(item));
            }
            nodes
        }
        Cond::Or(items) => vec![IrNode::Parallel(items.iter().map(cond_nodes).collect())],
    }
}

fn arith_name(op: BinOp) -> Option<&'static str> {
    Some(match op {
        BinOp::Add => "ADD",
        BinOp::Sub => "SUB",
        BinOp::Mul => "MUL",
        BinOp::Div => "DIV",
        BinOp::Mod => "MOD",
        BinOp::And => "AND",
        BinOp::Or => "OR",
        BinOp::Xor => "XOR",
        _ => return None,
    })
}

struct Compiler<'a, 'h> {
    profile: &'a Profile,
    tags: &'a Tags,
    udts: &'a UdtDefs,
    host: Option<&'h mut dyn PouCallHost>,
    fb_instances: Vec<FbInstance>,
    vars: BTreeMap<String, VarInfo>,
    bindings: BTreeMap<String, Address>,
    reserved: BTreeMap<Area, BTreeSet<usize>>,
    addresses: BTreeSet<Address>,
    initials: BTreeMap<Address, Value>,
    temps: Vec<(Area, usize)>,
    networks: Vec<Vec<IrNode>>,
    labels: Vec<Option<usize>>,
}

impl<'a, 'h> Compiler<'a, 'h> {
    fn diag(&self, span: Span, msg: impl Into<String>) -> Diagnostic {
        Diagnostic {
            line: span.line,
            col: span.col,
            msg: msg.into(),
        }
    }

    fn is_reserved(&self, address: Address) -> bool {
        self.reserved
            .get(&address.area)
            .is_some_and(|set| set.contains(&address.index))
    }

    fn reserve(&mut self, address: Address) {
        self.reserved
            .entry(address.area)
            .or_default()
            .insert(address.index);
        self.addresses.insert(address);
    }

    fn reserve_token(&mut self, token: &str) {
        if let Ok(address) = self.profile.address(token) {
            self.reserve(address);
        }
        if let Some((instance, bit)) = self.profile.timer_bit(token) {
            if let Some(address) = bit.address(instance) {
                self.reserve(address);
            }
            if bit == TimerBit::Timing {
                self.reserve(Address::new(Area::TimerIn, instance.index));
                self.reserve(Address::new(Area::TimerQ, instance.index));
            }
        }
        if let Ok(address) = clp_ladder::resolve_typed(self.profile, self.tags, self.udts, token) {
            self.reserve(address);
        }
    }

    fn reserve_expr(&mut self, expr: &Expr) {
        match expr {
            Expr::Ref(token, _) => self.reserve_token(token),
            Expr::Call { args, .. } => {
                for arg in args {
                    self.reserve_expr(arg);
                }
            }
            Expr::Unary { expr, .. } => self.reserve_expr(expr),
            Expr::Binary { lhs, rhs, .. } => {
                self.reserve_expr(lhs);
                self.reserve_expr(rhs);
            }
            Expr::Bool(..) | Expr::Int { .. } | Expr::Real(..) | Expr::Time(..) => {}
        }
    }

    fn reserve_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Assign { target, value, .. } => {
                self.reserve_token(target);
                self.reserve_expr(value);
            }
            Stmt::If {
                branches,
                else_body,
                ..
            } => {
                for (condition, _, body) in branches {
                    self.reserve_expr(condition);
                    for stmt in body {
                        self.reserve_stmt(stmt);
                    }
                }
                if let Some(body) = else_body {
                    for stmt in body {
                        self.reserve_stmt(stmt);
                    }
                }
            }
            Stmt::Case {
                selector,
                branches,
                else_body,
                ..
            } => {
                self.reserve_expr(selector);
                for branch in branches {
                    for stmt in &branch.body {
                        self.reserve_stmt(stmt);
                    }
                }
                if let Some(body) = else_body {
                    for stmt in body {
                        self.reserve_stmt(stmt);
                    }
                }
            }
            Stmt::Call { instance, args, .. } => {
                self.reserve_token(instance);
                for arg in args {
                    self.reserve_expr(&arg.value);
                }
            }
        }
    }

    fn reserve_project(&mut self, ast: &Ast) -> PResult<()> {
        if let Ok(symbols) = clp_ladder::symbols(self.profile, self.tags, self.udts) {
            for decl in symbols.arrays.values() {
                for address in decl.addresses() {
                    self.reserve(address);
                }
            }
            for udt in symbols.udts.values() {
                for address in udt.addresses() {
                    self.reserve(address);
                }
            }
        }
        let tag_names: Vec<String> = self.tags.keys().cloned().collect();
        for name in tag_names {
            if let Ok(address) =
                clp_ladder::resolve_typed(self.profile, self.tags, self.udts, &name)
            {
                self.reserve(address);
            }
        }
        for stmt in &ast.stmts {
            self.reserve_stmt(stmt);
        }
        Ok(())
    }

    fn is_reserved_name(&self, name: &str) -> bool {
        let upper = name.to_ascii_uppercase();
        const RESERVED: &[&str] = &[
            "VAR",
            "VAR_INPUT",
            "VAR_OUTPUT",
            "END_VAR",
            "AT",
            "IF",
            "THEN",
            "ELSIF",
            "ELSE",
            "END_IF",
            "CASE",
            "OF",
            "END_CASE",
            "AND",
            "OR",
            "XOR",
            "NOT",
            "MOD",
            "WHILE",
            "DO",
            "END_WHILE",
            "FOR",
            "TO",
            "BY",
            "END_FOR",
            "REPEAT",
            "UNTIL",
            "END_REPEAT",
            "LOOP",
            "END_LOOP",
            "EXIT",
            "RETURN",
            "TRUE",
            "FALSE",
            "BOOL",
            "INT",
            "DINT",
            "REAL",
            "TIME",
            "TON",
            "TOF",
            "TP",
            "CTU",
            "CTD",
            "CTUD",
            "R_TRIG",
            "F_TRIG",
            "SR",
            "RS",
        ];
        RESERVED.contains(&upper.as_str())
            || self.profile.address(name).is_ok()
            || self.profile.timer_bit(name).is_some()
    }

    fn parse_at_address(&self, text: &str, span: Span) -> PResult<Address> {
        if let Ok(address) = self.profile.address(text) {
            return Ok(address);
        }
        if let Some((instance, bit)) = self.profile.timer_bit(text) {
            return bit.address(instance).ok_or_else(|| {
                self.diag(
                    span,
                    format!("'{text}' é um bit calculado e não pode ser usado em AT."),
                )
            });
        }
        self.profile
            .address(text)
            .map_err(|error| self.diag(span, error.to_string()))
    }

    fn validate_decl(&self, decl: &Decl, address: Address) -> PResult<VarInfo> {
        let span = decl.span;
        match &decl.ty {
            DeclType::Bool | DeclType::Int | DeclType::DInt | DeclType::Real | DeclType::Time => {
                let ty = match &decl.ty {
                    DeclType::Bool => DataType::Bool,
                    DeclType::Int => DataType::Int,
                    DeclType::DInt => DataType::DInt,
                    DeclType::Real => DataType::Real,
                    DeclType::Time => DataType::Time,
                    _ => DataType::Bool,
                };
                let actual = address.area.kind();
                if actual != ty {
                    return Err(self.diag(
                        span,
                        format!(
                            "'{}': endereço {} é {}, esperado {}.",
                            decl.name,
                            self.profile.format(address),
                            type_name(actual),
                            type_name(ty)
                        ),
                    ));
                }
                if decl.section == Section::VarOutput && !address.area.writable() {
                    return Err(self.diag(
                        span,
                        format!(
                            "VAR_OUTPUT '{}' precisa de um endereço gravável, não {}.",
                            decl.name,
                            self.profile.format(address)
                        ),
                    ));
                }
                let from_input = decl.section == Section::VarInput;
                let readonly = from_input || !address.area.writable();
                Ok(VarInfo {
                    kind: VarKind::Scalar {
                        ty,
                        readonly,
                        from_input,
                    },
                    address,
                })
            }
            DeclType::Ton | DeclType::Tof | DeclType::Tp => {
                if address.area != Area::TimerQ {
                    return Err(self.diag(
                        span,
                        format!(
                            "'{}': instância de {} precisa de um endereço de timer (ex.: {}).",
                            decl.name,
                            decl.ty.name(),
                            self.profile.format(Address::new(Area::TimerQ, 0))
                        ),
                    ));
                }
                let kind = match &decl.ty {
                    DeclType::Ton => TimerKind::Ton,
                    DeclType::Tof => TimerKind::Tof,
                    _ => TimerKind::Tp,
                };
                Ok(VarInfo {
                    kind: VarKind::Timer(kind),
                    address,
                })
            }
            DeclType::Ctu | DeclType::Ctd | DeclType::Ctud => {
                if address.area != Area::CounterQ {
                    return Err(self.diag(
                        span,
                        format!(
                            "'{}': instância de {} precisa de um endereço de contador (ex.: {}).",
                            decl.name,
                            decl.ty.name(),
                            self.profile.format(Address::new(Area::CounterQ, 0))
                        ),
                    ));
                }
                let kind = match &decl.ty {
                    DeclType::Ctu => CounterKind::Ctu,
                    DeclType::Ctd => CounterKind::Ctd,
                    _ => CounterKind::Ctud,
                };
                Ok(VarInfo {
                    kind: VarKind::Counter(kind),
                    address,
                })
            }
            DeclType::RTrig | DeclType::FTrig => {
                if address.area.kind() != DataType::Bool || !address.area.writable() {
                    return Err(self.diag(
                        span,
                        format!(
                            "'{}': instância de {} precisa de um endereço BOOL gravável (uma marca ou saída).",
                            decl.name,
                            decl.ty.name()
                        ),
                    ));
                }
                let kind = if matches!(&decl.ty, DeclType::RTrig) {
                    EdgeKind::Rising
                } else {
                    EdgeKind::Falling
                };
                Ok(VarInfo {
                    kind: VarKind::Edge(kind),
                    address,
                })
            }
            DeclType::Sr | DeclType::Rs => {
                if address.area.kind() != DataType::Bool || !address.area.writable() {
                    return Err(self.diag(
                        span,
                        format!(
                            "'{}': instância de {} precisa de um endereço BOOL gravável (uma marca ou saída).",
                            decl.name,
                            decl.ty.name()
                        ),
                    ));
                }
                let kind = if matches!(&decl.ty, DeclType::Sr) {
                    LatchKind::Sr
                } else {
                    LatchKind::Rs
                };
                Ok(VarInfo {
                    kind: VarKind::Latch(kind),
                    address,
                })
            }
            DeclType::Named(_) => Err(self.diag(
                span,
                format!(
                    "Tipo '{}' não pôde ser resolvido como bloco de função para '{}'.",
                    decl.ty.name(),
                    decl.name
                ),
            )),
        }
    }

    fn unknown_type_diag(&self, type_name: &str, var_name: &str, span: Span) -> Diagnostic {
        self.diag(
            span,
            format!(
                "Tipo desconhecido '{type_name}' para '{var_name}'. Use BOOL, INT, DINT, REAL, TIME ou TON/TOF/TP/CTU/CTD/CTUD/R_TRIG/F_TRIG/SR/RS."
            ),
        )
    }

    fn check_named_fb_type(&self, type_name: &str, var_name: &str, span: Span) -> PResult<()> {
        match self.host.as_ref().and_then(|host| host.pou_kind(type_name)) {
            Some(PouKind::FunctionBlock) => Ok(()),
            Some(PouKind::Function) => Err(self.diag(
                span,
                format!("Tipo '{type_name}' para '{var_name}' é uma função (FC), não um bloco de função (FB)."),
            )),
            Some(PouKind::Program) => Err(self.diag(
                span,
                format!("Tipo '{type_name}' para '{var_name}' é um programa, não um bloco de função (FB)."),
            )),
            None => Err(self.unknown_type_diag(type_name, var_name, span)),
        }
    }

    fn declare_user_fb(
        &mut self,
        type_name: &str,
        instance_name: &str,
        span: Span,
    ) -> PResult<usize> {
        let result = match self.host.as_deref_mut() {
            Some(host) => host.declare_fb_instance(type_name, instance_name),
            None => Err(format!(
                "Não há host de POUs para declarar a instância '{instance_name}' do tipo '{type_name}'."
            )),
        };
        let instance = result.map_err(|msg| self.diag(span, msg))?;
        for bound in instance.vars.values() {
            self.reserve(bound.address);
        }
        let index = self.fb_instances.len();
        self.fb_instances.push(instance);
        Ok(index)
    }

    fn check_decl_initial(&self, decl: &Decl, errors: &mut Vec<Diagnostic>) {
        let Some(expr) = &decl.initial else {
            return;
        };
        let span = decl.initial_span.unwrap_or(decl.span);
        let Some(target) = decl_scalar(&decl.ty) else {
            errors.push(self.diag(
                span,
                format!(
                    "Variável '{}' do tipo {} não aceita valor inicial.",
                    decl.name,
                    decl.ty.name()
                ),
            ));
            return;
        };
        match coerce_initial(expr, target) {
            Ok(_) => {}
            Err(InitialProblem::NotConstant) => errors.push(self.diag(
                span,
                format!(
                    "Valor inicial de '{}' precisa ser uma constante (literal sem variáveis).",
                    decl.name
                ),
            )),
            Err(InitialProblem::Incompatible) => errors.push(self.diag(
                span,
                format!(
                    "Valor inicial de '{}' é incompatível com o tipo {}.",
                    decl.name,
                    decl.ty.name()
                ),
            )),
        }
    }

    fn bind_declarations(&mut self, decls: &[Decl]) -> Result<(), Vec<Diagnostic>> {
        let mut seen: BTreeMap<&str, Span> = BTreeMap::new();
        let mut errors = Vec::new();
        for decl in decls {
            if self.is_reserved_name(&decl.name) {
                errors.push(self.diag(
                    decl.span,
                    format!("Nome '{}' reservado ou inválido para variável.", decl.name),
                ));
            }
            if let Some(previous) = seen.insert(decl.name.as_str(), decl.span) {
                errors.push(self.diag(
                    decl.span,
                    format!(
                        "Variável '{}' já declarada na linha {}.",
                        decl.name, previous.line
                    ),
                ));
            }
            self.check_decl_initial(decl, &mut errors);
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        let mut explicit: Vec<Option<VarInfo>> = vec![None; decls.len()];
        for (index, decl) in decls.iter().enumerate() {
            if let DeclType::Named(type_name) = &decl.ty {
                if let Some((at_text, at_span)) = &decl.at {
                    errors.push(self.diag(
                        *at_span,
                        format!(
                            "Instância '{}' do FB '{}' não pode usar AT {at_text}; o DB é alocado pelo host.",
                            decl.name, type_name
                        ),
                    ));
                }
                if self.tags.contains_key(&decl.name) {
                    errors.push(self.diag(
                        decl.span,
                        format!(
                            "Tag '{}' não pode endereçar uma instância de bloco de função.",
                            decl.name
                        ),
                    ));
                }
                if decl.section != Section::Var {
                    errors.push(self.diag(
                        decl.span,
                        format!(
                            "Instância '{}' do FB '{}' só pode ser declarada em VAR.",
                            decl.name, type_name
                        ),
                    ));
                }
                if let Err(error) = self.check_named_fb_type(type_name, &decl.name, decl.type_span)
                {
                    errors.push(error);
                }
                continue;
            }
            let at_address = match &decl.at {
                Some((text, span)) => match self.parse_at_address(text, *span) {
                    Ok(address) => Some(address),
                    Err(error) => {
                        errors.push(error);
                        None
                    }
                },
                None => None,
            };
            let tag_address = if self.tags.contains_key(&decl.name) {
                match clp_ladder::resolve_typed(self.profile, self.tags, self.udts, &decl.name) {
                    Ok(address) => Some(address),
                    Err(error) => {
                        errors.push(self.diag(decl.span, format!("Tag '{}': {error}", decl.name)));
                        None
                    }
                }
            } else {
                None
            };
            if let (Some(at), Some(tag)) = (at_address, tag_address)
                && at != tag
            {
                let at_text = decl
                    .at
                    .as_ref()
                    .map_or_else(|| self.profile.format(at), |(text, _)| text.clone());
                errors.push(self.diag(
                    decl.span,
                    format!(
                        "Tag '{}' aponta para {}, diferente do AT {at_text}.",
                        decl.name,
                        self.profile.format(tag)
                    ),
                ));
                continue;
            }
            if let Some(address) = at_address.or(tag_address) {
                match self.validate_decl(decl, address) {
                    Ok(info) => {
                        self.reserve(info.address);
                        explicit[index] = Some(info);
                    }
                    Err(error) => errors.push(error),
                }
            }
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        for (index, decl) in decls.iter().enumerate() {
            if let DeclType::Named(type_name) = &decl.ty {
                let fb_index = self
                    .declare_user_fb(type_name, &decl.name, decl.span)
                    .map_err(|error| vec![error])?;
                self.vars.insert(
                    decl.name.clone(),
                    VarInfo {
                        kind: VarKind::UserFb(fb_index),
                        address: Address::new(Area::Marker, 0),
                    },
                );
                continue;
            }
            let info = if let Some(info) = explicit[index] {
                info
            } else {
                let area = match &decl.ty {
                    DeclType::Bool => match decl.section {
                        Section::VarInput => Area::Input,
                        Section::VarOutput => Area::Output,
                        Section::Var | Section::VarInOut | Section::VarTemp => Area::Marker,
                    },
                    DeclType::Int => Area::Word,
                    DeclType::DInt => Area::DWord,
                    DeclType::Real => Area::Real,
                    DeclType::Time => Area::Time,
                    DeclType::Ton | DeclType::Tof | DeclType::Tp => Area::TimerQ,
                    DeclType::Ctu | DeclType::Ctd | DeclType::Ctud => Area::CounterQ,
                    DeclType::RTrig | DeclType::FTrig | DeclType::Sr | DeclType::Rs => Area::Marker,
                    DeclType::Named(_) => Area::Marker,
                };
                let address = self
                    .alloc_auto(area, decl.span, &decl.name)
                    .map_err(|error| vec![error])?;
                let info = self
                    .validate_decl(decl, address)
                    .map_err(|error| vec![error])?;
                self.reserve(info.address);
                info
            };
            self.vars.insert(decl.name.clone(), info);
            self.bindings.insert(decl.name.clone(), info.address);
            if let (Some(expr), Some(target)) = (&decl.initial, decl_scalar(&decl.ty))
                && let Ok(value) = coerce_initial(expr, target)
            {
                self.initials.insert(info.address, value);
            }
        }
        Ok(())
    }

    fn bind_pou(&mut self, interface: &PouInterface, bindings: &PouBindings) -> PResult<()> {
        let origin = Span::new(1, 1);
        let mut names: BTreeSet<&str> = BTreeSet::new();
        for (section, var) in interface.iter() {
            if !names.insert(var.name.as_str()) {
                return Err(self.diag(
                    origin,
                    format!("Variável duplicada na interface: '{}'", var.name),
                ));
            }
            if let Err(error) = var.initial_value() {
                return Err(self.diag(origin, format!("{section} em {}: {error}", var.name)));
            }
        }
        let mut registered: BTreeMap<String, usize> = BTreeMap::new();
        for (name, instance) in &bindings.instances {
            for bound in instance.vars.values() {
                self.reserve(bound.address);
            }
            let index = self.fb_instances.len();
            self.fb_instances.push(instance.clone());
            self.vars.insert(
                name.clone(),
                VarInfo {
                    kind: VarKind::UserFb(index),
                    address: Address::new(Area::Marker, 0),
                },
            );
            registered.insert(name.clone(), index);
        }
        for (section, var) in interface.iter() {
            if let PouType::Named(type_name) = &var.ty {
                let Some(instance) = bindings.instances.get(&var.name) else {
                    return Err(self.diag(
                        origin,
                        format!(
                            "Instância '{}' do tipo '{}' sem vínculo de DB em PouBindings.",
                            var.name, type_name
                        ),
                    ));
                };
                if !instance.type_name.eq_ignore_ascii_case(type_name) {
                    return Err(self.diag(
                        origin,
                        format!(
                            "Instância '{}' ligada ao FB '{}', esperado '{}'.",
                            var.name, instance.type_name, type_name
                        ),
                    ));
                }
                if !registered.contains_key(&var.name) {
                    return Err(self.diag(
                        origin,
                        format!(
                            "Instância '{}' do tipo '{}' sem registro em PouBindings.instances.",
                            var.name, type_name
                        ),
                    ));
                }
                continue;
            }
            let Some(bound) = bindings.vars.get(&var.name) else {
                return Err(self.diag(
                    origin,
                    format!(
                        "Interface do POU: variável '{}' ({}) sem endereço vinculado em PouBindings.",
                        var.name, var.ty.name()
                    ),
                ));
            };
            let info = self.validate_bound_var(&var.name, &var.ty, section, bound)?;
            self.reserve(info.address);
            self.vars.insert(var.name.clone(), info);
            self.bindings.insert(var.name.clone(), info.address);
        }
        Ok(())
    }

    fn validate_bound_var(
        &self,
        name: &str,
        ty: &PouType,
        section: PouSection,
        bound: &clp_ladder::pou::BoundVar,
    ) -> PResult<VarInfo> {
        let origin = Span::new(1, 1);
        if !bound.ty.name().eq_ignore_ascii_case(ty.name()) {
            return Err(self.diag(
                origin,
                format!(
                    "Interface do POU: vínculo de '{}' tem tipo {}, esperado {}.",
                    name,
                    bound.ty.name(),
                    ty.name()
                ),
            ));
        }
        let address = bound.address;
        match ty {
            PouType::Bool | PouType::Int | PouType::DInt | PouType::Real | PouType::Time => {
                let data_ty = ty.data_type().unwrap_or(DataType::Bool);
                let actual = address.area.kind();
                if actual != data_ty {
                    return Err(self.diag(
                        origin,
                        format!(
                            "'{}': endereço {} é {}, esperado {}.",
                            name,
                            self.profile.format(address),
                            type_name(actual),
                            type_name(data_ty)
                        ),
                    ));
                }
                let from_input = section == PouSection::Input;
                Ok(VarInfo {
                    kind: VarKind::Scalar {
                        ty: data_ty,
                        readonly: from_input || !address.area.writable(),
                        from_input,
                    },
                    address,
                })
            }
            PouType::Ton | PouType::Tof | PouType::Tp => {
                if address.area != Area::TimerQ {
                    return Err(self.diag(
                        origin,
                        format!(
                            "'{}': instância de {} precisa de um endereço de timer (ex.: {}).",
                            name,
                            ty.name(),
                            self.profile.format(Address::new(Area::TimerQ, 0))
                        ),
                    ));
                }
                let kind = match ty {
                    PouType::Ton => TimerKind::Ton,
                    PouType::Tof => TimerKind::Tof,
                    _ => TimerKind::Tp,
                };
                Ok(VarInfo {
                    kind: VarKind::Timer(kind),
                    address,
                })
            }
            PouType::Ctu | PouType::Ctd | PouType::Ctud => {
                if address.area != Area::CounterQ {
                    return Err(self.diag(
                        origin,
                        format!(
                            "'{}': instância de {} precisa de um endereço de contador (ex.: {}).",
                            name,
                            ty.name(),
                            self.profile.format(Address::new(Area::CounterQ, 0))
                        ),
                    ));
                }
                let kind = match ty {
                    PouType::Ctu => CounterKind::Ctu,
                    PouType::Ctd => CounterKind::Ctd,
                    _ => CounterKind::Ctud,
                };
                Ok(VarInfo {
                    kind: VarKind::Counter(kind),
                    address,
                })
            }
            PouType::RTrig | PouType::FTrig => {
                if address.area.kind() != DataType::Bool || !address.area.writable() {
                    return Err(self.diag(
                        origin,
                        format!(
                            "'{}': instância de {} precisa de um endereço BOOL gravável (uma marca ou saída).",
                            name,
                            ty.name()
                        ),
                    ));
                }
                let kind = if matches!(ty, PouType::RTrig) {
                    EdgeKind::Rising
                } else {
                    EdgeKind::Falling
                };
                Ok(VarInfo {
                    kind: VarKind::Edge(kind),
                    address,
                })
            }
            PouType::Sr | PouType::Rs => {
                if address.area.kind() != DataType::Bool || !address.area.writable() {
                    return Err(self.diag(
                        origin,
                        format!(
                            "'{}': instância de {} precisa de um endereço BOOL gravável (uma marca ou saída).",
                            name,
                            ty.name()
                        ),
                    ));
                }
                let kind = if matches!(ty, PouType::Sr) {
                    LatchKind::Sr
                } else {
                    LatchKind::Rs
                };
                Ok(VarInfo {
                    kind: VarKind::Latch(kind),
                    address,
                })
            }
            PouType::Named(_) => Err(self.diag(
                origin,
                format!(
                    "Instância '{}' do FB '{}' não tem vínculo de DB.",
                    name,
                    ty.name()
                ),
            )),
        }
    }

    fn alloc_auto(&self, area: Area, span: Span, name: &str) -> PResult<Address> {
        let visible = self.profile.memory.count(area);
        let limit = match area {
            Area::TimerQ | Area::CounterQ => MAX_HIDDEN_INSTANCES,
            _ => visible,
        };
        for index in 0..limit {
            let address = Address::new(area, index);
            if !self.is_reserved(address) {
                return Ok(address);
            }
        }
        Err(self.diag(
            span,
            format!(
                "Sem endereço livre no banco de {} do perfil {} para '{name}'.",
                area_bank_name(area),
                self.profile.name
            ),
        ))
    }

    fn alloc_temp(&mut self, ty: DataType, span: Span) -> PResult<Address> {
        let area = default_area_for_type(ty);
        let count = self.profile.memory.count(area);
        for index in (0..count).rev() {
            let address = Address::new(area, index);
            if !self.is_reserved(address) {
                self.reserve(address);
                self.temps.push((area, index));
                return Ok(address);
            }
        }
        Err(self.diag(
            span,
            format!(
                "Sem espaço para temporários {} no banco de {} do perfil {}.",
                type_name(ty),
                area_bank_name(area),
                self.profile.name
            ),
        ))
    }

    fn release_temps(&mut self, mark: usize) {
        while self.temps.len() > mark {
            if let Some((area, index)) = self.temps.pop()
                && let Some(set) = self.reserved.get_mut(&area)
            {
                set.remove(&index);
            }
        }
    }

    fn resolve_token(&self, token: &str, span: Span) -> PResult<Resolved> {
        if let Some((base, field)) = token.split_once('.')
            && let Some(info) = self.vars.get(base)
        {
            let field_upper = field.to_ascii_uppercase();
            match info.kind {
                VarKind::Timer(_) => {
                    let index = info.address.index;
                    return match field_upper.as_str() {
                            "Q" | "QU" | "DN" => Ok(Resolved::Value {
                                address: Address::new(Area::TimerQ, index),
                                ty: DataType::Bool,
                            }),
                            "ET" | "ACC" => Ok(Resolved::Value {
                                address: Address::new(Area::TimerEt, index),
                                ty: DataType::Time,
                            }),
                            "PT" | "PRE" => Ok(Resolved::Value {
                                address: Address::new(Area::TimerPt, index),
                                ty: DataType::Time,
                            }),
                            "IN" | "EN" => Ok(Resolved::Value {
                                address: Address::new(Area::TimerIn, index),
                                ty: DataType::Bool,
                            }),
                            "TT" => Ok(Resolved::Timing(Address::new(Area::TimerQ, index))),
                            _ => Err(self.diag(
                                span,
                                format!(
                                    "Campo '{field}' não existe no temporizador '{base}' (use Q, ET, PT, IN ou TT)."
                                ),
                            )),
                        };
                }
                VarKind::Counter(_) => {
                    let index = info.address.index;
                    return match field_upper.as_str() {
                        "Q" | "QU" => Ok(Resolved::Value {
                            address: Address::new(Area::CounterQ, index),
                            ty: DataType::Bool,
                        }),
                        "CV" => Ok(Resolved::Value {
                            address: Address::new(Area::CounterCv, index),
                            ty: DataType::Int,
                        }),
                        "QD" => Ok(Resolved::Value {
                            address: Address::new(Area::CounterDown, index),
                            ty: DataType::Bool,
                        }),
                        _ => Err(self.diag(
                            span,
                            format!(
                                "Campo '{field}' não existe no contador '{base}' (use Q, CV ou QD)."
                            ),
                        )),
                    };
                }
                VarKind::Edge(_) => {
                    if field_upper == "Q" {
                        return Ok(Resolved::Value {
                            address: info.address,
                            ty: DataType::Bool,
                        });
                    }
                    return Err(self.diag(
                        span,
                        format!("Campo '{field}' não existe em '{base}' (use Q)."),
                    ));
                }
                VarKind::Latch(_) => {
                    if field_upper == "Q1" {
                        return Ok(Resolved::Value {
                            address: info.address,
                            ty: DataType::Bool,
                        });
                    }
                    return Err(self.diag(
                        span,
                        format!("Campo '{field}' não existe em '{base}' (use Q1)."),
                    ));
                }
                VarKind::Scalar { ty, .. } => {
                    return Err(self.diag(
                        span,
                        format!(
                            "Variável '{base}' do tipo {} não tem campos (encontrado '{field}').",
                            type_name(ty)
                        ),
                    ));
                }
                VarKind::UserFb(index) => {
                    return self.resolve_instance_field(index, field, span);
                }
            }
        }
        if let Some(info) = self.vars.get(token) {
            return match info.kind {
                VarKind::Scalar { ty, .. } => Ok(Resolved::Value {
                    address: info.address,
                    ty,
                }),
                VarKind::Timer(_) | VarKind::Counter(_) | VarKind::Edge(_) => Err(self.diag(
                    span,
                    format!("O bloco '{token}' precisa de um campo (ex.: {token}.Q)."),
                )),
                VarKind::Latch(_) => Err(self.diag(
                    span,
                    format!("O bloco '{token}' precisa de um campo (ex.: {token}.Q1)."),
                )),
                VarKind::UserFb(_) => Err(self.diag(
                    span,
                    format!("O bloco '{token}' precisa de um campo (ex.: {token}.Out)."),
                )),
            };
        }
        if let Some((instance, bit)) = self.profile.timer_bit(token) {
            return match bit {
                TimerBit::Enable => Ok(Resolved::Value {
                    address: Address::new(Area::TimerIn, instance.index),
                    ty: DataType::Bool,
                }),
                TimerBit::Done => Ok(Resolved::Value {
                    address: Address::new(Area::TimerQ, instance.index),
                    ty: DataType::Bool,
                }),
                TimerBit::Timing => Ok(Resolved::Timing(instance)),
            };
        }
        if let Ok(address) = self.profile.address(token) {
            return Ok(Resolved::Value {
                address,
                ty: address.area.kind(),
            });
        }
        let tag_lookup = self.tags.contains_key(token)
            || token
                .split_once('.')
                .is_some_and(|(base, _)| self.tags.contains_key(base));
        if tag_lookup {
            return match clp_ladder::resolve_typed(self.profile, self.tags, self.udts, token) {
                Ok(address) => Ok(Resolved::Value {
                    address,
                    ty: address.area.kind(),
                }),
                Err(error) => Err(self.diag(span, error.to_string())),
            };
        }
        if self.profile.is_address_like(token) {
            return match self.profile.address(token) {
                Ok(address) => Ok(Resolved::Value {
                    address,
                    ty: address.area.kind(),
                }),
                Err(error) => Err(self.diag(span, error.to_string())),
            };
        }
        Err(self.diag(span, format!("Variável ou tag '{token}' não declarada.")))
    }

    fn resolve_instance_field(&self, index: usize, path: &str, span: Span) -> PResult<Resolved> {
        let Some(instance) = self.fb_instances.get(index) else {
            return Err(self.diag(span, "Instância de bloco de função sem vínculo de DB."));
        };
        let (member, rest) = match path.split_once('.') {
            Some((member, rest)) => (member, Some(rest)),
            None => (path, None),
        };
        let found = instance
            .interface
            .get(member)
            .and_then(|(section, var)| {
                instance
                    .vars
                    .get(&var.name)
                    .map(|bound| (section, var, bound))
            })
            .or_else(|| {
                instance.interface.iter().find_map(|(section, var)| {
                    if var.name.eq_ignore_ascii_case(member) {
                        instance
                            .vars
                            .get(&var.name)
                            .map(|bound| (section, var, bound))
                    } else {
                        None
                    }
                })
            });
        let Some((_, var, bound)) = found else {
            return Err(self.diag(
                span,
                format!(
                    "Campo '{member}' não existe no FB '{}' da instância.",
                    instance.type_name
                ),
            ));
        };
        let address = bound.address;
        match &var.ty {
            PouType::Ton | PouType::Tof | PouType::Tp => {
                let Some(field) = rest else {
                    return Err(self.diag(
                        span,
                        format!(
                            "O bloco '{}.{member}' precisa de um campo (ex.: {}.{member}.Q).",
                            instance.type_name, instance.type_name
                        ),
                    ));
                };
                let index = address.index;
                match field.to_ascii_uppercase().as_str() {
                    "Q" | "QU" | "DN" => Ok(Resolved::Value {
                        address: Address::new(Area::TimerQ, index),
                        ty: DataType::Bool,
                    }),
                    "ET" | "ACC" => Ok(Resolved::Value {
                        address: Address::new(Area::TimerEt, index),
                        ty: DataType::Time,
                    }),
                    "PT" | "PRE" => Ok(Resolved::Value {
                        address: Address::new(Area::TimerPt, index),
                        ty: DataType::Time,
                    }),
                    "IN" | "EN" => Ok(Resolved::Value {
                        address: Address::new(Area::TimerIn, index),
                        ty: DataType::Bool,
                    }),
                    "TT" => Ok(Resolved::Timing(Address::new(Area::TimerQ, index))),
                    _ => Err(self.diag(
                        span,
                        format!(
                            "Campo '{field}' não existe no temporizador '{}.{member}' (use Q, ET, PT, IN ou TT).",
                            instance.type_name
                        ),
                    )),
                }
            }
            PouType::Ctu | PouType::Ctd | PouType::Ctud => {
                let Some(field) = rest else {
                    return Err(self.diag(
                        span,
                        format!(
                            "O bloco '{}.{member}' precisa de um campo (ex.: {}.{member}.Q).",
                            instance.type_name, instance.type_name
                        ),
                    ));
                };
                let index = address.index;
                match field.to_ascii_uppercase().as_str() {
                    "Q" | "QU" => Ok(Resolved::Value {
                        address: Address::new(Area::CounterQ, index),
                        ty: DataType::Bool,
                    }),
                    "CV" => Ok(Resolved::Value {
                        address: Address::new(Area::CounterCv, index),
                        ty: DataType::Int,
                    }),
                    "QD" => Ok(Resolved::Value {
                        address: Address::new(Area::CounterDown, index),
                        ty: DataType::Bool,
                    }),
                    _ => Err(self.diag(
                        span,
                        format!(
                            "Campo '{field}' não existe no contador '{}.{member}' (use Q, CV ou QD).",
                            instance.type_name
                        ),
                    )),
                }
            }
            PouType::RTrig | PouType::FTrig => match rest {
                None => Ok(Resolved::Value {
                    address,
                    ty: DataType::Bool,
                }),
                Some(field) if field.eq_ignore_ascii_case("Q") => Ok(Resolved::Value {
                    address,
                    ty: DataType::Bool,
                }),
                Some(field) => Err(self.diag(
                    span,
                    format!(
                        "Campo '{field}' não existe em '{}.{member}' (use Q).",
                        instance.type_name
                    ),
                )),
            },
            PouType::Sr | PouType::Rs => match rest {
                Some(field) if field.eq_ignore_ascii_case("Q1") => Ok(Resolved::Value {
                    address,
                    ty: DataType::Bool,
                }),
                Some(field) => Err(self.diag(
                    span,
                    format!(
                        "Campo '{field}' não existe em '{}.{member}' (use Q1).",
                        instance.type_name
                    ),
                )),
                None => Err(self.diag(
                    span,
                    format!(
                        "O bloco '{}.{member}' precisa de um campo (ex.: {}.{member}.Q1).",
                        instance.type_name, instance.type_name
                    ),
                )),
            },
            ty if ty.is_scalar() => {
                if let Some(field) = rest {
                    return Err(self.diag(
                        span,
                        format!(
                            "Variável '{member}' do tipo {} não tem campos (encontrado '{field}').",
                            ty.name()
                        ),
                    ));
                }
                Ok(Resolved::Value {
                    address,
                    ty: ty.data_type().unwrap_or(DataType::Bool),
                })
            }
            PouType::Named(type_name) => Err(self.diag(
                span,
                format!(
                    "Campo '{member}' é uma instância de FB '{type_name}' e precisa de um campo próprio."
                ),
            )),
            _ => Err(self.diag(
                span,
                format!(
                    "Campo '{member}' do tipo {} não é suportado em ST.",
                    var.ty.name()
                ),
            )),
        }
    }

    fn resolve_lvalue(&self, token: &str, span: Span) -> PResult<(Address, DataType)> {
        if let Some(info) = self.vars.get(token) {
            return match info.kind {
                VarKind::Scalar {
                    ty,
                    readonly,
                    from_input,
                } => {
                    if readonly {
                        let message = if from_input {
                            format!("VAR_INPUT '{token}' é somente leitura.")
                        } else {
                            format!("Endereço '{token}' é somente leitura.")
                        };
                        Err(self.diag(span, message))
                    } else if !info.address.area.writable() {
                        Err(self.diag(span, format!("Endereço '{token}' é somente leitura.")))
                    } else {
                        Ok((info.address, ty))
                    }
                }
                VarKind::Timer(_)
                | VarKind::Counter(_)
                | VarKind::Edge(_)
                | VarKind::Latch(_)
                | VarKind::UserFb(_) => {
                    Err(self.diag(span, format!("Não é possível atribuir ao bloco '{token}'.")))
                }
            };
        }
        if let Some((base, _)) = token.split_once('.')
            && matches!(
                self.vars.get(base).map(|info| info.kind),
                Some(
                    VarKind::Timer(_)
                        | VarKind::Counter(_)
                        | VarKind::Edge(_)
                        | VarKind::Latch(_)
                        | VarKind::UserFb(_)
                )
            )
        {
            return Err(self.diag(
                span,
                format!("Não é possível atribuir ao campo de '{base}'."),
            ));
        }
        let resolved = self.resolve_token(token, span)?;
        match resolved {
            Resolved::Timing(_) => Err(self.diag(
                span,
                format!("'{token}' é um bit calculado e não pode ser escrito."),
            )),
            Resolved::Value { address, ty } => {
                if !address.area.writable() {
                    return Err(self.diag(span, format!("Endereço '{token}' é somente leitura.")));
                }
                Ok((address, ty))
            }
        }
    }

    fn type_mismatch(&self, span: Span, expected: DataType, actual: DataType) -> Diagnostic {
        self.diag(
            span,
            format!(
                "Tipo incompatível: esperado {}, encontrado {}.",
                type_name(expected),
                type_name(actual)
            ),
        )
    }

    fn builtin_call_type(&self, name: &str, args: &[Expr], span: Span) -> PResult<DataType> {
        let upper = name.to_ascii_uppercase();
        match upper.as_str() {
            "MIN" | "MAX" => {
                if !(2..=8).contains(&args.len()) {
                    return Err(self.diag(span, format!("{upper} espera de 2 a 8 valores.")));
                }
                let first = self.expr_type(&args[0])?;
                if !numeric_kind(first) {
                    return Err(self.diag(
                        args[0].span(),
                        format!(
                            "{upper} espera valores INT, DINT ou REAL, encontrado {}.",
                            type_name(first)
                        ),
                    ));
                }
                let mut target = first;
                for arg in &args[1..] {
                    let ty = self.expr_type(arg)?;
                    if !numeric_kind(ty) {
                        return Err(self.diag(
                            arg.span(),
                            format!(
                                "{upper} espera valores INT, DINT ou REAL, encontrado {}.",
                                type_name(ty)
                            ),
                        ));
                    }
                    target = common_numeric(target, ty);
                }
                Ok(target)
            }
            "LIMIT" => {
                if args.len() != 3 {
                    return Err(
                        self.diag(span, "LIMIT espera 3 argumentos: mínimo, valor e máximo.")
                    );
                }
                let first = self.expr_type(&args[0])?;
                if !numeric_kind(first) {
                    return Err(self.diag(
                        args[0].span(),
                        format!(
                            "LIMIT espera valores INT, DINT ou REAL, encontrado {}.",
                            type_name(first)
                        ),
                    ));
                }
                let mut target = first;
                for arg in &args[1..] {
                    let ty = self.expr_type(arg)?;
                    if !numeric_kind(ty) {
                        return Err(self.diag(
                            arg.span(),
                            format!(
                                "LIMIT espera valores INT, DINT ou REAL, encontrado {}.",
                                type_name(ty)
                            ),
                        ));
                    }
                    target = common_numeric(target, ty);
                }
                Ok(target)
            }
            "SEL" => {
                if args.len() != 3 {
                    return Err(self.diag(
                        span,
                        "SEL espera 3 argumentos: seletor BOOL, valor para falso e valor para verdadeiro.",
                    ));
                }
                let gate = self.expr_type(&args[0])?;
                if gate != DataType::Bool {
                    return Err(self.type_mismatch(args[0].span(), DataType::Bool, gate));
                }
                let no = self.expr_type(&args[1])?;
                let yes = self.expr_type(&args[2])?;
                if no == yes {
                    Ok(no)
                } else if numeric_kind(no) && numeric_kind(yes) {
                    Ok(common_numeric(no, yes))
                } else {
                    Err(self.type_mismatch(args[2].span(), no, yes))
                }
            }
            "MUX" => {
                if !(3..=9).contains(&args.len()) {
                    return Err(self.diag(span, "MUX espera seletor e de 2 a 8 valores."));
                }
                let selector = self.expr_type(&args[0])?;
                if !matches!(selector, DataType::Int | DataType::DInt) {
                    return Err(self.diag(
                        args[0].span(),
                        format!(
                            "Seletor de MUX precisa ser INT ou DINT, encontrado {}.",
                            type_name(selector)
                        ),
                    ));
                }
                let first = self.expr_type(&args[1])?;
                if first == DataType::Bool {
                    for arg in &args[2..] {
                        let ty = self.expr_type(arg)?;
                        if ty != DataType::Bool {
                            return Err(self.type_mismatch(arg.span(), DataType::Bool, ty));
                        }
                    }
                    Ok(DataType::Bool)
                } else if numeric_kind(first) {
                    let mut target = first;
                    for arg in &args[2..] {
                        let ty = self.expr_type(arg)?;
                        if !numeric_kind(ty) {
                            return Err(self.type_mismatch(arg.span(), target, ty));
                        }
                        target = common_numeric(target, ty);
                    }
                    Ok(target)
                } else {
                    Err(self.diag(
                        args[1].span(),
                        format!(
                            "MUX espera valores BOOL, INT, DINT ou REAL, encontrado {}.",
                            type_name(first)
                        ),
                    ))
                }
            }
            _ => Err(self.diag(
                span,
                format!(
                    "Função '{name}' não é suportada em expressão; use MIN, MAX, LIMIT, SEL ou MUX."
                ),
            )),
        }
    }

    fn expr_type(&self, expr: &Expr) -> PResult<DataType> {
        match expr {
            Expr::Bool(..) => Ok(DataType::Bool),
            Expr::Int {
                value,
                explicit,
                span,
            } => match explicit {
                Some(LitKind::Int) => Ok(DataType::Int),
                Some(LitKind::DInt) => Ok(DataType::DInt),
                None => {
                    if i16::try_from(*value).is_ok() {
                        Ok(DataType::Int)
                    } else if i32::try_from(*value).is_ok() {
                        Ok(DataType::DInt)
                    } else {
                        Err(self.diag(
                            *span,
                            format!("Literal inteiro {value} fora da faixa de DINT."),
                        ))
                    }
                }
            },
            Expr::Real(..) => Ok(DataType::Real),
            Expr::Time(..) => Ok(DataType::Time),
            Expr::Ref(token, span) => Ok(self.resolve_token(token, *span)?.ty()),
            Expr::Call { name, args, span } => self.builtin_call_type(name, args, *span),
            Expr::Unary { op, expr, span } => {
                let inner = self.expr_type(expr)?;
                match op {
                    UnOp::Neg => {
                        if numeric_kind(inner) {
                            Ok(inner)
                        } else {
                            Err(self.diag(
                                *span,
                                format!("Operador '-' não se aplica a {}.", type_name(inner)),
                            ))
                        }
                    }
                    UnOp::Pos => {
                        if numeric_kind(inner) {
                            Ok(inner)
                        } else {
                            Err(self.diag(
                                *span,
                                format!("Operador '+' não se aplica a {}.", type_name(inner)),
                            ))
                        }
                    }
                    UnOp::Not => match inner {
                        DataType::Bool | DataType::Int | DataType::DInt => Ok(inner),
                        _ => Err(self.diag(
                            *span,
                            format!("Operador 'NOT' não se aplica a {}.", type_name(inner)),
                        )),
                    },
                }
            }
            Expr::Binary { op, lhs, rhs, span } => {
                let lt = self.expr_type(lhs)?;
                let rt = self.expr_type(rhs)?;
                match op {
                    BinOp::And | BinOp::Or | BinOp::Xor => {
                        if lt == DataType::Bool && rt == DataType::Bool {
                            Ok(DataType::Bool)
                        } else if matches!(lt, DataType::Int | DataType::DInt)
                            && matches!(rt, DataType::Int | DataType::DInt)
                        {
                            Ok(common_numeric(lt, rt))
                        } else {
                            Err(self.diag(
                                *span,
                                format!(
                                    "Operador '{}' exige dois BOOL ou dois INT/DINT (encontrado {} e {}).",
                                    op.symbol(),
                                    type_name(lt),
                                    type_name(rt)
                                ),
                            ))
                        }
                    }
                    BinOp::Eq | BinOp::Ne => {
                        if lt == rt || (numeric_kind(lt) && numeric_kind(rt)) {
                            Ok(DataType::Bool)
                        } else {
                            Err(self.diag(
                                *span,
                                format!(
                                    "Comparação '{}' entre tipos incompatíveis: {} e {}.",
                                    op.symbol(),
                                    type_name(lt),
                                    type_name(rt)
                                ),
                            ))
                        }
                    }
                    BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                        if lt == DataType::Bool || rt == DataType::Bool {
                            Err(self.diag(*span, "BOOL admite somente '=' e '<>'.".to_string()))
                        } else if lt == rt || (numeric_kind(lt) && numeric_kind(rt)) {
                            Ok(DataType::Bool)
                        } else {
                            Err(self.diag(
                                *span,
                                format!(
                                    "Comparação '{}' entre tipos incompatíveis: {} e {}.",
                                    op.symbol(),
                                    type_name(lt),
                                    type_name(rt)
                                ),
                            ))
                        }
                    }
                    BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => {
                        if numeric_kind(lt) && numeric_kind(rt) {
                            Ok(common_numeric(lt, rt))
                        } else {
                            Err(self.diag(
                                *span,
                                format!(
                                    "Operador '{}' não se aplica a {} e {}.",
                                    op.symbol(),
                                    type_name(lt),
                                    type_name(rt)
                                ),
                            ))
                        }
                    }
                    BinOp::Mod => {
                        if matches!(lt, DataType::Int | DataType::DInt)
                            && matches!(rt, DataType::Int | DataType::DInt)
                        {
                            Ok(common_numeric(lt, rt))
                        } else {
                            Err(self.diag(
                                *span,
                                format!(
                                    "Operador 'MOD' exige operandos INT ou DINT (encontrado {} e {}).",
                                    type_name(lt),
                                    type_name(rt)
                                ),
                            ))
                        }
                    }
                }
            }
        }
    }

    fn natural_literal(&self, expr: &Expr) -> PResult<Option<(Operand, DataType)>> {
        match expr {
            Expr::Bool(value, _) => Ok(Some((
                Operand::Literal(Value::Bool(*value)),
                DataType::Bool,
            ))),
            Expr::Real(value, _) => Ok(Some((
                Operand::Literal(Value::Real(*value)),
                DataType::Real,
            ))),
            Expr::Time(value, _) => Ok(Some((
                Operand::Literal(Value::Time(*value)),
                DataType::Time,
            ))),
            Expr::Int {
                value, explicit, ..
            } => {
                let (value, ty) = match explicit {
                    Some(LitKind::Int) => {
                        let v = i16::try_from(*value).map_err(|_| {
                            self.diag(
                                expr.span(),
                                format!("Literal INT#{value} fora da faixa de INT."),
                            )
                        })?;
                        (Value::Int(v), DataType::Int)
                    }
                    Some(LitKind::DInt) => {
                        let v = i32::try_from(*value).map_err(|_| {
                            self.diag(
                                expr.span(),
                                format!("Literal DINT#{value} fora da faixa de DINT."),
                            )
                        })?;
                        (Value::DInt(v), DataType::DInt)
                    }
                    None => {
                        if let Ok(v) = i16::try_from(*value) {
                            (Value::Int(v), DataType::Int)
                        } else if let Ok(v) = i32::try_from(*value) {
                            (Value::DInt(v), DataType::DInt)
                        } else {
                            return Err(self.diag(
                                expr.span(),
                                format!("Literal inteiro {value} fora da faixa de DINT."),
                            ));
                        }
                    }
                };
                Ok(Some((Operand::Literal(value), ty)))
            }
            _ => Ok(None),
        }
    }

    fn emit(&mut self, nodes: Vec<IrNode>) -> usize {
        let index = self.networks.len();
        self.networks.push(nodes);
        index
    }

    fn new_label(&mut self) -> Label {
        let id = self.labels.len();
        self.labels.push(None);
        id
    }

    fn bind(&mut self, label: Label) {
        if let Some(slot) = self.labels.get_mut(label) {
            *slot = Some(self.networks.len());
        }
    }

    fn emit_jump(&mut self, label: Label) {
        self.emit(vec![IrNode::Jump(label)]);
    }

    fn emit_block(&mut self, op: &str, operands: Vec<Operand>, span: Span) -> usize {
        self.emit(vec![IrNode::Block {
            op: op.to_string(),
            operands,
            span,
        }])
    }

    fn emit_coil_cond(&mut self, cond: &Cond, dest: Address, span: Span) {
        let mut nodes = cond_nodes(cond);
        nodes.push(IrNode::Block {
            op: "COIL".to_string(),
            operands: vec![Operand::Ref(dest)],
            span,
        });
        self.emit(nodes);
    }

    fn materialize_bool(&mut self, expr: &Expr) -> PResult<Address> {
        let cond = self.cond(expr, false)?;
        let temp = self.alloc_temp(DataType::Bool, expr.span())?;
        self.emit_coil_cond(&cond, temp, expr.span());
        Ok(temp)
    }

    fn lower_operand_as(&mut self, expr: &Expr, target: DataType) -> PResult<Operand> {
        if let Some(value) = coerce_literal(expr, target) {
            return Ok(Operand::Literal(value));
        }
        if let Expr::Int {
            value,
            explicit: None,
            span,
        } = expr
        {
            let natural = self.expr_type(expr)?;
            if natural != target {
                return match target {
                    DataType::Int => Err(self.diag(
                        *span,
                        format!("Literal {value} não cabe em INT (faixa -32768..32767)."),
                    )),
                    DataType::DInt => {
                        Err(self.diag(*span, format!("Literal {value} não cabe em DINT.")))
                    }
                    _ => Err(self.type_mismatch(*span, target, natural)),
                };
            }
        }
        let (operand, ty) = self.lower_value(expr)?;
        if ty == target {
            return Ok(operand);
        }
        if numeric_convertible(ty, target) {
            let temp = self.alloc_temp(target, expr.span())?;
            self.emit_block("CONV", vec![operand, Operand::Ref(temp)], expr.span());
            return Ok(Operand::Ref(temp));
        }
        Err(self.type_mismatch(expr.span(), target, ty))
    }

    fn lower_value(&mut self, expr: &Expr) -> PResult<(Operand, DataType)> {
        if let Some((operand, ty)) = self.natural_literal(expr)? {
            return Ok((operand, ty));
        }
        match expr {
            Expr::Bool(..) | Expr::Int { .. } | Expr::Real(..) | Expr::Time(..) => {
                Err(self.diag(expr.span(), "Literal inválido."))
            }
            Expr::Ref(token, span) => match self.resolve_token(token, *span)? {
                Resolved::Value { address, ty } => Ok((Operand::Ref(address), ty)),
                Resolved::Timing(_) => {
                    let temp = self.materialize_bool(expr)?;
                    Ok((Operand::Ref(temp), DataType::Bool))
                }
            },
            Expr::Call { name, args, span } => {
                let upper = name.to_ascii_uppercase();
                let target = self.builtin_call_type(name, args, *span)?;
                match upper.as_str() {
                    "MIN" | "MAX" => {
                        let mut operands = Vec::with_capacity(args.len() + 1);
                        for arg in args {
                            operands.push(self.lower_operand_as(arg, target)?);
                        }
                        let temp = self.alloc_temp(target, *span)?;
                        operands.push(Operand::Ref(temp));
                        self.emit_block(&upper, operands, *span);
                        Ok((Operand::Ref(temp), target))
                    }
                    "LIMIT" => {
                        let low = self.lower_operand_as(&args[0], target)?;
                        let input = self.lower_operand_as(&args[1], target)?;
                        let high = self.lower_operand_as(&args[2], target)?;
                        let temp = self.alloc_temp(target, *span)?;
                        self.emit_block("LIMIT", vec![low, input, high, Operand::Ref(temp)], *span);
                        Ok((Operand::Ref(temp), target))
                    }
                    "SEL" => {
                        let gate = self.lower_operand_as(&args[0], DataType::Bool)?;
                        let no = self.lower_operand_as(&args[1], target)?;
                        let yes = self.lower_operand_as(&args[2], target)?;
                        let temp = self.alloc_temp(target, *span)?;
                        self.emit_block("SEL", vec![gate, no, yes, Operand::Ref(temp)], *span);
                        Ok((Operand::Ref(temp), target))
                    }
                    "MUX" => {
                        let selector_ty = self.expr_type(&args[0])?;
                        let selector = self.lower_operand_as(&args[0], selector_ty)?;
                        let mut values = Vec::with_capacity(args.len() - 1);
                        for arg in &args[1..] {
                            values.push(self.lower_operand_as(arg, target)?);
                        }
                        let last = values.len() - 1;
                        let mut current = values[last];
                        for index in (0..last).rev() {
                            let cond = self.alloc_temp(DataType::Bool, *span)?;
                            let literal = match selector_ty {
                                DataType::DInt => {
                                    Value::DInt(i32::try_from(index).map_err(|_| {
                                        self.diag(*span, "Índice de MUX fora da faixa de DINT.")
                                    })?)
                                }
                                _ => Value::Int(i16::try_from(index).map_err(|_| {
                                    self.diag(*span, "Índice de MUX fora da faixa de INT.")
                                })?),
                            };
                            self.emit(vec![
                                IrNode::Block {
                                    op: "EQ".to_string(),
                                    operands: vec![selector, Operand::Literal(literal)],
                                    span: *span,
                                },
                                IrNode::Block {
                                    op: "COIL".to_string(),
                                    operands: vec![Operand::Ref(cond)],
                                    span: *span,
                                },
                            ]);
                            let result = self.alloc_temp(target, *span)?;
                            self.emit_block(
                                "SEL",
                                vec![
                                    Operand::Ref(cond),
                                    current,
                                    values[index],
                                    Operand::Ref(result),
                                ],
                                *span,
                            );
                            current = Operand::Ref(result);
                        }
                        Ok((current, target))
                    }
                    _ => Err(self.diag(
                        *span,
                        format!("Função '{name}' não é suportada em expressão."),
                    )),
                }
            }
            Expr::Unary {
                op,
                expr: inner,
                span,
            } => {
                let ty = self.expr_type(expr)?;
                if ty == DataType::Bool {
                    let temp = self.materialize_bool(expr)?;
                    return Ok((Operand::Ref(temp), DataType::Bool));
                }
                match op {
                    UnOp::Pos => {
                        let operand = self.lower_operand_as(inner, ty)?;
                        Ok((operand, ty))
                    }
                    UnOp::Neg => {
                        let operand = self.lower_operand_as(inner, ty)?;
                        let temp = self.alloc_temp(ty, *span)?;
                        self.emit_block("NEG", vec![operand, Operand::Ref(temp)], *span);
                        Ok((Operand::Ref(temp), ty))
                    }
                    UnOp::Not => {
                        let operand = self.lower_operand_as(inner, ty)?;
                        let temp = self.alloc_temp(ty, *span)?;
                        self.emit_block("NOT", vec![operand, Operand::Ref(temp)], *span);
                        Ok((Operand::Ref(temp), ty))
                    }
                }
            }
            Expr::Binary { op, lhs, rhs, span } => {
                let ty = self.expr_type(expr)?;
                if ty == DataType::Bool {
                    let temp = self.materialize_bool(expr)?;
                    return Ok((Operand::Ref(temp), DataType::Bool));
                }
                let name = arith_name(*op).ok_or_else(|| {
                    self.diag(*span, "Operação booleana usada como valor numérico.")
                })?;
                let left = self.lower_operand_as(lhs, ty)?;
                let right = self.lower_operand_as(rhs, ty)?;
                let temp = self.alloc_temp(ty, *span)?;
                self.emit_block(name, vec![left, right, Operand::Ref(temp)], *span);
                Ok((Operand::Ref(temp), ty))
            }
        }
    }

    fn lower_comparison_pair(
        &mut self,
        lhs: &Expr,
        rhs: &Expr,
        op: BinOp,
        span: Span,
    ) -> PResult<(Operand, Operand)> {
        let lt = self.expr_type(lhs)?;
        let rt = self.expr_type(rhs)?;
        let target = if lt == rt {
            lt
        } else if numeric_kind(lt) && numeric_kind(rt) {
            common_numeric(lt, rt)
        } else {
            return Err(self.diag(
                span,
                format!(
                    "Comparação '{}' entre tipos incompatíveis: {} e {}.",
                    op.symbol(),
                    type_name(lt),
                    type_name(rt)
                ),
            ));
        };
        let left = self.lower_operand_as(lhs, target)?;
        let right = self.lower_operand_as(rhs, target)?;
        Ok((left, right))
    }

    fn cond(&mut self, expr: &Expr, neg: bool) -> PResult<Cond> {
        let ty = self.expr_type(expr)?;
        if ty != DataType::Bool {
            return Err(self.diag(
                expr.span(),
                format!("Condição precisa ser BOOL, encontrado {}.", type_name(ty)),
            ));
        }
        match expr {
            Expr::Bool(value, span) => Ok(Cond::Leaf(Leaf::Contact {
                operand: Operand::Literal(Value::Bool(*value)),
                negated: neg,
                span: *span,
            })),
            Expr::Ref(token, span) => match self.resolve_token(token, *span)? {
                Resolved::Value { address, .. } => Ok(Cond::Leaf(Leaf::Contact {
                    operand: Operand::Ref(address),
                    negated: neg,
                    span: *span,
                })),
                Resolved::Timing(instance) => {
                    let base = Cond::And(vec![
                        Cond::Leaf(Leaf::Contact {
                            operand: Operand::Ref(Address::new(Area::TimerIn, instance.index)),
                            negated: false,
                            span: *span,
                        }),
                        Cond::Leaf(Leaf::Contact {
                            operand: Operand::Ref(Address::new(Area::TimerQ, instance.index)),
                            negated: true,
                            span: *span,
                        }),
                    ]);
                    Ok(if neg { negate_cond(base) } else { base })
                }
            },
            Expr::Call { span, .. } => {
                let (operand, _) = self.lower_value(expr)?;
                Ok(Cond::Leaf(Leaf::Contact {
                    operand,
                    negated: neg,
                    span: *span,
                }))
            }
            Expr::Unary {
                op: UnOp::Not,
                expr: inner,
                ..
            } => self.cond(inner, !neg),
            Expr::Binary {
                op: op @ (BinOp::And | BinOp::Or | BinOp::Xor),
                lhs,
                rhs,
                span: _,
            } => match op {
                BinOp::And => {
                    if neg {
                        Ok(Cond::Or(vec![self.cond(lhs, true)?, self.cond(rhs, true)?]))
                    } else {
                        Ok(Cond::And(vec![
                            self.cond(lhs, false)?,
                            self.cond(rhs, false)?,
                        ]))
                    }
                }
                BinOp::Or => {
                    if neg {
                        Ok(Cond::And(vec![
                            self.cond(lhs, true)?,
                            self.cond(rhs, true)?,
                        ]))
                    } else {
                        Ok(Cond::Or(vec![
                            self.cond(lhs, false)?,
                            self.cond(rhs, false)?,
                        ]))
                    }
                }
                BinOp::Xor => {
                    let a = self.cond(lhs, false)?;
                    let b = self.cond(rhs, false)?;
                    let not_a = negate_cond(a.clone());
                    let not_b = negate_cond(b.clone());
                    if neg {
                        Ok(Cond::Or(vec![
                            Cond::And(vec![a.clone(), b.clone()]),
                            Cond::And(vec![not_a.clone(), not_b.clone()]),
                        ]))
                    } else {
                        Ok(Cond::Or(vec![
                            Cond::And(vec![a, not_b]),
                            Cond::And(vec![not_a, b]),
                        ]))
                    }
                }
                _ => Err(self.diag(expr.span(), "Operação lógica inválida.")),
            },
            Expr::Binary {
                op: op @ (BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge),
                lhs,
                rhs,
                span,
            } => {
                let cmp = match op {
                    BinOp::Eq => Cmp::Eq,
                    BinOp::Ne => Cmp::Ne,
                    BinOp::Lt => Cmp::Lt,
                    BinOp::Le => Cmp::Le,
                    BinOp::Gt => Cmp::Gt,
                    BinOp::Ge => Cmp::Ge,
                    _ => Cmp::Eq,
                };
                let (left, right) = self.lower_comparison_pair(lhs, rhs, *op, *span)?;
                Ok(Cond::Leaf(Leaf::Compare {
                    op: if neg { cmp.flip() } else { cmp },
                    lhs: left,
                    rhs: right,
                    span: *span,
                }))
            }
            _ => Err(self.diag(expr.span(), "Expressão booleana não suportada em condição.")),
        }
    }

    fn compile_stmt(&mut self, stmt: &Stmt) -> PResult<()> {
        let mark = self.temps.len();
        let result = self.compile_stmt_inner(stmt);
        self.release_temps(mark);
        result
    }

    fn compile_stmts(&mut self, stmts: &[Stmt]) -> PResult<()> {
        for stmt in stmts {
            self.compile_stmt(stmt)?;
        }
        Ok(())
    }

    fn compile_stmt_inner(&mut self, stmt: &Stmt) -> PResult<()> {
        match stmt {
            Stmt::Assign {
                target,
                target_span,
                value,
                span,
            } => self.compile_assign(target, *target_span, value, *span),
            Stmt::If {
                branches,
                else_body,
            } => self.compile_if(branches, else_body.as_deref()),
            Stmt::Case {
                selector,
                selector_span,
                branches,
                else_body,
            } => self.compile_case(selector, *selector_span, branches, else_body.as_deref()),
            Stmt::Call {
                instance,
                instance_span,
                args,
            } => self.compile_call(instance, *instance_span, args),
        }
    }

    fn compile_assign(
        &mut self,
        target: &str,
        target_span: Span,
        value: &Expr,
        span: Span,
    ) -> PResult<()> {
        let (address, ty) = self.resolve_lvalue(target, target_span)?;
        if ty == DataType::Bool {
            let rhs_ty = self.expr_type(value)?;
            if rhs_ty != DataType::Bool {
                return Err(self.diag(
                    value.span(),
                    format!(
                        "Atribuição a '{target}' (BOOL) exige expressão BOOL, encontrado {}.",
                        type_name(rhs_ty)
                    ),
                ));
            }
            let cond = self.cond(value, false)?;
            self.emit_coil_cond(&cond, address, span);
            return Ok(());
        }
        let _rhs_ty = self.expr_type(value)?;
        if let Expr::Binary {
            op:
                op @ (BinOp::Add
                | BinOp::Sub
                | BinOp::Mul
                | BinOp::Div
                | BinOp::Mod
                | BinOp::And
                | BinOp::Or
                | BinOp::Xor),
            lhs,
            rhs,
            span: expr_span,
        } = value
        {
            let natural = self.expr_type(value)?;
            if natural == ty
                && let Some(name) = arith_name(*op)
            {
                let left = self.lower_operand_as(lhs, ty)?;
                let right = self.lower_operand_as(rhs, ty)?;
                self.emit_block(name, vec![left, right, Operand::Ref(address)], *expr_span);
                return Ok(());
            }
        }
        if let Expr::Unary {
            op: op @ (UnOp::Neg | UnOp::Not),
            expr: inner,
            span: expr_span,
        } = value
        {
            let natural = self.expr_type(value)?;
            if natural == ty {
                let operand = self.lower_operand_as(inner, ty)?;
                let name = if *op == UnOp::Neg { "NEG" } else { "NOT" };
                self.emit_block(name, vec![operand, Operand::Ref(address)], *expr_span);
                return Ok(());
            }
        }
        if let Some(literal) = coerce_literal(value, ty) {
            self.emit_block(
                "MOVE",
                vec![Operand::Literal(literal), Operand::Ref(address)],
                span,
            );
            return Ok(());
        }
        let operand = self.lower_operand_as(value, ty)?;
        self.emit_block("MOVE", vec![operand, Operand::Ref(address)], span);
        Ok(())
    }

    fn compile_if(
        &mut self,
        branches: &[(Expr, Span, Vec<Stmt>)],
        else_body: Option<&[Stmt]>,
    ) -> PResult<()> {
        let end = self.new_label();
        let total = branches.len();
        for (index, (condition, _, body)) in branches.iter().enumerate() {
            let next = self.new_label();
            let mark = self.temps.len();
            let cond = self.cond(condition, true)?;
            let mut nodes = cond_nodes(&cond);
            nodes.push(IrNode::Jump(next));
            self.emit(nodes);
            self.release_temps(mark);
            self.compile_stmts(body)?;
            let is_last = index + 1 == total;
            if !is_last || else_body.is_some() {
                self.emit_jump(end);
            }
            self.bind(next);
        }
        if let Some(body) = else_body {
            self.compile_stmts(body)?;
        }
        self.bind(end);
        Ok(())
    }

    fn case_literal(&self, value: i64, ty: DataType, span: Span) -> PResult<Value> {
        match ty {
            DataType::Int => i16::try_from(value).map(Value::Int).map_err(|_| {
                self.diag(
                    span,
                    format!("Rótulo de CASE {value} fora da faixa de INT."),
                )
            }),
            DataType::DInt => i32::try_from(value).map(Value::DInt).map_err(|_| {
                self.diag(
                    span,
                    format!("Rótulo de CASE {value} fora da faixa de DINT."),
                )
            }),
            _ => Err(self.diag(
                span,
                format!(
                    "Seletor de CASE precisa ser INT ou DINT, encontrado {}.",
                    type_name(ty)
                ),
            )),
        }
    }

    fn compile_case(
        &mut self,
        selector: &Expr,
        _selector_span: Span,
        branches: &[CaseBranch],
        else_body: Option<&[Stmt]>,
    ) -> PResult<()> {
        let selector_ty = self.expr_type(selector)?;
        if !matches!(selector_ty, DataType::Int | DataType::DInt) {
            return Err(self.diag(
                selector.span(),
                format!(
                    "Seletor de CASE precisa ser INT ou DINT, encontrado {}.",
                    type_name(selector_ty)
                ),
            ));
        }
        let mark = self.temps.len();
        let (selector_operand, selector_operand_ty) = self.lower_value(selector)?;
        if selector_operand_ty != selector_ty {
            return Err(self.type_mismatch(selector.span(), selector_ty, selector_operand_ty));
        }
        let end = self.new_label();
        let else_label = self.new_label();
        let body_labels: Vec<Label> = (0..branches.len()).map(|_| self.new_label()).collect();
        for (branch, &body_label) in branches.iter().zip(&body_labels) {
            for label in &branch.labels {
                let low = self.case_literal(label.low, selector_ty, label.span)?;
                if label.high == label.low {
                    let compare = IrNode::Block {
                        op: "EQ".to_string(),
                        operands: vec![selector_operand, Operand::Literal(low)],
                        span: label.span,
                    };
                    self.emit(vec![compare, IrNode::Jump(body_label)]);
                } else {
                    let high = self.case_literal(label.high, selector_ty, label.span)?;
                    let ge = IrNode::Block {
                        op: "GE".to_string(),
                        operands: vec![selector_operand, Operand::Literal(low)],
                        span: label.span,
                    };
                    let le = IrNode::Block {
                        op: "LE".to_string(),
                        operands: vec![selector_operand, Operand::Literal(high)],
                        span: label.span,
                    };
                    self.emit(vec![ge, le, IrNode::Jump(body_label)]);
                }
            }
        }
        if else_body.is_some() {
            self.emit_jump(else_label);
        } else {
            self.emit_jump(end);
        }
        self.release_temps(mark);
        let total = branches.len();
        for (index, (branch, &body_label)) in branches.iter().zip(&body_labels).enumerate() {
            self.bind(body_label);
            self.compile_stmts(&branch.body)?;
            let is_last = index + 1 == total;
            if !is_last || else_body.is_some() {
                self.emit_jump(end);
            }
        }
        if let Some(body) = else_body {
            self.bind(else_label);
            self.compile_stmts(body)?;
        } else {
            self.bind(else_label);
        }
        self.bind(end);
        Ok(())
    }

    fn collect_args<'b>(
        &self,
        instance: &str,
        args: &'b [CallArg],
    ) -> PResult<BTreeMap<String, (&'b Expr, Span)>> {
        let mut map = BTreeMap::new();
        for arg in args {
            let key = arg.name.to_ascii_uppercase();
            if arg.kind != ArgKind::Input {
                return Err(self.diag(
                    arg.span,
                    format!(
                        "Saída '=>' não é suportada em '{instance}'; leia o resultado como campo (ex.: {instance}.Q)."
                    ),
                ));
            }
            if map.insert(key, (&arg.value, arg.span)).is_some() {
                return Err(self.diag(
                    arg.span,
                    format!(
                        "Argumento '{}' repetido na chamada de '{instance}'.",
                        arg.name
                    ),
                ));
            }
        }
        Ok(map)
    }

    fn check_args(
        &self,
        instance: &str,
        block_name: &str,
        args: &BTreeMap<String, (&Expr, Span)>,
        allowed: &[&str],
        required: &[&str],
        span: Span,
    ) -> PResult<()> {
        for (name, (_, arg_span)) in args {
            if !allowed.contains(&name.as_str()) {
                return Err(self.diag(
                    *arg_span,
                    format!(
                        "Argumento '{name}' desconhecido em {block_name} ('{instance}'); aceitos: {}.",
                        allowed.join(", ")
                    ),
                ));
            }
        }
        for name in required {
            if !args.contains_key(*name) {
                return Err(self.diag(
                    span,
                    format!("Falta o argumento obrigatório '{name}' na chamada de '{instance}'."),
                ));
            }
        }
        Ok(())
    }

    fn required_arg<'b>(
        &self,
        args: &'b BTreeMap<String, (&'b Expr, Span)>,
        name: &str,
        instance: &str,
        span: Span,
    ) -> PResult<(&'b Expr, Span)> {
        args.get(name).copied().ok_or_else(|| {
            self.diag(
                span,
                format!("Falta o argumento obrigatório '{name}' na chamada de '{instance}'."),
            )
        })
    }

    fn compile_call(
        &mut self,
        instance: &str,
        instance_span: Span,
        args: &[CallArg],
    ) -> PResult<()> {
        if let Some(info) = self.vars.get(instance).copied() {
            return match info.kind {
                VarKind::Scalar { ty, .. } => Err(self.diag(
                    instance_span,
                    format!(
                        "'{instance}' é uma variável {}, não uma instância de bloco funcional.",
                        type_name(ty)
                    ),
                )),
                VarKind::UserFb(index) => {
                    self.compile_user_fb_call(instance, instance_span, index, args)
                }
                _ => self.compile_builtin_call(instance, instance_span, info, args),
            };
        }
        match self
            .host
            .as_ref()
            .and_then(|host| host.pou_kind(instance))
        {
            Some(PouKind::Function) => self.compile_user_fc_call(instance, instance_span, args),
            Some(PouKind::FunctionBlock) => Err(self.diag(
                instance_span,
                format!(
                    "'{instance}' é um bloco de função (FB); declare uma instância em VAR (ex.: Inst : {instance};)."
                ),
            )),
            Some(PouKind::Program) => Err(self.diag(
                instance_span,
                format!("'{instance}' é um programa e não pode ser chamado."),
            )),
            None => Err(self.diag(
                instance_span,
                format!(
                    "Bloco '{instance}' não declarado. Declare uma instância (ex.: {instance} : TON;) em VAR."
                ),
            )),
        }
    }

    fn compile_builtin_call(
        &mut self,
        instance: &str,
        instance_span: Span,
        info: VarInfo,
        args: &[CallArg],
    ) -> PResult<()> {
        let args_map = self.collect_args(instance, args)?;
        match info.kind {
            VarKind::Scalar { ty, .. } => Err(self.diag(
                instance_span,
                format!(
                    "'{instance}' é uma variável {}, não uma instância de bloco funcional.",
                    type_name(ty)
                ),
            )),
            VarKind::UserFb(_) => Err(self.diag(
                instance_span,
                format!("Instância de FB '{instance}' sem vínculo de DB."),
            )),
            VarKind::Timer(kind) => {
                let block_name = match kind {
                    TimerKind::Ton => "TON",
                    TimerKind::Tof => "TOF",
                    TimerKind::Tp => "TP",
                };
                self.check_args(
                    instance,
                    block_name,
                    &args_map,
                    &["IN", "PT", "R"],
                    &["IN", "PT"],
                    instance_span,
                )?;
                let (in_expr, _) = self.required_arg(&args_map, "IN", instance, instance_span)?;
                let in_ty = self.expr_type(in_expr)?;
                if in_ty != DataType::Bool {
                    return Err(self.type_mismatch(in_expr.span(), DataType::Bool, in_ty));
                }
                let cond = self.cond(in_expr, false)?;
                let (pt_expr, _) = self.required_arg(&args_map, "PT", instance, instance_span)?;
                let pt_ty = self.expr_type(pt_expr)?;
                if pt_ty != DataType::Time {
                    return Err(self.type_mismatch(pt_expr.span(), DataType::Time, pt_ty));
                }
                let pt_operand = self.lower_operand_as(pt_expr, DataType::Time)?;
                let reset_operand = match args_map.get("R") {
                    Some((reset_expr, _)) => {
                        let reset_ty = self.expr_type(reset_expr)?;
                        if reset_ty != DataType::Bool {
                            return Err(self.type_mismatch(
                                reset_expr.span(),
                                DataType::Bool,
                                reset_ty,
                            ));
                        }
                        Some(self.lower_operand_as(reset_expr, DataType::Bool)?)
                    }
                    None => None,
                };
                let mut operands = vec![Operand::Ref(info.address), pt_operand];
                if let Some(reset) = reset_operand {
                    operands.push(reset);
                }
                let mut nodes = cond_nodes(&cond);
                nodes.push(IrNode::Block {
                    op: block_name.to_string(),
                    operands,
                    span: instance_span,
                });
                self.emit(nodes);
                Ok(())
            }
            VarKind::Counter(CounterKind::Ctud) => {
                self.check_args(
                    instance,
                    "CTUD",
                    &args_map,
                    &["CU", "CD", "PV", "R", "LD"],
                    &["CU", "CD", "PV"],
                    instance_span,
                )?;
                let (cu_expr, _) = self.required_arg(&args_map, "CU", instance, instance_span)?;
                let cu_ty = self.expr_type(cu_expr)?;
                if cu_ty != DataType::Bool {
                    return Err(self.type_mismatch(cu_expr.span(), DataType::Bool, cu_ty));
                }
                let cond = self.cond(cu_expr, false)?;
                let (cd_expr, _) = self.required_arg(&args_map, "CD", instance, instance_span)?;
                let cd_ty = self.expr_type(cd_expr)?;
                if cd_ty != DataType::Bool {
                    return Err(self.type_mismatch(cd_expr.span(), DataType::Bool, cd_ty));
                }
                let cd_operand = self.lower_operand_as(cd_expr, DataType::Bool)?;
                let (pv_expr, _) = self.required_arg(&args_map, "PV", instance, instance_span)?;
                let pv_ty = self.expr_type(pv_expr)?;
                if !numeric_kind(pv_ty) {
                    return Err(self.diag(
                        pv_expr.span(),
                        format!("PV precisa ser INT, encontrado {}.", type_name(pv_ty)),
                    ));
                }
                let pv_operand = self.lower_operand_as(pv_expr, DataType::Int)?;
                let r_operand = match args_map.get("R") {
                    Some((expr, _)) => {
                        let ty = self.expr_type(expr)?;
                        if ty != DataType::Bool {
                            return Err(self.type_mismatch(expr.span(), DataType::Bool, ty));
                        }
                        self.lower_operand_as(expr, DataType::Bool)?
                    }
                    None => Operand::Literal(Value::Bool(false)),
                };
                let ld_operand = match args_map.get("LD") {
                    Some((expr, _)) => {
                        let ty = self.expr_type(expr)?;
                        if ty != DataType::Bool {
                            return Err(self.type_mismatch(expr.span(), DataType::Bool, ty));
                        }
                        self.lower_operand_as(expr, DataType::Bool)?
                    }
                    None => Operand::Literal(Value::Bool(false)),
                };
                let mut nodes = cond_nodes(&cond);
                nodes.push(IrNode::Block {
                    op: "CTUD".to_string(),
                    operands: vec![
                        Operand::Ref(info.address),
                        pv_operand,
                        cd_operand,
                        r_operand,
                        ld_operand,
                    ],
                    span: instance_span,
                });
                self.emit(nodes);
                Ok(())
            }
            VarKind::Counter(kind) => {
                let (block_name, input_name, optional_name, allowed) = if kind == CounterKind::Ctu {
                    ("CTU", "CU", "R", ["CU", "PV", "R"])
                } else {
                    ("CTD", "CD", "LD", ["CD", "PV", "LD"])
                };
                self.check_args(
                    instance,
                    block_name,
                    &args_map,
                    &allowed,
                    &[input_name, "PV"],
                    instance_span,
                )?;
                let (input_expr, _) =
                    self.required_arg(&args_map, input_name, instance, instance_span)?;
                let input_ty = self.expr_type(input_expr)?;
                if input_ty != DataType::Bool {
                    return Err(self.type_mismatch(input_expr.span(), DataType::Bool, input_ty));
                }
                let cond = self.cond(input_expr, false)?;
                let (pv_expr, _) = self.required_arg(&args_map, "PV", instance, instance_span)?;
                let pv_ty = self.expr_type(pv_expr)?;
                if !numeric_kind(pv_ty) {
                    return Err(self.diag(
                        pv_expr.span(),
                        format!("PV precisa ser INT, encontrado {}.", type_name(pv_ty)),
                    ));
                }
                let pv_operand = self.lower_operand_as(pv_expr, DataType::Int)?;
                let optional_operand = match args_map.get(optional_name) {
                    Some((opt_expr, _)) => {
                        let opt_ty = self.expr_type(opt_expr)?;
                        if opt_ty != DataType::Bool {
                            return Err(self.type_mismatch(
                                opt_expr.span(),
                                DataType::Bool,
                                opt_ty,
                            ));
                        }
                        Some(self.lower_operand_as(opt_expr, DataType::Bool)?)
                    }
                    None => None,
                };
                let mut operands = vec![Operand::Ref(info.address), pv_operand];
                if let Some(optional) = optional_operand {
                    operands.push(optional);
                }
                let mut nodes = cond_nodes(&cond);
                nodes.push(IrNode::Block {
                    op: block_name.to_string(),
                    operands,
                    span: instance_span,
                });
                self.emit(nodes);
                Ok(())
            }
            VarKind::Edge(kind) => {
                let block_name = if kind == EdgeKind::Rising {
                    "R_TRIG"
                } else {
                    "F_TRIG"
                };
                self.check_args(
                    instance,
                    block_name,
                    &args_map,
                    &["CLK"],
                    &["CLK"],
                    instance_span,
                )?;
                let (clk_expr, _) = self.required_arg(&args_map, "CLK", instance, instance_span)?;
                let clk_ty = self.expr_type(clk_expr)?;
                if clk_ty != DataType::Bool {
                    return Err(self.type_mismatch(clk_expr.span(), DataType::Bool, clk_ty));
                }
                let clk_operand = self.lower_operand_as(clk_expr, DataType::Bool)?;
                let edge_op = if kind == EdgeKind::Rising { "P" } else { "N" };
                self.emit(vec![
                    IrNode::Block {
                        op: edge_op.to_string(),
                        operands: vec![clk_operand],
                        span: instance_span,
                    },
                    IrNode::Block {
                        op: "COIL".to_string(),
                        operands: vec![Operand::Ref(info.address)],
                        span: instance_span,
                    },
                ]);
                Ok(())
            }
            VarKind::Latch(kind) => {
                let (block_name, set_name, reset_name) = if kind == LatchKind::Sr {
                    ("SR", "S1", "R")
                } else {
                    ("RS", "S", "R1")
                };
                self.check_args(
                    instance,
                    block_name,
                    &args_map,
                    &[set_name, reset_name],
                    &[set_name, reset_name],
                    instance_span,
                )?;
                let (set_expr, _) =
                    self.required_arg(&args_map, set_name, instance, instance_span)?;
                let set_ty = self.expr_type(set_expr)?;
                if set_ty != DataType::Bool {
                    return Err(self.type_mismatch(set_expr.span(), DataType::Bool, set_ty));
                }
                let cond = self.cond(set_expr, false)?;
                let (reset_expr, _) =
                    self.required_arg(&args_map, reset_name, instance, instance_span)?;
                let reset_ty = self.expr_type(reset_expr)?;
                if reset_ty != DataType::Bool {
                    return Err(self.type_mismatch(reset_expr.span(), DataType::Bool, reset_ty));
                }
                let reset_operand = self.lower_operand_as(reset_expr, DataType::Bool)?;
                let mut nodes = cond_nodes(&cond);
                nodes.push(IrNode::Block {
                    op: block_name.to_string(),
                    operands: vec![Operand::Ref(info.address), reset_operand],
                    span: instance_span,
                });
                self.emit(nodes);
                Ok(())
            }
        }
    }

    fn lower_writable_operand(
        &self,
        expr: &Expr,
        expected: DataType,
        label: &str,
        target: &str,
    ) -> PResult<Operand> {
        let Expr::Ref(token, span) = expr else {
            return Err(self.diag(
                expr.span(),
                format!("{label} de '{target}' precisa ser uma variável ou endereço gravável."),
            ));
        };
        let (address, ty) = self.resolve_lvalue(token, *span)?;
        if ty != expected {
            return Err(self.type_mismatch(expr.span(), expected, ty));
        }
        Ok(Operand::Ref(address))
    }

    fn user_call_args(
        &mut self,
        interface: &PouInterface,
        is_function: bool,
        label: &str,
        target: &str,
        args: &[CallArg],
        span: Span,
    ) -> PResult<Vec<PouCallArg>> {
        let mut pins: Vec<(&CallArg, PouSection, DataType, String)> = Vec::new();
        let mut seen: BTreeMap<String, Span> = BTreeMap::new();
        for arg in args {
            let key = arg.name.to_ascii_uppercase();
            if seen.insert(key, arg.span).is_some() {
                return Err(self.diag(
                    arg.span,
                    format!(
                        "Argumento '{}' repetido na chamada de '{target}'.",
                        arg.name
                    ),
                ));
            }
            let pin = interface.get(&arg.name).or_else(|| {
                interface
                    .iter()
                    .find(|(_, var)| var.name.eq_ignore_ascii_case(&arg.name))
            });
            let Some((section, pin)) = pin else {
                let accepted = interface
                    .pins()
                    .map(|(_, var)| var.name.as_str())
                    .collect::<Vec<_>>();
                let list = if accepted.is_empty() {
                    "nenhum".to_string()
                } else {
                    accepted.join(", ")
                };
                return Err(self.diag(
                    arg.span,
                    format!(
                        "Argumento '{}' desconhecido em {label}; aceitos: {list}.",
                        arg.name
                    ),
                ));
            };
            let Some(ty) = pin.ty.data_type() else {
                return Err(self.diag(
                    arg.span,
                    format!(
                        "Pino '{}' do tipo {} não pode ser ligado em chamada ST.",
                        pin.name, pin.ty
                    ),
                ));
            };
            match (section, arg.kind) {
                (PouSection::Input, ArgKind::Input) => {}
                (PouSection::Output, ArgKind::Output) => {}
                (PouSection::InOut, ArgKind::Input) => {}
                (PouSection::Input, ArgKind::Output) => {
                    return Err(self.diag(
                        arg.span,
                        format!(
                            "'{}' é uma entrada de {label}; use ':=' na chamada de '{target}'.",
                            pin.name
                        ),
                    ));
                }
                (PouSection::Output, ArgKind::Input) => {
                    return Err(self.diag(
                        arg.span,
                        format!(
                            "'{}' é uma saída de {label}; use '=>' na chamada de '{target}'.",
                            pin.name
                        ),
                    ));
                }
                (PouSection::InOut, ArgKind::Output) => {
                    return Err(self.diag(
                        arg.span,
                        format!(
                            "'{}' é VAR_IN_OUT de {label}; use ':=' com uma variável gravável na chamada de '{target}'.",
                            pin.name
                        ),
                    ));
                }
                (section, _) => {
                    return Err(self.diag(
                        arg.span,
                        format!(
                            "'{}' não é um pino de chamada de {label} (é {}).",
                            pin.name,
                            section.as_str()
                        ),
                    ));
                }
            }
            pins.push((arg, section, ty, pin.name.clone()));
        }
        let mut seen_canonical: BTreeSet<String> = BTreeSet::new();
        for (_, _, _, name) in &pins {
            seen_canonical.insert(name.to_ascii_uppercase());
        }
        for (section, pin) in interface.pins() {
            let required = match section {
                PouSection::InOut => true,
                PouSection::Input => is_function && pin.initial.is_none(),
                _ => false,
            };
            if required && !seen_canonical.contains(&pin.name.to_ascii_uppercase()) {
                return Err(self.diag(
                    span,
                    format!(
                        "Falta o argumento obrigatório '{}' na chamada de '{target}'.",
                        pin.name
                    ),
                ));
            }
        }
        let mut lowered = Vec::with_capacity(pins.len());
        for (arg, section, ty, name) in pins {
            match section {
                PouSection::Input => {
                    let operand = self.lower_operand_as(&arg.value, ty)?;
                    lowered.push(PouCallArg {
                        name,
                        input: Some(operand),
                        output: None,
                    });
                }
                PouSection::Output => {
                    let operand = self.lower_writable_operand(
                        &arg.value,
                        ty,
                        &format!("Saída '{name}'"),
                        target,
                    )?;
                    lowered.push(PouCallArg {
                        name,
                        input: None,
                        output: Some(operand),
                    });
                }
                PouSection::InOut => {
                    let operand = self.lower_writable_operand(
                        &arg.value,
                        ty,
                        &format!("VAR_IN_OUT '{name}'"),
                        target,
                    )?;
                    lowered.push(PouCallArg {
                        name,
                        input: Some(operand),
                        output: Some(operand),
                    });
                }
                PouSection::Local | PouSection::Temp => {
                    return Err(self.diag(
                        arg.span,
                        format!("'{}' não é um pino de chamada de '{target}'.", arg.name),
                    ));
                }
            }
        }
        Ok(lowered)
    }

    fn emit_pou_blocks(&mut self, blocks: Vec<PouCallBlock>, span: Span) -> PResult<()> {
        if blocks.is_empty() {
            return Err(self.diag(span, "Chamada de POU não gerou nenhuma instrução."));
        }
        for block in blocks {
            self.emit(vec![IrNode::Block {
                op: block.op,
                operands: block.operands,
                span,
            }]);
        }
        Ok(())
    }

    fn compile_user_fb_call(
        &mut self,
        instance_name: &str,
        span: Span,
        index: usize,
        args: &[CallArg],
    ) -> PResult<()> {
        let Some(instance) = self.fb_instances.get(index).cloned() else {
            return Err(self.diag(span, "Instância de FB sem vínculo de DB."));
        };
        let label = format!("FB '{}' ('{}')", instance.type_name, instance_name);
        let call_args = self.user_call_args(
            &instance.interface,
            false,
            &label,
            instance_name,
            args,
            span,
        )?;
        let result = match self.host.as_mut() {
            Some(host) => host.call_fb_instance(&instance, call_args),
            None => Err(format!(
                "Não há host de POUs para chamar a instância '{instance_name}'."
            )),
        };
        let blocks = result.map_err(|msg| self.diag(span, msg))?;
        self.emit_pou_blocks(blocks, span)
    }

    fn compile_user_fc_call(&mut self, callee: &str, span: Span, args: &[CallArg]) -> PResult<()> {
        let Some(interface) = self
            .host
            .as_ref()
            .and_then(|host| host.pou(callee))
            .map(|pou| pou.interface.clone())
        else {
            return Err(self.diag(
                span,
                format!("Função '{callee}' não encontrada no projeto."),
            ));
        };
        let label = format!("FC '{callee}'");
        let call_args = self.user_call_args(&interface, true, &label, callee, args, span)?;
        let result = match self.host.as_mut() {
            Some(host) => host.call_function(callee, call_args),
            None => Err(format!(
                "Não há host de POUs para chamar a função '{callee}'."
            )),
        };
        let blocks = result.map_err(|msg| self.diag(span, msg))?;
        self.emit_pou_blocks(blocks, span)
    }

    fn resolve_labels(&self) -> PResult<Vec<usize>> {
        let mut positions = Vec::with_capacity(self.labels.len());
        for (id, slot) in self.labels.iter().enumerate() {
            let position = slot.ok_or_else(|| {
                self.diag(
                    Span::new(1, 1),
                    format!("Rótulo interno {id} não resolvido pelo compilador ST."),
                )
            })?;
            positions.push(position);
        }
        Ok(positions)
    }

    fn build_program(&self, labels: &[usize]) -> PResult<Program> {
        let registry = Registry::standard_with_arithmetic_faults();
        let mut networks = Vec::with_capacity(self.networks.len());
        for (source, nodes) in self.networks.iter().enumerate() {
            let converted = nodes
                .iter()
                .map(|node| convert_node(node, labels, &registry))
                .collect::<PResult<Vec<Node>>>()?;
            networks.push(Network {
                nodes: converted,
                source,
                powered: false,
                visited: false,
            });
        }
        Ok(Program {
            main_len: networks.len(),
            networks,
            routines: Vec::new(),
        })
    }
}

fn convert_node(node: &IrNode, labels: &[usize], registry: &Registry) -> PResult<Node> {
    match node {
        IrNode::Block { op, operands, span } => {
            let block = registry.create(op, operands).map_err(|error| Diagnostic {
                line: span.line,
                col: span.col,
                msg: format!("{op}: {error}"),
            })?;
            Ok(Node::new(Operation::Block(block)))
        }
        IrNode::Parallel(paths) => {
            let mut converted = Vec::with_capacity(paths.len());
            for path in paths {
                let mut nodes = Vec::with_capacity(path.len());
                for node in path {
                    nodes.push(convert_node(node, labels, registry)?);
                }
                converted.push(nodes);
            }
            Ok(Node::new(Operation::Parallel(converted)))
        }
        IrNode::Jump(label) => {
            let target = labels.get(*label).copied().ok_or_else(|| Diagnostic {
                line: 1,
                col: 1,
                msg: "Rótulo interno fora da lista de rótulos ST.".to_string(),
            })?;
            let block = registry
                .create("JMP", &[Operand::Target(target)])
                .map_err(|error| Diagnostic {
                    line: 1,
                    col: 1,
                    msg: format!("JMP: {error}"),
                })?;
            Ok(Node::new(Operation::Block(block)))
        }
    }
}

fn format_operand(operand: Operand) -> String {
    match operand {
        Operand::Literal(value) => format!("lit:{value:?}"),
        Operand::Ref(address) => format!("{:?}#{}", address.area, address.index),
        Operand::Target(target) => format!("pc:{target}"),
        Operand::Array(array) => format!(
            "arr:{:?}#{}({}..{})",
            array.base.area, array.base.index, array.low, array.high
        ),
    }
}

fn trace_node(node: &IrNode, labels: &[usize]) -> String {
    match node {
        IrNode::Block { op, operands, .. } => {
            let args = operands
                .iter()
                .map(|operand| format_operand(*operand))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{op}({args})")
        }
        IrNode::Parallel(paths) => {
            let branches = paths
                .iter()
                .map(|path| {
                    path.iter()
                        .map(|node| trace_node(node, labels))
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect::<Vec<_>>()
                .join(" | ");
            format!("{{{branches}}}")
        }
        IrNode::Jump(label) => {
            let target = labels.get(*label).copied().unwrap_or(usize::MAX);
            format!("JMP(pc:{target})")
        }
    }
}

fn trace_networks(networks: &[Vec<IrNode>], labels: &[usize]) -> String {
    networks
        .iter()
        .map(|nodes| {
            nodes
                .iter()
                .map(|node| trace_node(node, labels))
                .collect::<Vec<_>>()
                .join(" ; ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}
