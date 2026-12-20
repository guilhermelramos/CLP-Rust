//! Call stack frames from compiled Ladder routines, POUs and recursion failures.
use clp_core::{CallFrame, Mode, Outcome, Plc, ProcessImage, Value};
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

#[test]
fn nested_subroutines_expose_named_call_frames() -> Result {
    let profile = Profile::builtin("siemens")?;
    let compiled = compile(&NESTED.parse::<Diagram>()?, &profile, &Tags::new())?;
    assert_eq!(
        compiled
            .program
            .routines
            .iter()
            .map(|routine| routine.name.as_str())
            .collect::<Vec<_>>(),
        vec!["inner", "outer"]
    );
    let mut plc = Plc::new(&profile.memory, compiled.program, profile.timing(10))?;
    plc.breakpoints.insert(5);
    plc.set_mode(Mode::Run)?;
    assert_eq!(plc.scan()?, Outcome::Breakpoint(5));
    let frames = plc.call_stack();
    assert_eq!(
        frames
            .iter()
            .map(|frame| frame.routine.as_deref())
            .collect::<Vec<_>>(),
        vec![None, Some("outer"), Some("inner")]
    );
    assert_eq!(frames[0].source, Some(0));
    assert_eq!(frames[1].entry, Some(3));
    assert_eq!(frames[1].call_source, Some(0));
    assert_eq!(frames[1].return_source, None);
    assert_eq!(frames[1].source, Some(2));
    assert_eq!(frames[2].entry, Some(1));
    assert_eq!(frames[2].call_source, Some(2));
    assert_eq!(frames[2].return_source, Some(3));
    assert_eq!(frames[2].source, Some(5));

    plc.breakpoints.clear();
    assert_eq!(plc.step()?, Outcome::Complete);
    assert_eq!(plc.memory.read(profile.address("MW0")?)?, Value::Int(1));
    assert!(plc.call_stack().is_empty());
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
fn fb_inside_pou_hides_wrappers_and_shows_the_instance_chain() -> Result {
    let profile = Profile::builtin("siemens")?;
    let pous = [outer(), leaf()];
    let main: Diagram = "USE(U1, Outer, I0.0, Q0.0)".parse()?;
    let mut compiler = PouCompiler::new(&profile, &Tags::new(), &UdtDefs::new(), &pous)?;
    compiler.compile_main_ladder(&main)?;
    while let Some(job) = compiler.next_job() {
        compiler.compile_ladder_job(&job)?;
    }
    let linked = compiler.finish()?;
    let leaf = linked
        .program
        .routines
        .iter()
        .find(|routine| routine.name == "U1.Child" && !routine.transparent)
        .ok_or("missing U1.Child routine")?;
    assert!(
        linked
            .program
            .routines
            .iter()
            .any(|routine| routine.name == "U1" && !routine.transparent),
        "missing U1 routine: {:?}",
        linked.program.routines
    );
    let leaf_source = linked
        .program
        .networks
        .get(leaf.entry)
        .ok_or("missing U1.Child entry network")?
        .source;
    let mut plc = Plc::new(&linked.layout, linked.program, profile.timing(10))?;
    plc.breakpoints.insert(leaf_source);
    plc.set_mode(Mode::Run)?;
    let input = profile.address("I0.0")?;
    plc.memory.set_input(input, Value::Bool(true))?;
    assert_eq!(plc.scan()?, Outcome::Breakpoint(leaf_source));
    let frames = plc.call_stack();
    assert_eq!(
        frames
            .iter()
            .map(|frame| frame.routine.as_deref())
            .collect::<Vec<_>>(),
        vec![None, Some("U1"), Some("U1.Child")]
    );
    assert!(frames[1].call_source.is_some());
    assert!(frames[1].source.is_some());
    assert!(frames[2].call_source.is_some());
    assert!(frames[2].source.is_some());
    Ok(())
}

#[test]
fn transparent_wrapper_breakpoint_keeps_the_visible_caller_source() -> Result {
    let profile = Profile::builtin("siemens")?;
    let pous = [outer(), leaf()];
    let main: Diagram = "USE(U1, Outer, I0.0, Q0.0)".parse()?;
    let mut compiler = PouCompiler::new(&profile, &Tags::new(), &UdtDefs::new(), &pous)?;
    compiler.compile_main_ladder(&main)?;
    while let Some(job) = compiler.next_job() {
        compiler.compile_ladder_job(&job)?;
    }
    let linked = compiler.finish()?;
    let wrapper = linked
        .program
        .routines
        .iter()
        .find(|routine| routine.transparent && routine.name == "U1")
        .ok_or("missing transparent U1 wrapper")?;
    let wrapper_source = linked
        .program
        .networks
        .get(wrapper.entry)
        .ok_or("missing wrapper entry network")?
        .source;
    let mut plc = Plc::new(&linked.layout, linked.program, profile.timing(10))?;
    plc.breakpoints.insert(wrapper_source);
    plc.set_mode(Mode::Run)?;
    let input = profile.address("I0.0")?;
    plc.memory.set_input(input, Value::Bool(true))?;
    assert_eq!(plc.scan()?, Outcome::Breakpoint(wrapper_source));
    assert_eq!(
        plc.call_stack(),
        vec![CallFrame {
            routine: None,
            entry: None,
            call_source: None,
            return_source: None,
            source: Some(wrapper_source),
        }]
    );
    Ok(())
}

#[test]
fn recursive_subroutine_is_rejected_without_exposing_stale_frames() -> Result {
    let profile = Profile::builtin("siemens")?;
    let diagram: Diagram = "NO($ON) CALL(loop)\nSUBROUTINE(loop)\nCALL(loop)\nEND()".parse()?;
    let compiled = compile(&diagram, &profile, &Tags::new())?;
    let mut plc = Plc::new(&profile.memory, compiled.program, profile.timing(10))?;
    plc.set_mode(Mode::Run)?;
    let error = plc
        .scan()
        .err()
        .ok_or("recursion must be rejected")?
        .to_string();
    assert!(error.contains("Pilha de chamadas excedida"), "{error}");
    assert_eq!(plc.mode(), Mode::Stop);
    assert!(
        plc.fault()
            .is_some_and(|fault| fault.contains("Pilha de chamadas excedida"))
    );
    assert!(plc.call_stack().is_empty());
    plc.restart(true);
    assert!(plc.call_stack().is_empty());
    assert_eq!(plc.mode(), Mode::Stop);
    Ok(())
}
