//! Lossless editable Ladder model and compiler.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub type Tags = BTreeMap<String, String>;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Diagram {
    pub rungs: Vec<Rung>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Rung {
    pub elements: Vec<Element>,
    pub comment: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum Element {
    Block { op: String, args: Vec<String> },
    Parallel(Vec<Vec<Element>>),
}

mod arrays;
mod compile;
mod control;
mod diagnostics;
mod metrics;
mod mnemonics;
mod plcopen;
pub mod pou;
mod pou_compile;
pub use metrics::{ProgramMetrics, program_metrics, program_metrics_with_udts};
pub use plcopen::export_xml;
pub use pou_compile::{LinkedProgram, PouCompiler};
mod rename;
pub use rename::{rename_operand, rename_pou_tag, rename_tag};
mod text;
mod udts;
pub mod unique;
mod xref;
pub use arrays::{ArrayDecl, Symbols, arrays, symbols};
pub use compile::*;
pub use control::InternalInstances;
pub use diagnostics::{Diagnostic, Severity, diagnose, diagnose_with_udts};
pub use mnemonics::{canonical_op, op_mnemonic};
pub use udts::{UdtDecl, UdtDef, UdtDefs, validate_udts};
pub use xref::{Access, CrossReference, Reference, instance};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Linha {line}: {reason}")]
    Syntax { line: usize, reason: String },
    #[error("Rede {rung}: {reason}")]
    Compile { rung: usize, reason: String },
    #[error("Tag inválida: {0}")]
    Tag(String),
    #[error("PLCopen XML: {0}")]
    Export(String),
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Profile(#[from] clp_profiles::Error),
    #[error(transparent)]
    Core(#[from] clp_core::Error),
}

impl Element {
    pub fn block(op: impl Into<String>, args: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self::Block {
            op: op.into(),
            args: args.into_iter().map(Into::into).collect(),
        }
    }
}
