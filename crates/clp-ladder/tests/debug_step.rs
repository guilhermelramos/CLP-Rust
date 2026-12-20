//! Debug stepping across compiled Ladder routines, POUs and hidden wrappers.
use clp_core::{Mode, Outcome, Plc, ProcessImage, StepKind, StepOutcome, Value};
use clp_ladder::pou::{Pou, PouBody, PouInterface, PouType, PouVar};
use clp_ladder::{Diagram, PouCompiler, Tags, UdtDefs, compile};
use clp_profiles::Profile;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const NESTED: &str = "\
NO($ON) CALL(outer)
SUBROUTINE(outer)
NO($ON) CALL(inner)
END()
SUBROUTINE(inner)
ADD(MW0, 1, MW0)
END()";

fn routine_entry(program: &clp_core::Program, name: &str) -> Result<(usize, usize)> {
    let routine = program
        .routines
        .iter()
        .find(|routine| !routine.transparent && routine.name == name)
        .ok_or_else(|| format!("missing visible routine {name}"))?;
    let source = program
        .networks
        .get(routine.entry)
        .ok_or("missing routine entry network")?
        .source;
    Ok((routine.entry, source))
}

#[test]
fn subroutine_enter_over_out_with_compiled_program() -> Result {
    let profile = Profile::builtin("siemens")?;
    let compiled = compile(&NESTED.parse::<Diagram>()?, &profile, &Tags::new())?;
    let program = compiled.program;
    let outer_source = routine_entry(&program, "outer")?.1;
    let inner_source = routine_entry(&program, "inner")?.1;
    let main_source = program
        .networks
        .first()
        .ok_or("missing main network")?
        .source;
    let mut plc = Plc::new(&profile.memory, program, profile.timing(10))?;
    plc.breakpoints.insert(main_source);
    plc.set_mode(Mode::Run)?;

    assert_eq!(plc.scan()?, Outcome::Breakpoint(main_source));
    assert_eq!(plc.call_stack().len(), 1);

    assert_eq!(
        plc.step_debug(StepKind::Into)?,
        StepOutcome::Paused(outer_source)
    );
    let frames = plc.call_stack();
    assert_eq!(
        frames
            .iter()
            .map(|f| f.routine.as_deref())
            .collect::<Vec<_>>(),
        vec![None, Some("outer")]
    );
    assert_eq!(frames[1].source, Some(outer_source));

    assert_eq!(
        plc.step_debug(StepKind::Into)?,
        StepOutcome::Paused(inner_source)
    );
    let frames = plc.call_stack();
    assert_eq!(
        frames
            .iter()
            .map(|f| f.routine.as_deref())
            .collect::<Vec<_>>(),
        vec![None, Some("outer"), Some("inner")]
    );
    assert_eq!(frames[2].source, Some(inner_source));

    let StepOutcome::Paused(outer_return) = plc.step_debug(StepKind::Out)? else {
        return Err("step out from inner must pause in the caller".into());
    };
    let frames = plc.call_stack();
    assert_eq!(
        frames
            .iter()
            .map(|f| f.routine.as_deref())
            .collect::<Vec<_>>(),
        vec![None, Some("outer")]
    );
    assert_eq!(frames[1].source, Some(outer_return));

    assert_eq!(plc.step_debug(StepKind::Out)?, StepOutcome::Complete);
    assert!(plc.call_stack().is_empty());
    let mw0 = profile.address("MW0")?;
    assert_eq!(plc.memory.read(mw0)?, Value::Int(1));
    Ok(())
}

#[test]
fn call_not_taken_steps_to_next_network_without_entering_routine() -> Result {
    let profile = Profile::builtin("siemens")?;
    let diagram: Diagram = "\
NO(I0.0) CALL(outer)
ADD(MW0, 1, MW0)
SUBROUTINE(outer)
ADD(MW0, 10, MW0)
END()"
        .parse()?;
    let compiled = compile(&diagram, &profile, &Tags::new())?;
    let main_source = compiled
        .program
        .networks
        .first()
        .ok_or("missing main network")?
        .source;
    let second_source = compiled
        .program
        .networks
        .get(1)
        .ok_or("missing second main network")?
        .source;
    let mut plc = Plc::new(&profile.memory, compiled.program, profile.timing(10))?;
    plc.breakpoints.insert(main_source);
    plc.set_mode(Mode::Run)?;
    let input = profile.address("I0.0")?;
    plc.memory.set_input(input, Value::Bool(false))?;

    assert_eq!(plc.scan()?, Outcome::Breakpoint(main_source));
    assert_eq!(
        plc.step_debug(StepKind::Into)?,
        StepOutcome::Paused(second_source)
    );
    let frames = plc.call_stack();
    assert_eq!(
        frames
            .iter()
            .map(|f| f.routine.as_deref())
            .collect::<Vec<_>>(),
        vec![None]
    );
    assert_eq!(frames[0].source, Some(second_source));

    assert_eq!(plc.step_debug(StepKind::Over)?, StepOutcome::Complete);
    let mw0 = profile.address("MW0")?;
    assert_eq!(plc.memory.read(mw0)?, Value::Int(1));
    Ok(())
}

fn leaf() -> Pou {
    let interface = PouInterface {
        inputs: vec![PouVar::new("IN", PouType::Bool)],
        outputs: vec![PouVar::new("OUT", PouType::Bool)],
        inouts: vec![],
        locals: vec![],
        temps: vec![],
    };
    let body = "NO(IN) COIL(OUT)".parse::<Diagram>().unwrap_or_default();
    Pou::function_block("Leaf", interface, PouBody::Ladder(body))
}

fn outer() -> Pou {
    let interface = PouInterface {
        inputs: vec![PouVar::new("GO", PouType::Bool)],
        outputs: vec![PouVar::new("DONE", PouType::Bool)],
        inouts: vec![],
        locals: vec![PouVar::new("Child", PouType::Named("Leaf".into()))],
        temps: vec![],
    };
    let body = "USE(Child, Leaf, GO, DONE)"
        .parse::<Diagram>()
        .unwrap_or_default();
    Pou::function_block("Outer", interface, PouBody::Ladder(body))
}

#[test]
fn transparent_pou_wrappers_are_skipped_by_step_commands() -> Result {
    let profile = Profile::builtin("siemens")?;
    let pous = [outer(), leaf()];
    let main: Diagram = "USE(U1, Outer, I0.0, Q0.0)".parse()?;
    let mut compiler = PouCompiler::new(&profile, &Tags::new(), &UdtDefs::new(), &pous)?;
    compiler.compile_main_ladder(&main)?;
    while let Some(job) = compiler.next_job() {
        compiler.compile_ladder_job(&job)?;
    }
    let linked = compiler.finish()?;
    let program = linked.program;
    assert!(
        program.routines.iter().any(|routine| routine.transparent),
        "expected transparent POU wrappers"
    );
    let u1_source = routine_entry(&program, "U1")?.1;
    let child_source = routine_entry(&program, "U1.Child")?.1;
    let main_source = program
        .networks
        .first()
        .ok_or("missing main network")?
        .source;
    let mut plc = Plc::new(&linked.layout, program, profile.timing(10))?;
    plc.breakpoints.insert(main_source);
    plc.set_mode(Mode::Run)?;
    let input = profile.address("I0.0")?;
    plc.memory.set_input(input, Value::Bool(true))?;

    assert_eq!(plc.scan()?, Outcome::Breakpoint(main_source));
    assert_eq!(
        plc.step_debug(StepKind::Into)?,
        StepOutcome::Paused(u1_source)
    );
    let frames = plc.call_stack();
    assert_eq!(
        frames
            .iter()
            .map(|f| f.routine.as_deref())
            .collect::<Vec<_>>(),
        vec![None, Some("U1")]
    );
    assert_eq!(frames[1].source, Some(u1_source));

    assert_eq!(
        plc.step_debug(StepKind::Into)?,
        StepOutcome::Paused(child_source)
    );
    let frames = plc.call_stack();
    assert_eq!(
        frames
            .iter()
            .map(|f| f.routine.as_deref())
            .collect::<Vec<_>>(),
        vec![None, Some("U1"), Some("U1.Child")]
    );
    assert_eq!(frames[2].source, Some(child_source));

    let StepOutcome::Paused(outer_return) = plc.step_debug(StepKind::Out)? else {
        return Err("step out from U1.Child must pause in U1".into());
    };
    let frames = plc.call_stack();
    assert_eq!(
        frames
            .iter()
            .map(|f| f.routine.as_deref())
            .collect::<Vec<_>>(),
        vec![None, Some("U1")]
    );
    assert_eq!(frames[1].source, Some(outer_return));

    assert_eq!(plc.step_debug(StepKind::Over)?, StepOutcome::Complete);
    assert!(plc.call_stack().is_empty());
    let output = profile.address("Q0.0")?;
    assert_eq!(plc.memory.physical(output)?, Value::Bool(true));
    Ok(())
}
