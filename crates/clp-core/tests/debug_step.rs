//! Debug stepping (enter/over/out) across routine calls and paused scans.
use clp_core::{
    CallFrame, Clock, Layout, Mode, Network, Node, Operand, Operation, Outcome, PhaseOutcome, Plc,
    Program, Registry, Routine, ScanPhase, StepKind, StepOutcome, Timing,
};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn layout() -> Layout {
    Layout {
        inputs: 0,
        outputs: 0,
        analog_inputs: 0,
        analog_outputs: 0,
        markers: 0,
        words: 1,
        dwords: 0,
        reals: 0,
        times: 0,
        timers: 0,
        counters: 0,
    }
}

fn timing() -> Timing {
    Timing {
        period_ms: 10,
        resolution_ms: 1,
        watchdog_us: 100_000,
    }
}

fn block(name: &str, args: &[Operand]) -> Result<Node> {
    Ok(Node::new(Operation::Block(
        Registry::standard().create(name, args)?,
    )))
}

fn network(source: usize, nodes: Vec<Node>) -> Network {
    Network {
        nodes,
        source,
        powered: false,
        visited: false,
    }
}

fn nested_program() -> Result<Program> {
    let call_outer = block("CALL", &[Operand::Target(2)])?;
    let call_inner = block("CALL", &[Operand::Target(4)])?;
    let ret = || block("RET", &[]);
    Ok(Program {
        networks: vec![
            network(0, vec![call_outer]),
            network(1, vec![]),
            network(2, vec![call_inner]),
            network(3, vec![ret()?]),
            network(4, vec![ret()?]),
        ],
        main_len: 2,
        routines: vec![Routine::new(2, "outer"), Routine::new(4, "inner")],
    })
}

fn wrapper_program() -> Result<Program> {
    let call_outer = block("CALL", &[Operand::Target(2)])?;
    let call_shim = block("CALL", &[Operand::Target(4)])?;
    let call_inner = block("CALL", &[Operand::Target(6)])?;
    let ret = || block("RET", &[]);
    Ok(Program {
        networks: vec![
            network(0, vec![call_outer]),
            network(1, vec![]),
            network(2, vec![call_shim]),
            network(3, vec![ret()?]),
            network(4, vec![call_inner]),
            network(5, vec![ret()?]),
            network(6, vec![ret()?]),
        ],
        main_len: 2,
        routines: vec![
            Routine::new(2, "outer"),
            Routine::transparent(4, "shim"),
            Routine::new(6, "inner"),
        ],
    })
}

fn main_only(source: usize) -> CallFrame {
    CallFrame {
        routine: None,
        entry: None,
        call_source: None,
        return_source: None,
        source: Some(source),
    }
}

#[test]
fn into_over_out_walk_frames_and_complete_the_scan() -> Result {
    let mut plc = Plc::new(&layout(), nested_program()?, timing())?;
    plc.breakpoints.insert(0);
    plc.set_mode(Mode::Run)?;
    assert_eq!(plc.scan()?, Outcome::Breakpoint(0));
    assert_eq!(plc.call_stack(), vec![main_only(0)]);

    assert_eq!(plc.step_debug(StepKind::Into)?, StepOutcome::Paused(2));
    assert_eq!(plc.breakpoint(), None);
    assert!(plc.paused());
    assert_eq!(
        plc.call_stack(),
        vec![
            main_only(0),
            CallFrame {
                routine: Some("outer".into()),
                entry: Some(2),
                call_source: Some(0),
                return_source: Some(1),
                source: Some(2),
            },
        ]
    );

    assert_eq!(plc.step_debug(StepKind::Into)?, StepOutcome::Paused(4));
    let frames = plc.call_stack();
    assert_eq!(
        frames
            .iter()
            .map(|f| f.routine.as_deref())
            .collect::<Vec<_>>(),
        vec![None, Some("outer"), Some("inner")]
    );
    assert_eq!(frames[1].source, Some(2));
    assert_eq!(frames[2].call_source, Some(2));
    assert_eq!(frames[2].return_source, Some(3));
    assert_eq!(frames[2].source, Some(4));

    assert_eq!(plc.step_debug(StepKind::Out)?, StepOutcome::Paused(3));
    assert_eq!(
        plc.call_stack(),
        vec![
            main_only(0),
            CallFrame {
                routine: Some("outer".into()),
                entry: Some(2),
                call_source: Some(0),
                return_source: Some(1),
                source: Some(3),
            },
        ]
    );

    assert_eq!(plc.step_debug(StepKind::Over)?, StepOutcome::Paused(1));
    assert_eq!(plc.call_stack(), vec![main_only(1)]);
    assert_eq!(plc.clock, Clock::default());
    assert_eq!(plc.clock.scans, 0);

    assert_eq!(plc.step_debug(StepKind::Into)?, StepOutcome::Complete);
    assert!(plc.call_stack().is_empty());
    assert_eq!(plc.mode(), Mode::Run);
    assert!(plc.paused());
    assert_eq!(plc.clock.scans, 1);
    assert_eq!(plc.clock.now_ms, 10);

    assert_eq!(plc.step_debug(StepKind::Into)?, StepOutcome::Idle);
    assert_eq!(plc.step_debug(StepKind::Over)?, StepOutcome::Idle);
    assert_eq!(plc.step_debug(StepKind::Out)?, StepOutcome::Idle);
    Ok(())
}

#[test]
fn over_runs_called_routine_completely_and_ignores_breakpoints() -> Result {
    let mut plc = Plc::new(&layout(), nested_program()?, timing())?;
    plc.breakpoints.insert(0);
    plc.breakpoints.insert(4);
    plc.set_mode(Mode::Run)?;
    assert_eq!(plc.scan()?, Outcome::Breakpoint(0));

    assert_eq!(plc.step_debug(StepKind::Over)?, StepOutcome::Paused(1));
    assert_eq!(plc.call_stack(), vec![main_only(1)]);
    assert_eq!(plc.breakpoint(), None);
    assert_eq!(plc.clock.scans, 0);

    assert_eq!(plc.step_debug(StepKind::Into)?, StepOutcome::Complete);
    assert_eq!(plc.clock.scans, 1);
    Ok(())
}

#[test]
fn out_from_main_finishes_the_scan() -> Result {
    let mut plc = Plc::new(&layout(), nested_program()?, timing())?;
    plc.breakpoints.insert(0);
    plc.set_mode(Mode::Run)?;
    assert_eq!(plc.scan()?, Outcome::Breakpoint(0));

    assert_eq!(plc.step_debug(StepKind::Out)?, StepOutcome::Complete);
    assert!(plc.call_stack().is_empty());
    assert_eq!(plc.clock.scans, 1);
    assert_eq!(plc.clock.now_ms, 10);
    assert_eq!(plc.step_debug(StepKind::Out)?, StepOutcome::Idle);
    Ok(())
}

#[test]
fn phase_pause_steps_into_routine_and_phase_command_resumes() -> Result {
    let mut plc = Plc::new(&layout(), nested_program()?, timing())?;
    plc.set_mode(Mode::Run)?;
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ReadInputs)
    );
    assert_eq!(plc.call_stack(), vec![main_only(0)]);

    assert_eq!(plc.step_debug(StepKind::Into)?, StepOutcome::Paused(2));
    assert!(!plc.phase_active());
    assert_eq!(plc.call_stack().len(), 2);

    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(2))
    );
    assert!(plc.phase_active());
    let frames = plc.call_stack();
    assert_eq!(
        frames
            .iter()
            .map(|f| f.routine.as_deref())
            .collect::<Vec<_>>(),
        vec![None, Some("outer"), Some("inner")]
    );
    assert_eq!(frames[2].source, Some(4));

    assert_eq!(plc.step_debug(StepKind::Out)?, StepOutcome::Paused(3));
    assert!(!plc.phase_active());
    assert_eq!(plc.call_stack().len(), 2);
    Ok(())
}

#[test]
fn out_from_main_phase_finishes_the_scan() -> Result {
    let mut plc = Plc::new(&layout(), nested_program()?, timing())?;
    plc.set_mode(Mode::Run)?;
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ReadInputs)
    );
    assert_eq!(plc.step_debug(StepKind::Out)?, StepOutcome::Complete);
    assert_eq!(plc.clock.scans, 1);
    assert!(plc.call_stack().is_empty());
    Ok(())
}

#[test]
fn transparent_wrapper_is_skipped_by_enter_and_over_but_not_out() -> Result {
    let mut plc = Plc::new(&layout(), wrapper_program()?, timing())?;
    plc.breakpoints.insert(2);
    plc.set_mode(Mode::Run)?;
    assert_eq!(plc.scan()?, Outcome::Breakpoint(2));

    assert_eq!(plc.step_debug(StepKind::Into)?, StepOutcome::Paused(6));
    let frames = plc.call_stack();
    assert_eq!(
        frames
            .iter()
            .map(|f| f.routine.as_deref())
            .collect::<Vec<_>>(),
        vec![None, Some("outer"), Some("inner")]
    );
    assert_eq!(frames[2].call_source, Some(2));
    assert_eq!(frames[2].return_source, Some(3));
    assert_eq!(frames[2].source, Some(6));

    assert_eq!(plc.step_debug(StepKind::Out)?, StepOutcome::Paused(3));
    assert_eq!(
        plc.call_stack()
            .iter()
            .map(|f| f.routine.as_deref())
            .collect::<Vec<_>>(),
        vec![None, Some("outer")]
    );
    assert_eq!(plc.call_stack()[1].source, Some(3));

    let mut over = Plc::new(&layout(), wrapper_program()?, timing())?;
    over.breakpoints.insert(2);
    over.set_mode(Mode::Run)?;
    assert_eq!(over.scan()?, Outcome::Breakpoint(2));
    assert_eq!(over.step_debug(StepKind::Over)?, StepOutcome::Paused(3));
    assert_eq!(
        over.call_stack()
            .iter()
            .map(|f| f.routine.as_deref())
            .collect::<Vec<_>>(),
        vec![None, Some("outer")]
    );
    assert_eq!(over.step_debug(StepKind::Over)?, StepOutcome::Paused(1));
    Ok(())
}

#[test]
fn snapshot_restore_preserves_step_pause_and_blocks_hot_swap() -> Result {
    let mut plc = Plc::new(&layout(), nested_program()?, timing())?;
    plc.breakpoints.insert(0);
    plc.set_mode(Mode::Run)?;
    assert_eq!(plc.scan()?, Outcome::Breakpoint(0));
    assert_eq!(plc.step_debug(StepKind::Into)?, StepOutcome::Paused(2));
    let frames = plc.call_stack();
    let snapshot = plc.snapshot();
    assert!(plc.hot_swap(nested_program()?).is_err());

    let mut restored = Plc::new(&layout(), nested_program()?, timing())?;
    restored.restore(&snapshot)?;
    assert_eq!(restored.mode(), Mode::Run);
    assert!(restored.paused());
    assert_eq!(restored.breakpoint(), None);
    assert_eq!(restored.call_stack(), frames);
    assert_eq!(restored.step_debug(StepKind::Out)?, StepOutcome::Paused(1));
    assert_eq!(restored.step_debug(StepKind::Into)?, StepOutcome::Complete);
    Ok(())
}

#[test]
fn step_fault_goes_to_stop_and_clears_the_stack() -> Result {
    let call = block("CALL", &[Operand::Target(5)])?;
    let program = Program {
        networks: vec![network(0, vec![call])],
        main_len: 1,
        routines: Vec::new(),
    };
    let mut plc = Plc::new(&layout(), program, timing())?;
    plc.breakpoints.insert(0);
    plc.set_mode(Mode::Run)?;
    assert_eq!(plc.scan()?, Outcome::Breakpoint(0));
    let error = plc
        .step_debug(StepKind::Into)
        .err()
        .ok_or("invalid call target must fail")?
        .to_string();
    assert!(error.contains("Desvio fora do programa"), "{error}");
    assert_eq!(plc.mode(), Mode::Stop);
    assert!(
        plc.fault()
            .is_some_and(|f| f.contains("Desvio fora do programa"))
    );
    assert!(plc.call_stack().is_empty());
    assert_eq!(plc.step_debug(StepKind::Into)?, StepOutcome::Idle);
    Ok(())
}
