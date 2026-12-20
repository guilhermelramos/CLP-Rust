//! Structured Text (Texto Estruturado, IEC 61131-3) for the clpsim PLC engine.
//!
//! The compiler parses the subset used by the simulator and lowers it to the
//! same [`clp_core::Program`] and instruction set that the Ladder compiler
//! (`clp-ladder`) produces. There is no second virtual machine: every ST
//! statement becomes ordinary `clp_core::Node`s (`NO`/`NC` contacts, coils,
//! arithmetic, timers, counters, `CONV`, `JMP`...).
//!
//! # Language subset
//!
//! - Declarations in `VAR`, `VAR_INPUT`, `VAR_OUTPUT`, `VAR_IN_OUT` and
//!   `VAR_TEMP` blocks with `BOOL`, `INT`, `DINT`, `REAL`, `TIME` scalars and
//!   `TON`, `TOF`, `TP`, `CTU`, `CTD`, `CTUD`, `R_TRIG`, `F_TRIG`, `SR` and
//!   `RS` instances. A
//!   declaration may list several names (`A, B : INT;`) and accepts an
//!   optional constant initial value after `:=` (`Count : INT := 5;`,
//!   `Start : BOOL := TRUE;`, `Delay : TIME := T#250ms;`); `AT <endereço>` is
//!   optional and applies to a single name:
//!   without it, the project `tags` map binds the name to an address; without
//!   a matching tag the compiler allocates the first free address in the
//!   bank for the type/direction, deterministically in declaration order.
//! - Assignments `x := expr;`, `IF/ELSIF/ELSE ... END_IF;`,
//!   `CASE ... OF ... ELSE ... END_CASE;`, calls `TON_1(IN := x, PT := T#5s);`
//!   and output fields `TON_1.Q`, `T1.ET`, `T1.PT`, `T1.IN`, `T1.TT`,
//!   `C0.CV`, `C0.QD`, `C0.QU`, `R_TRIG_1.Q`, `SR_1.Q1`, `RS_1.Q1`.
//! - `AND`, `OR`, `XOR`, `NOT` (logical on `BOOL`, bitwise on `INT`/`DINT`),
//!   comparisons `=`, `<>`, `<`, `<=`, `>`, `>=` (`==` and `!=` accepted too),
//!   arithmetic `+ - * / MOD` with the usual precedence, parentheses, untyped
//!   numeric literals that adapt to the context, typed literals
//!   `INT#`, `DINT#`, `REAL#`, `BOOL#`, `TIME#`/`T#` (`T#5s`, `T#250ms`), and
//!   standard function calls in expressions: `MIN`/`MAX` (2 to 8 numeric
//!   values), `LIMIT(low, value, high)`, `SEL(gate, if_false, if_true)` and
//!   `MUX(selector, value0, ...)` (2 to 8 values of one kind, BOOL or numeric).
//! - Operands can be declared variables, project tags (`tags` map, including
//!   `Tag` fields handled by `clp-ladder`), direct addresses accepted by the
//!   active profile (`%IX0.0`, `I0.0`, `I:0/0`, `X0`, `T0.Q`...) and the SLC
//!   timer bits `T4:0/EN`, `T4:0/TT`, `T4:0/DN`.
//!
//! # Standalone expressions
//!
//! [`parse_expression`] parses a single expression from the same grammar and
//! [`ParsedExpression::eval`] evaluates it read-only, resolving references
//! (`MW0`, `Array[Idx]`, `Motor1.Run`, `U1.T1.ET`) through a callback. It
//! serves the observation panel and other read-only consumers without a
//! second expression parser. Semantics match compiled ST: numeric promotion,
//! bitwise `INT`/`DINT`, `TIME` only in comparisons, eager evaluation, errors
//! for type mismatch, division/MOD by zero and overflow, plus the standard
//! functions `MIN`/`MAX`/`LIMIT`/`SEL`/`MUX`.
//!
//! # Lowering notes
//!
//! - A `BOOL` assignment becomes a series-parallel contact network followed
//!   by a `COIL`; for example `Motor := (Start OR Motor) AND NOT Stop;`
//!   produces the same network as the comparable Ladder rung.
//! - Numeric expressions use temporaries drawn from the top of the active
//!   profile's own banks (never colliding with tags or direct addresses in
//!   the program); `BOOL` conditions use contacts and comparator blocks.
//! - `IF` and `CASE` use `JMP` instructions to skip bodies that must not
//!   execute, so a function block call inside a false branch is not executed.
//! - `TON`/`TOF`/`TP` lower to the core `TON`/`TOF`/`TP` instructions with the
//!   `IN` condition as network continuity; `CTU`/`CTD` lower to `CTU`/`CTD`,
//!   `CTUD(CU, CD, PV, R, LD)` lowers to the core `CTUD` with `CU` as network
//!   continuity and optional `R`/`LD` defaulting to FALSE, and `SR`/`RS`
//!   lower to the core `SR`/`RS` latches (powered by the set input, with the
//!   reset input as operand);
//!   `R_TRIG`/`F_TRIG` become a `P`/`N` edge contact that writes the instance
//!   `Q` storage bit.
//! - Arithmetic errors abort the scan with a clear
//!   [`clp_core::Error::Arithmetic`] message: division or modulo by zero and
//!   overflow saturating INT/DINT or producing a non-finite REAL put the PLC
//!   in Fault, also setting `$DIV0`/`$OVERFLOW`. Ladder keeps its flag-only
//!   behavior. See `DECISIONS.md`.
//!
//! # Errors
//!
//! Syntax and compile errors are returned as a list of [`Diagnostic`] values
//! with 1-based `line` and `col` (column counted in characters, so it matches
//! the egui editor cursor). Messages are in Portuguese in the same tone as
//! the Ladder diagnostics.
//!
//! ```
//! use clp_ladder::Tags;
//! use clp_profiles::Profile;
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let profile = Profile::builtin("siemens")?;
//! let mut tags = Tags::new();
//! tags.insert("Start".into(), "I0.0".into());
//! tags.insert("Stop".into(), "I0.1".into());
//! tags.insert("Motor".into(), "Q0.0".into());
//!
//! let source = r#"
//! VAR
//!   Timer : TON;
//!   TimerDone : BOOL;
//! END_VAR
//! Motor := (Start OR Motor) AND NOT Stop;
//! Timer(IN := Motor, PT := T#5s);
//! TimerDone := Timer.Q;
//! "#;
//! let compiled = clp_st::compile(source, &profile, &tags).map_err(|d| d[0].to_string())?;
//! assert_eq!(compiled.bindings["TimerDone"].index, 0);
//! # Ok(())
//! # }
//! ```

mod ast;
mod compiler;
mod expression;
pub mod lexer;
mod parser;

use clp_core::{Address, Program};
use clp_ladder::UdtDefs;
use clp_ladder::pou::{PouBindings, PouCallHost, PouInterface};
use clp_profiles::Profile;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

pub use expression::{ParsedExpression, parse_expression};
pub use lexer::{Token, TokenKind, tokenize};
/// Project tags: name to profile-syntax address, same map used by Ladder.
pub type Tags = clp_ladder::Tags;

/// One compiler diagnostic pointing at a character position.
///
/// `line` and `col` are 1-based; `col` counts characters (Unicode scalar
/// values), not bytes. Errors are returned in `Err`; warnings, when present,
/// use the same type in [`Compiled::warnings`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub line: u32,
    pub col: u32,
    pub msg: String,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Linha {}, coluna {}: {}", self.line, self.col, self.msg)
    }
}

impl std::error::Error for Diagnostic {}

/// Output of a successful Structured Text compilation.
pub struct Compiled {
    /// Executable program in the same IR used by Ladder.
    pub program: Program,
    /// Address bound to each declared scalar or function block instance.
    pub bindings: BTreeMap<String, Address>,
    /// Every address reserved or used by the compiled program, including tags,
    /// direct addresses and temporaries; useful for monitoring and to avoid
    /// collisions with another program sharing the same PLC memory.
    pub addresses: std::collections::BTreeSet<Address>,
    /// Initial values declared with `:=` in the Main source, keyed by bound
    /// address. The scenario simulator applies them on startup and warm starts;
    /// POU body interfaces carry their initials in their DB/prologue instead.
    pub initials: BTreeMap<Address, clp_core::Value>,
    /// Non-blocking warnings (same diagnostic shape as errors).
    pub warnings: Vec<Diagnostic>,
    ir: String,
}

impl Compiled {
    /// Canonical line-per-network listing of the generated IR (operation,
    /// operands and targets), stable across profiles for the same logic.
    /// Intended for documentation and equivalence tests.
    pub fn ir_signature(&self) -> &str {
        &self.ir
    }
}

/// Compile Structured Text against a profile and a project tag map.
///
/// Returns [`Compiled`] with the `clp_core::Program` to hand to
/// `clp_core::Plc::new`, or a list of [`Diagnostic`] errors (never empty on
/// failure).
pub fn compile(src: &str, profile: &Profile, tags: &Tags) -> Result<Compiled, Vec<Diagnostic>> {
    compile_with_udts(src, profile, tags, &UdtDefs::new())
}

/// Compile Structured Text with project UDT definitions, like
/// `clp_ladder::compile_with_udts`.
pub fn compile_with_udts(
    src: &str,
    profile: &Profile,
    tags: &Tags,
    udts: &UdtDefs,
) -> Result<Compiled, Vec<Diagnostic>> {
    compile_with_reservations(src, profile, tags, udts, &std::collections::BTreeSet::new())
}

/// Compile Structured Text while keeping `reserved` addresses free from
/// automatic allocation (variables, function block instances and temporaries).
/// Use this when the ST program shares the PLC memory with a Ladder program or
/// other code that already occupies those addresses.
pub fn compile_with_reservations(
    src: &str,
    profile: &Profile,
    tags: &Tags,
    udts: &UdtDefs,
    reserved: &std::collections::BTreeSet<Address>,
) -> Result<Compiled, Vec<Diagnostic>> {
    let ast = parse_source(src)?;
    compiler::compile(&ast, profile, tags, udts, reserved)
}

fn parse_source(src: &str) -> Result<ast::Ast, Vec<Diagnostic>> {
    let tokens = match lexer::lex(src) {
        Ok(tokens) => tokens,
        Err(error) => return Err(vec![error]),
    };
    match parser::parse(src, &tokens) {
        Ok(ast) => Ok(ast),
        Err(error) => Err(vec![error]),
    }
}

/// Compile a standalone Main Structured Text program with user POUs resolved
/// through `host`.
///
/// Declarations accept `VAR`, `VAR_INPUT`, `VAR_OUTPUT`, `VAR_IN_OUT` and
/// `VAR_TEMP`, comma-separated names and constant initial values (`:=`, also
/// exposed in [`Compiled::initials`]); a local declared with a user FB type
/// (`Inst : MyFB;`) is registered through [`PouCallHost::declare_fb_instance`].
/// Calls to user FB instances and user functions are lowered through the host
/// into the same IR.
pub fn compile_with_host(
    src: &str,
    profile: &Profile,
    tags: &Tags,
    udts: &UdtDefs,
    reserved: &BTreeSet<Address>,
    host: &mut dyn PouCallHost,
) -> Result<Compiled, Vec<Diagnostic>> {
    let ast = parse_source(src)?;
    compiler::compile_with_host(&ast, profile, tags, udts, reserved, host)
}

/// Compile the Structured Text body of a project POU.
///
/// The body contains statements only; interface variables come from
/// `interface` and their PLC addresses and FB instance DBs come from
/// `bindings`. Calls to user FBs and FCs are lowered through `host`.
/// Interface-level problems (duplicate names and invalid or unsupported
/// initial values) are diagnosed before looking up `bindings`.
#[allow(clippy::too_many_arguments)]
pub fn compile_pou_body_with_host(
    source: &str,
    interface: &PouInterface,
    bindings: &PouBindings,
    profile: &Profile,
    tags: &Tags,
    udts: &UdtDefs,
    reserved: &BTreeSet<Address>,
    host: &mut dyn PouCallHost,
) -> Result<Compiled, Vec<Diagnostic>> {
    let ast = parse_source(source)?;
    compiler::compile_pou_body(
        &ast, interface, bindings, profile, tags, udts, reserved, host,
    )
}
