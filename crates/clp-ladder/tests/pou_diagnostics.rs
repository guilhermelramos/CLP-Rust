//! Field-level and project-level POU diagnostics without compiling bodies.

use clp_ladder::Severity;
use clp_ladder::pou::{
    InterfaceDiagnostic, Pou, PouBody, PouDiagnostic, PouInterface, PouKind, PouOrigin, PouSection,
    PouType, PouVar, diagnose_pous,
};
use clp_profiles::Profile;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn origin(name: &str) -> PouOrigin {
    PouOrigin::Pou(name.into())
}

#[test]
fn interface_diagnose_collects_every_field_issue_by_section() -> Result {
    let profile = Profile::builtin("siemens")?;
    let interface = PouInterface {
        inputs: vec![
            PouVar::new("In", PouType::Bool),
            PouVar::new("Timer", PouType::Ton),
            PouVar::new("Inst", PouType::Named("Motor".into())),
            PouVar::new("TON", PouType::Bool),
        ],
        outputs: vec![PouVar::new("In", PouType::Int)],
        inouts: vec![PouVar::new("Io", PouType::Int)],
        locals: vec![
            PouVar::new("Count", PouType::Int).with_initial("abc"),
            PouVar::new("Elapsed", PouType::Ton).with_initial("1"),
        ],
        temps: vec![PouVar::new("Scratch", PouType::Int).with_initial("3")],
    };
    let issues = interface.diagnose(PouKind::FunctionBlock, &profile);
    let find = |section: PouSection, var: &str, needle: &str| {
        issues.iter().any(|issue| {
            issue.severity == Severity::Error
                && issue.section == section
                && issue.var == var
                && issue.msg.contains(needle)
        })
    };
    assert!(
        find(PouSection::Input, "Timer", "precisa ser escalar"),
        "{issues:?}"
    );
    assert!(
        find(
            PouSection::Input,
            "Inst",
            "só pode ser declarada em VAR de um FB"
        ),
        "{issues:?}"
    );
    assert!(
        find(PouSection::Input, "TON", "Nome de variável reservado"),
        "{issues:?}"
    );
    assert!(
        find(
            PouSection::Output,
            "In",
            "Variável duplicada na interface: 'In' (já declarada em VAR_INPUT)"
        ),
        "{issues:?}"
    );
    assert!(
        find(PouSection::Local, "Count", "Valor inicial 'abc' inválido"),
        "{issues:?}"
    );
    assert!(
        find(PouSection::Local, "Elapsed", "não aceita valor inicial"),
        "{issues:?}"
    );
    assert!(
        issues
            .iter()
            .all(|issue: &InterfaceDiagnostic| issue.severity == Severity::Error),
        "{issues:?}"
    );
    assert!(!find(PouSection::InOut, "Io", ""), "{issues:?}");
    assert!(!find(PouSection::Temp, "Scratch", ""), "{issues:?}");

    let function_issues = interface.diagnose(PouKind::Function, &profile);
    assert!(
        function_issues.iter().any(|issue| {
            issue.section == PouSection::Input
                && issue.var == "Timer"
                && issue.msg.contains("de função precisa ser escalar")
        }),
        "{function_issues:?}"
    );
    Ok(())
}

#[test]
fn valid_interface_with_initial_and_comment_has_no_diagnostics() -> Result {
    let profile = Profile::builtin("siemens")?;
    let interface = PouInterface {
        inputs: vec![
            PouVar::new("Start", PouType::Bool)
                .with_initial("FALSE")
                .with_comment("partida"),
        ],
        outputs: vec![PouVar::new("Done", PouType::Bool)],
        inouts: vec![PouVar::new("Shared", PouType::Int)],
        locals: vec![
            PouVar::new("Timer", PouType::Ton),
            PouVar::new("Count", PouType::Int).with_initial("5"),
        ],
        temps: vec![PouVar::new("Scratch", PouType::Time).with_initial("T#10ms")],
    };
    let fb = Pou::function_block("Motor", interface.clone(), PouBody::St(String::new()));
    assert!(
        interface
            .diagnose(PouKind::FunctionBlock, &profile)
            .is_empty()
    );
    assert!(fb.diagnose(std::slice::from_ref(&fb), &profile).is_empty());
    fb.validate(&profile)
        .map_err(|error| -> Box<dyn Error> { error.into() })?;
    Ok(())
}

#[test]
fn diagnose_pous_reports_all_pou_and_type_problems_with_origin() -> Result {
    let profile = Profile::builtin("siemens")?;
    let valid_fb =
        Pou::function_block("Motor", PouInterface::default(), PouBody::St(String::new()));
    let bad_name = Pou::function_block("1Bad", PouInterface::default(), PouBody::St(String::new()));
    let program = Pou::program("Main", PouBody::St(String::new()));
    let dup_a = Pou::function("Sum", PouInterface::default(), PouBody::St(String::new()));
    let dup_b = Pou::function("Sum", PouInterface::default(), PouBody::St(String::new()));
    let holder = Pou::function_block(
        "Holder",
        PouInterface {
            locals: vec![PouVar::new("Inst", PouType::Named("Ghost".into()))],
            ..PouInterface::default()
        },
        PouBody::St(String::new()),
    );
    let wrong_kind = Pou::function_block(
        "Wrong",
        PouInterface {
            locals: vec![PouVar::new("Call", PouType::Named("Sum".into()))],
            ..PouInterface::default()
        },
        PouBody::St(String::new()),
    );
    let bad_initial = Pou::function(
        "Scale",
        PouInterface {
            inputs: vec![PouVar::new("In", PouType::Int).with_initial("40000")],
            ..PouInterface::default()
        },
        PouBody::St(String::new()),
    );
    let pous = vec![
        valid_fb,
        bad_name,
        program,
        dup_a,
        dup_b,
        holder,
        wrong_kind,
        bad_initial,
    ];
    let diagnostics: Vec<PouDiagnostic> = diagnose_pous(&pous, &profile);
    let has = |origin: &PouOrigin, needle: &str| {
        diagnostics.iter().any(|diagnostic| {
            diagnostic.severity == Severity::Error
                && &diagnostic.origin == origin
                && diagnostic.msg.contains(needle)
        })
    };
    assert!(!diagnostics.iter().any(|d| d.origin == origin("Motor")));
    assert!(
        has(&origin("1Bad"), "Nome de POU inválido"),
        "{diagnostics:?}"
    );
    assert!(has(&origin("Main"), "é um PROGRAM"), "{diagnostics:?}");
    assert!(has(&origin("Main"), "program/st"), "{diagnostics:?}");
    assert!(
        diagnostics
            .iter()
            .filter(|d| d.origin == origin("Sum") && d.msg.contains("POU duplicado"))
            .count()
            >= 1,
        "{diagnostics:?}"
    );
    assert!(
        has(&origin("Holder"), "tipo de FB desconhecido 'Ghost'"),
        "{diagnostics:?}"
    );
    assert!(
        has(
            &origin("Wrong"),
            "'Sum' não é um bloco de função (FB) para a instância 'Call'"
        ),
        "{diagnostics:?}"
    );
    assert!(
        has(&origin("Scale"), "Valor inicial '40000' inválido"),
        "{diagnostics:?}"
    );
    assert!(
        diagnostics
            .iter()
            .all(|d| d.line == 1 && d.col == 1 && d.end_line.is_none() && d.end_col.is_none())
    );
    Ok(())
}
