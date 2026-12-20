//! Editor-facing diagnostics for user POUs and Structured Text buffers.
//!
//! [`Project::diagnose_pous_and_st`] is the single place that turns project
//! POUs and ST sources into a flat list of [`PouDiagnostic`] values tagged with
//! their origin (`Main` or `Pou(name)`), severity and 1-based line/column. The
//! GUI editor and the future POU/interface editor consume the same contract:
//! `PouInterface::diagnose` reports field issues per section and
//! [`Project::diagnose_pous`] reports POU/interface issues without touching
//! bodies, while this module also compiles every ST body and every POU body
//! through the real [`PouCompiler`] so user FB/FC calls keep working.

use crate::Project;
use clp_ladder::pou::{
    PouBody, PouDiagnostic, PouOrigin, diagnose_pous as diagnose_interface_list,
};
use clp_ladder::{Diagram, PouCompiler, Severity};

impl Project {
    /// Every problem in `Project.pous` (invalid/reserved/duplicate POU names,
    /// `PROGRAM` in `pous`, interface names/types/initials and named FB type
    /// references) without compiling any body, tagged with origin
    /// `Pou(name)`. Returns an empty list when the POU list is valid.
    pub fn diagnose_pous(&self) -> Vec<PouDiagnostic> {
        diagnose_interface_list(&self.pous, &self.profile)
    }

    /// All diagnostics for the project's POU sources:
    ///
    /// - [`Self::diagnose_pous`] (interface and POU validation), then
    /// - Main ST (`Project.st`) syntax/type/call/binding errors, origin `Main`;
    /// - every POU body (`PouBody::St` with line/column, `PouBody::Ladder` with
    ///   the rung as line), origin `Pou(name)`, including uncalled POUs.
    ///   Identical diagnostics (same origin, severity, position and message)
    ///   are deduplicated, so an FC called only from another POU appears once.
    ///
    /// Calls to user FBs and FCs are compiled through the same
    /// [`PouCompiler`] and `PouCallHost` as simulation, so valid user calls do
    /// not report errors. Every reachable body is attempted instead of
    /// stopping at the first failure. When the POU interfaces themselves are
    /// invalid, only those interface/POU diagnostics are returned (body
    /// compilation needs valid interfaces).
    pub fn diagnose_pous_and_st(&self) -> Vec<PouDiagnostic> {
        let mut out = self.diagnose_pous();
        if out
            .iter()
            .any(|diagnostic| diagnostic.severity == Severity::Error)
        {
            return out;
        }
        let mut compiler = match PouCompiler::new(&self.profile, &self.tags, &self.udts, &self.pous)
        {
            Ok(compiler) => compiler,
            Err(error) => {
                out.push(PouDiagnostic::error(
                    PouOrigin::Main,
                    1,
                    1,
                    error.to_string(),
                ));
                return out;
            }
        };
        // Ladder errors in Main belong to the Ladder tab. If Main cannot be
        // compiled, diagnose ST/POUs against an empty Ladder program so their
        // diagnostics are not hidden while the user fixes the Ladder.
        if compiler.compile_main_ladder(&self.program).is_err() {
            let mut fresh =
                match PouCompiler::new(&self.profile, &self.tags, &self.udts, &self.pous) {
                    Ok(compiler) => compiler,
                    Err(error) => {
                        out.push(PouDiagnostic::error(
                            PouOrigin::Main,
                            1,
                            1,
                            error.to_string(),
                        ));
                        return out;
                    }
                };
            if let Err(error) = fresh.compile_main_ladder(&Diagram::default()) {
                out.push(PouDiagnostic::error(
                    PouOrigin::Main,
                    1,
                    1,
                    error.to_string(),
                ));
                return out;
            }
            compiler = fresh;
        }
        if let Some(source) = self
            .st
            .as_deref()
            .filter(|source| !source.trim().is_empty())
        {
            let reserved = compiler.reserved_addresses();
            match clp_st::compile_with_host(
                source,
                &self.profile,
                &self.tags,
                &self.udts,
                &reserved,
                &mut compiler,
            ) {
                Ok(compiled) => {
                    for warning in &compiled.warnings {
                        out.push(warning_diagnostic(PouOrigin::Main, warning));
                    }
                    if let Err(error) = compiler.append_st_main(
                        compiled.program,
                        compiled.addresses,
                        compiled.bindings,
                        compiled.warnings.iter().map(ToString::to_string).collect(),
                    ) {
                        out.push(PouDiagnostic::error(
                            PouOrigin::Main,
                            1,
                            1,
                            error.to_string(),
                        ));
                    }
                }
                Err(errors) => {
                    for error in &errors {
                        out.push(PouDiagnostic::error(
                            PouOrigin::Main,
                            error.line,
                            error.col,
                            error.msg.clone(),
                        ));
                    }
                }
            }
        }
        if let Err(error) = compiler.enqueue_pou_checks() {
            out.push(PouDiagnostic::error(
                PouOrigin::Main,
                1,
                1,
                error.to_string(),
            ));
        }
        while let Some(job) = compiler.next_job() {
            let origin = PouOrigin::Pou(job.pou_name.clone());
            match &job.body {
                PouBody::Ladder(_) => {
                    if let Err(error) = compiler.compile_ladder_job(&job) {
                        out.push(ladder_error(error, origin));
                    }
                }
                PouBody::St(source) => {
                    let reserved = compiler.reserved_addresses();
                    let compiled = compiler.with_body_scope(&job, |host| {
                        clp_st::compile_pou_body_with_host(
                            source,
                            &job.interface,
                            &job.bindings,
                            &self.profile,
                            &self.tags,
                            &self.udts,
                            &reserved,
                            host,
                        )
                    });
                    match compiled {
                        Ok(compiled) => {
                            for warning in &compiled.warnings {
                                out.push(warning_diagnostic(origin.clone(), warning));
                            }
                            if let Err(error) = compiler.add_st_job(
                                &job,
                                compiled.program,
                                compiled.addresses,
                                compiled.warnings.iter().map(ToString::to_string).collect(),
                            ) {
                                out.push(PouDiagnostic::error(origin, 1, 1, error.to_string()));
                            }
                        }
                        Err(errors) => {
                            for error in &errors {
                                out.push(PouDiagnostic::error(
                                    origin.clone(),
                                    error.line,
                                    error.col,
                                    error.msg.clone(),
                                ));
                            }
                        }
                    }
                }
            }
        }
        deduplicate(out)
    }
}

/// Drops repeated diagnostics with the same origin, severity, position and
/// message. A function called only from another POU is checked once through
/// the synthetic job queued by `enqueue_pou_checks` and again through the real
/// call-site job created while compiling the caller, so both compilations
/// report the same body error; editors should list it once.
fn deduplicate(diagnostics: Vec<PouDiagnostic>) -> Vec<PouDiagnostic> {
    let mut unique: Vec<PouDiagnostic> = Vec::with_capacity(diagnostics.len());
    for diagnostic in diagnostics {
        if !unique.contains(&diagnostic) {
            unique.push(diagnostic);
        }
    }
    unique
}

fn warning_diagnostic(origin: PouOrigin, warning: &clp_st::Diagnostic) -> PouDiagnostic {
    PouDiagnostic {
        severity: Severity::Warning,
        origin,
        line: warning.line,
        col: warning.col,
        end_line: None,
        end_col: None,
        msg: warning.msg.clone(),
    }
}

fn ladder_error(error: clp_ladder::Error, origin: PouOrigin) -> PouDiagnostic {
    match error {
        clp_ladder::Error::Compile { rung, reason } => {
            PouDiagnostic::error(origin, rung.max(1) as u32, 1, reason)
        }
        other => PouDiagnostic::error(origin, 1, 1, other.to_string()),
    }
}
