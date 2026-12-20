//! POU/ST diagnostics with origin and Main ST declaration initials.

use clp_core::{Address, Area, Mode, ProcessImage, Value};
use clp_ladder::{Diagram, Severity};
use clp_scenario::{Pou, PouBody, PouInterface, PouOrigin, PouType, PouVar, Project, Simulation};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn fb_interface() -> PouInterface {
    PouInterface {
        inputs: vec![PouVar::new("Start", PouType::Bool)],
        outputs: vec![PouVar::new("Out", PouType::Bool)],
        inouts: Vec::new(),
        locals: vec![PouVar::new("Count", PouType::Int).with_initial("5")],
        temps: vec![PouVar::new("Scratch", PouType::Int).with_initial("2")],
    }
}

fn fc_soma() -> Pou {
    Pou::function(
        "Soma",
        PouInterface {
            inputs: vec![
                PouVar::new("A", PouType::Int),
                PouVar::new("B", PouType::Int),
            ],
            outputs: vec![PouVar::new("Y", PouType::Int)],
            inouts: Vec::new(),
            locals: Vec::new(),
            temps: Vec::new(),
        },
        PouBody::St("Y := A + B;".into()),
    )
}

fn project_with_pous() -> Result<Project> {
    let mut project = Project::free("Diagnósticos POU", "siemens")?;
    project.program = Diagram::default();
    project.st = Some(
        "\
        VAR Inst : Motor; END_VAR
        Inst(Start := I0.0, OUT => Q0.0);
        Soma(A := 1, B := 2, Y => MW0);
        "
        .into(),
    );
    let motor = Pou::function_block(
        "Motor",
        fb_interface(),
        PouBody::St("IF Start THEN Count := Count + Scratch; END_IF;\nOut := Count >= 7;".into()),
    );
    project.pous = vec![motor, fc_soma()];
    Ok(project)
}

#[test]
fn main_st_declaration_initials_apply_on_start_and_warm_start() -> Result {
    let mut project = Project::free("ST iniciais", "siemens")?;
    project.program = Diagram::default();
    project.st = Some(
        "\
        VAR_INPUT Start AT I0.0 : BOOL := TRUE; Limit AT MW0 : INT := 7; END_VAR
        VAR_OUTPUT Done AT Q0.0 : BOOL := FALSE; END_VAR
        VAR Count AT MW2 : INT := 10; END_VAR
        VAR_TEMP Tmp AT MW4 : INT := 3; END_VAR
        Count := Count + Tmp;
        Done := Start AND (Limit > 0);
        "
        .into(),
    );
    let mut sim = Simulation::new(&project)?;
    let start = Address::new(Area::Input, 0);
    let limit = Address::new(Area::Word, 0);
    let done = Address::new(Area::Output, 0);
    let count = Address::new(Area::Word, 2);
    let tmp = Address::new(Area::Word, 4);
    assert_eq!(sim.plc.memory.physical(start)?, Value::Bool(true));
    assert_eq!(sim.plc.memory.read(limit)?, Value::Int(7));
    assert_eq!(sim.plc.memory.read(done)?, Value::Bool(false));
    assert_eq!(sim.plc.memory.read(count)?, Value::Int(10));
    assert_eq!(sim.plc.memory.read(tmp)?, Value::Int(3));

    sim.mode(Mode::Run)?;
    sim.plc.scan()?;
    assert_eq!(sim.plc.memory.read(start)?, Value::Bool(true));
    assert_eq!(sim.plc.memory.read(count)?, Value::Int(13));
    assert_eq!(sim.plc.memory.read(done)?, Value::Bool(true));

    // STOP -> RUN is a warm start and re-applies the declared initials.
    sim.mode(Mode::Stop)?;
    sim.plc.memory.write(count, Value::Int(50))?;
    sim.mode(Mode::Run)?;
    assert_eq!(sim.plc.memory.read(count)?, Value::Int(10));
    assert_eq!(sim.plc.memory.read(tmp)?, Value::Int(3));
    sim.plc.scan()?;
    assert_eq!(sim.plc.memory.read(count)?, Value::Int(13));

    // A cold restart also re-applies them, and names resolve through st_bindings.
    sim.restart(true)?;
    assert_eq!(sim.plc.memory.read(count)?, Value::Int(10));
    assert_eq!(sim.plc.memory.physical(start)?, Value::Bool(true));
    assert_eq!(sim.observe(&sim.variable("Count")?)?, Value::Int(10));
    Ok(())
}

#[test]
fn valid_project_with_st_pous_has_no_editor_diagnostics_and_runs() -> Result {
    let project = project_with_pous()?;
    assert!(project.diagnose_pous().is_empty());
    assert!(project.diagnose_pous_and_st().is_empty());
    let mut sim = Simulation::new(&project)?;
    sim.mode(Mode::Run)?;
    sim.plc
        .memory
        .set_input(Address::new(Area::Input, 0), Value::Bool(true))?;
    sim.plc.scan()?;
    assert_eq!(
        sim.plc.memory.read(Address::new(Area::Word, 0))?,
        Value::Int(3)
    );
    assert_eq!(
        sim.plc.memory.read(Address::new(Area::Output, 0))?,
        Value::Bool(true)
    );
    Ok(())
}

#[test]
fn st_body_errors_report_origin_line_and_column_for_called_and_uncalled_pous() -> Result {
    let mut project = project_with_pous()?;
    // Break the called FB body on line 2 (missing operand before ';').
    project.pous[0].body = PouBody::St(
        "\
        IF Start THEN
          Count := Count + ;
        END_IF;
        "
        .into(),
    );
    // Add an uncalled FB with a broken body: it must still be diagnosed.
    let unused = Pou::function_block(
        "Unused",
        PouInterface {
            inputs: vec![PouVar::new("In", PouType::Bool)],
            outputs: vec![PouVar::new("Out", PouType::Bool)],
            ..PouInterface::default()
        },
        PouBody::St("IF In THEN\n  Out := Missing;\nEND_IF;".into()),
    );
    project.pous.push(unused);
    let diagnostics = project.diagnose_pous_and_st();
    let motor: Vec<_> = diagnostics
        .iter()
        .filter(|d| d.origin == PouOrigin::Pou("Motor".into()))
        .collect();
    assert!(!motor.is_empty(), "{diagnostics:?}");
    let first = motor
        .iter()
        .find(|d| d.msg.contains("Esperado operando"))
        .ok_or("missing operand diagnostic")?;
    assert_eq!(first.severity, Severity::Error);
    assert_eq!((first.line, first.col), (2, 28), "{first:?}");
    let unused: Vec<_> = diagnostics
        .iter()
        .filter(|d| d.origin == PouOrigin::Pou("Unused".into()))
        .collect();
    assert!(!unused.is_empty(), "{diagnostics:?}");
    assert!(
        unused
            .iter()
            .any(|d| d.line == 2 && (d.msg.contains("Missing") || d.msg.contains("não declarada"))),
        "{unused:?}"
    );
    assert!(
        !diagnostics.iter().any(|d| d.origin == PouOrigin::Main),
        "Main ST is valid: {diagnostics:?}"
    );
    Ok(())
}

#[test]
fn fc_called_only_from_another_pou_is_diagnosed_once() -> Result {
    let mut project = Project::free("FC chamada de POU", "siemens")?;
    project.program = Diagram::default();
    project.st = Some(
        "\
        VAR Inst : Parent; END_VAR
        Inst();
        "
        .into(),
    );
    let parent = Pou::function_block(
        "Parent",
        PouInterface {
            temps: vec![PouVar::new("Tmp", PouType::Int)],
            ..PouInterface::default()
        },
        PouBody::St("Helper(X := 1, Y => Tmp);".into()),
    );
    let helper = Pou::function(
        "Helper",
        PouInterface {
            inputs: vec![PouVar::new("X", PouType::Int)],
            outputs: vec![PouVar::new("Y", PouType::Int)],
            ..PouInterface::default()
        },
        PouBody::St("Y := ;".into()),
    );
    project.pous = vec![parent, helper];
    let diagnostics = project.diagnose_pous_and_st();
    let helper_diagnostics: Vec<_> = diagnostics
        .iter()
        .filter(|d| d.origin == PouOrigin::Pou("Helper".into()))
        .collect();
    assert_eq!(
        helper_diagnostics.len(),
        1,
        "FC body must be diagnosed once: {diagnostics:?}"
    );
    let diagnostic = helper_diagnostics[0];
    assert_eq!(diagnostic.severity, Severity::Error);
    assert_eq!((diagnostic.line, diagnostic.col), (1, 6));
    assert!(
        diagnostic.msg.contains("Esperado operando"),
        "{diagnostic:?}"
    );
    assert!(
        !diagnostics
            .iter()
            .any(|d| d.origin == PouOrigin::Pou("Parent".into())),
        "{diagnostics:?}"
    );
    assert!(
        !diagnostics.iter().any(|d| d.origin == PouOrigin::Main),
        "{diagnostics:?}"
    );
    Ok(())
}

#[test]
fn interface_and_call_errors_use_origin_and_field_context() -> Result {
    let mut project = project_with_pous()?;
    let mut interface = fb_interface();
    interface.inputs.push(PouVar::new("Start", PouType::Bool));
    interface
        .locals
        .push(PouVar::new("Bad", PouType::Int).with_initial("abc"));
    project.pous[0].interface = interface.clone();
    let interface_issues = project.pous[0]
        .interface
        .diagnose(project.pous[0].kind, &project.profile);
    assert!(
        interface_issues
            .iter()
            .any(|issue| issue.var == "Start" && issue.msg.contains("Variável duplicada")),
        "{interface_issues:?}"
    );
    assert!(
        interface_issues
            .iter()
            .any(|issue| issue.var == "Bad" && issue.msg.contains("Valor inicial 'abc'")),
        "{interface_issues:?}"
    );
    let pou_diagnostics = project.diagnose_pous();
    assert!(!pou_diagnostics.is_empty());
    assert!(
        pou_diagnostics
            .iter()
            .all(|d| d.origin == PouOrigin::Pou("Motor".into()))
    );
    // Body compilation is skipped while interfaces are invalid, but the same
    // wrapper still reports interface problems.
    assert_eq!(project.diagnose_pous_and_st().len(), pou_diagnostics.len());

    // Fix the interface and break calls: Main ST output arg uses ':=' and the
    // POU body passes BOOL where INT is expected.
    project.pous[0].interface = fb_interface();
    project.pous[0].body = PouBody::St(
        "\
        IF Start THEN
          Soma(A := TRUE, B := 2, Y => Out);
        END_IF;
        "
        .into(),
    );
    project.st = Some(
        "\
        VAR Inst : Motor; END_VAR
        Inst(Start := I0.0, OUT := Q0.0);
        "
        .into(),
    );
    let diagnostics = project.diagnose_pous_and_st();
    let main: Vec<_> = diagnostics
        .iter()
        .filter(|d| d.origin == PouOrigin::Main)
        .collect();
    assert!(
        main.iter()
            .any(|d| d.line == 2 && d.msg.contains("use '=>'")),
        "{main:?}"
    );
    let motor: Vec<_> = diagnostics
        .iter()
        .filter(|d| d.origin == PouOrigin::Pou("Motor".into()))
        .collect();
    assert!(
        motor
            .iter()
            .any(|d| d.line == 2 && d.msg.contains("Tipo incompatível")),
        "{motor:?}"
    );
    project.st = Some("VAR X : INT; END_VAR\n\nMissing(A := 1);".into());
    let diagnostics = project.diagnose_pous_and_st();
    assert!(
        diagnostics
            .iter()
            .any(|d| d.origin == PouOrigin::Main && d.line == 3 && d.msg.contains("Missing")),
        "{diagnostics:?}"
    );
    Ok(())
}

#[test]
fn ladder_pou_body_errors_and_program_entries_use_pou_origin() -> Result {
    let mut project = Project::free("Ladder POU", "siemens")?;
    project.program = Diagram::default();
    let bad_body = Pou::function_block(
        "BadLadder",
        PouInterface {
            inputs: vec![
                PouVar::new("A", PouType::Int),
                PouVar::new("B", PouType::Int),
            ],
            outputs: vec![PouVar::new("Y", PouType::Int)],
            ..PouInterface::default()
        },
        PouBody::Ladder("ADD(A, B, Missing)".parse()?),
    );
    project.pous = vec![bad_body];
    let diagnostics = project.diagnose_pous_and_st();
    let bad: Vec<_> = diagnostics
        .iter()
        .filter(|d| d.origin == PouOrigin::Pou("BadLadder".into()))
        .collect();
    assert!(!bad.is_empty(), "{diagnostics:?}");
    assert_eq!(bad[0].line, 1, "{bad:?}");
    assert!(!bad[0].msg.is_empty());

    let program_in_pous = Pou::program("Main", PouBody::St(String::new()));
    let duplicate = Pou::function("Soma", PouInterface::default(), PouBody::St(String::new()));
    project.pous = vec![program_in_pous, fc_soma(), duplicate];
    let diagnostics = project.diagnose_pous_and_st();
    assert!(
        diagnostics
            .iter()
            .any(|d| d.origin == PouOrigin::Pou("Main".into()) && d.msg.contains("é um PROGRAM")),
        "{diagnostics:?}"
    );
    assert!(
        diagnostics
            .iter()
            .any(|d| d.origin == PouOrigin::Pou("Soma".into()) && d.msg.contains("POU duplicado")),
        "{diagnostics:?}"
    );
    Ok(())
}

#[test]
fn clpsim_roundtrip_keeps_interface_initial_comment_and_diagnoses() -> Result {
    let mut project = project_with_pous()?;
    project.pous[0].interface.locals[0] = PouVar::new("Count", PouType::Int)
        .with_initial("5")
        .with_comment("contador de peças");
    project.pous[0].comment = "bloco do motor".into();
    let text = project.to_clpsim()?;
    let loaded = Project::parse_clpsim(&text)?;
    assert_eq!(
        loaded.pous[0].interface.locals[0].initial.as_deref(),
        Some("5")
    );
    assert_eq!(
        loaded.pous[0].interface.locals[0].comment,
        "contador de peças"
    );
    assert_eq!(loaded.pous[0].comment, "bloco do motor");
    assert!(loaded.diagnose_pous_and_st().is_empty());
    Ok(())
}
