//! Parsed Structured Text syntax tree with source positions.

/// 1-based source position, column counted in characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub line: u32,
    pub col: u32,
}

impl Span {
    pub const fn new(line: u32, col: u32) -> Self {
        Self { line, col }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Var,
    VarInput,
    VarOutput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeclType {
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
    RTrig,
    FTrig,
}

impl DeclType {
    pub fn name(self) -> &'static str {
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
            Self::RTrig => "R_TRIG",
            Self::FTrig => "F_TRIG",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Decl {
    pub section: Section,
    pub name: String,
    pub span: Span,
    pub at: Option<(String, Span)>,
    pub ty: DeclType,
}

#[derive(Debug, Clone)]
pub struct Ast {
    pub decls: Vec<Decl>,
    pub stmts: Vec<Stmt>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Pos,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Or,
    Xor,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
}

impl BinOp {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Or => "OR",
            Self::Xor => "XOR",
            Self::And => "AND",
            Self::Eq => "=",
            Self::Ne => "<>",
            Self::Lt => "<",
            Self::Le => "<=",
            Self::Gt => ">",
            Self::Ge => ">=",
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Div => "/",
            Self::Mod => "MOD",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LitKind {
    Int,
    DInt,
}

#[derive(Debug, Clone)]
pub enum Expr {
    Bool(bool, Span),
    Int {
        value: i64,
        explicit: Option<LitKind>,
        span: Span,
    },
    Real(f32, Span),
    Time(u64, Span),
    Ref(String, Span),
    Unary {
        op: UnOp,
        expr: Box<Expr>,
        span: Span,
    },
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        span: Span,
    },
}

impl Expr {
    pub fn span(&self) -> Span {
        match self {
            Self::Bool(_, span)
            | Self::Int { span, .. }
            | Self::Real(_, span)
            | Self::Time(_, span)
            | Self::Ref(_, span)
            | Self::Unary { span, .. }
            | Self::Binary { span, .. } => *span,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaseRange {
    pub low: i64,
    pub high: i64,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct CaseBranch {
    pub labels: Vec<CaseRange>,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone)]
pub enum Stmt {
    Assign {
        target: String,
        target_span: Span,
        value: Expr,
        span: Span,
    },
    If {
        branches: Vec<(Expr, Span, Vec<Stmt>)>,
        else_body: Option<Vec<Stmt>>,
    },
    Case {
        selector: Expr,
        selector_span: Span,
        branches: Vec<CaseBranch>,
        else_body: Option<Vec<Stmt>>,
    },
    Call {
        instance: String,
        instance_span: Span,
        args: Vec<(String, Span, Expr)>,
    },
}
