//! Program complexity and style metrics for lesson stars.
use crate::arrays::Symbols;
use crate::compile::resolve_with_symbols;
use crate::udts::UdtDefs;
use crate::{Diagram, Element, Error, Tags, compile, compile_with_udts};
use clp_core::Address;
use clp_profiles::Profile;
use std::collections::BTreeMap;

/// Source-level metrics of a Ladder program. Counting is independent of
/// profile syntax except for resolving duplicate coil addresses through tags.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProgramMetrics {
    /// All rungs, including empty or comment-only rungs.
    pub rungs: usize,
    /// Rungs with at least one Ladder element.
    pub code_rungs: usize,
    /// Every Ladder element (contacts, coils and blocks), including parallel branches.
    pub instructions: usize,
    /// Contact elements: NO, NC, P and N.
    pub contacts: usize,
    /// Coil-type elements: COIL, NOT_COIL, SET and RESET.
    pub coils: usize,
    /// All other instructions (timers, counters, math, latches, flow, PID...).
    pub blocks: usize,
    /// Number of parallel branch groups.
    pub parallel_branches: usize,
    /// Deepest nesting of parallel branches; zero when there are none.
    pub max_branch_depth: usize,
    /// Extra COIL/NOT_COIL occurrences beyond the first for the same address,
    /// matching the compiler duplicate-coil warnings.
    pub duplicate_coils: usize,
}

impl ProgramMetrics {
    pub fn has_duplicate_coils(&self) -> bool {
        self.duplicate_coils > 0
    }
}

/// Validates and compiles the diagram to measure it, returning an error for
/// the same invalid programs that compilation rejects.
pub fn program_metrics(
    diagram: &Diagram,
    profile: &Profile,
    tags: &Tags,
) -> Result<ProgramMetrics, Error> {
    Ok(compile(diagram, profile, tags)?.metrics)
}

/// Program metrics for a project that declares UDT types.
pub fn program_metrics_with_udts(
    diagram: &Diagram,
    profile: &Profile,
    tags: &Tags,
    udts: &UdtDefs,
) -> Result<ProgramMetrics, Error> {
    Ok(compile_with_udts(diagram, profile, tags, udts)?.metrics)
}

pub(crate) fn compute(
    diagram: &Diagram,
    profile: &Profile,
    tags: &Tags,
    symbols: &Symbols,
) -> ProgramMetrics {
    let mut metrics = ProgramMetrics {
        rungs: diagram.rungs.len(),
        ..ProgramMetrics::default()
    };
    let mut coils = BTreeMap::new();
    for rung in &diagram.rungs {
        if !rung.elements.is_empty() {
            metrics.code_rungs += 1;
        }
        walk(
            &rung.elements,
            0,
            &mut metrics,
            &mut coils,
            profile,
            tags,
            symbols,
        );
    }
    metrics.duplicate_coils = coils.values().map(|count| count.saturating_sub(1)).sum();
    metrics
}

fn walk(
    elements: &[Element],
    depth: usize,
    metrics: &mut ProgramMetrics,
    coils: &mut BTreeMap<Address, usize>,
    profile: &Profile,
    tags: &Tags,
    symbols: &Symbols,
) {
    for element in elements {
        match element {
            Element::Parallel(paths) => {
                metrics.parallel_branches += 1;
                metrics.max_branch_depth = metrics.max_branch_depth.max(depth + 1);
                for path in paths {
                    walk(path, depth + 1, metrics, coils, profile, tags, symbols);
                }
            }
            Element::Block { op, args } => {
                metrics.instructions += 1;
                if matches!(op.as_str(), "NO" | "NC" | "P" | "N") {
                    metrics.contacts += 1;
                } else if matches!(op.as_str(), "COIL" | "NOT_COIL" | "SET" | "RESET") {
                    metrics.coils += 1;
                } else {
                    metrics.blocks += 1;
                }
                if matches!(op.as_str(), "COIL" | "NOT_COIL")
                    && let Some(token) = args.first()
                    && let Ok(address) = resolve_with_symbols(
                        profile,
                        tags,
                        symbols,
                        token,
                        &|_| -> Result<clp_core::Value, clp_core::Error> {
                            Err(clp_core::Error::Invalid("Índice variável".into()))
                        },
                    )
                {
                    *coils.entry(address).or_insert(0) += 1;
                }
            }
        }
    }
}
