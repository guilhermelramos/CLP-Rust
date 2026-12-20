//! Call frames exposed to the debugger during a paused scan.
use clp_core::{
    CallFrame, Layout, Mode, Network, Node, Operand, Operation, Outcome, PhaseOutcome, Plc,
    Program, Registry, Routine, ScanPhase, Timing,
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

fn nested_program(transparent_shim: bool) -> Result<Program> {
    let call_outer = block("CALL", &[Operand::Target(2)])?;
    let call_inner = block("CALL", &[Operand::Target(4)])?;
    let ret = || block("RET", &[]);
    let routines = if transparent_shim {
        vec![Routine::transparent(2, "shim"), Routine::new(4, "inner")]
    } else {
        vec![Routine::new(2, "outer"), Routine::new(4, "inner")]
    };
    Ok(Program {
        networks: vec![
            network(0, vec![call_outer]),
            network(1, vec![]),
            network(2, vec![call_inner]),
            network(3, vec![ret()?]),
            network(4, vec![ret()?]),
        ],
        main_len: 2,
        routines,
    })
}

fn main_frame(source: usize) -> CallFrame {
    CallFrame {
        routine: None,
        entry: None,
        call_source: None,
        return_source: None,
        source: Some(source),
    }
}

#[test]
fn nested_calls_expose_frames_and_survive_snapshot_restore() -> Result {
    let mut program = nested_program(false)?;
    program.routines.sort_by_key(|routine| routine.entry);
    let mut plc = Plc::new(&layout(), program, timing())?;
    plc.breakpoints.insert(4);
    plc.set_mode(Mode::Run)?;

    assert!(plc.call_stack().is_empty(), "idle before the scan");
    assert_eq!(plc.scan()?, Outcome::Breakpoint(4));
    let frames = plc.call_stack();
    assert_eq!(
        frames,
        vec![
            main_frame(0),
            CallFrame {
                routine: Some("outer".into()),
                entry: Some(2),
                call_source: Some(0),
                return_source: Some(1),
                source: Some(2),
            },
            CallFrame {
                routine: Some("inner".into()),
                entry: Some(4),
                call_source: Some(2),
                return_source: Some(3),
                source: Some(4),
            },
        ]
    );

    let snapshot = plc.snapshot();
    let mut restored = Plc::new(&layout(), nested_program(false)?, timing())?;
    restored.restore(&snapshot)?;
    assert_eq!(restored.breakpoint(), Some(4));
    assert_eq!(restored.call_stack(), frames);

    plc.breakpoints.clear();
    assert_eq!(plc.step()?, Outcome::Complete);
    assert!(plc.call_stack().is_empty(), "completed scan has no frames");

    restored.breakpoints.clear();
    assert_eq!(restored.step()?, Outcome::Complete);
    assert!(restored.call_stack().is_empty());
    Ok(())
}

#[test]
fn phases_push_and_pop_frames() -> Result {
    let mut plc = Plc::new(&layout(), nested_program(false)?, timing())?;
    plc.set_mode(Mode::Run)?;
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ReadInputs)
    );
    assert_eq!(plc.call_stack(), vec![main_frame(0)]);
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(0))
    );
    assert_eq!(
        plc.call_stack()
            .iter()
            .map(|frame| frame.routine.as_deref())
            .collect::<Vec<_>>(),
        vec![None, Some("outer")]
    );
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(2))
    );
    assert_eq!(
        plc.call_stack()
            .iter()
            .map(|frame| frame.routine.as_deref())
            .collect::<Vec<_>>(),
        vec![None, Some("outer"), Some("inner")]
    );
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(4))
    );
    assert_eq!(
        plc.call_stack()
            .iter()
            .map(|frame| frame.routine.as_deref())
            .collect::<Vec<_>>(),
        vec![None, Some("outer")]
    );
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(3))
    );
    assert_eq!(
        plc.call_stack()
            .iter()
            .map(|frame| frame.routine.as_deref())
            .collect::<Vec<_>>(),
        vec![None]
    );
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(1))
    );
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::WriteOutputs)
    );
    assert!(plc.call_stack().is_empty());
    Ok(())
}

#[test]
fn transparent_wrapper_frames_are_merged_into_the_visible_caller() -> Result {
    let mut plc = Plc::new(&layout(), nested_program(true)?, timing())?;
    plc.breakpoints.insert(4);
    plc.set_mode(Mode::Run)?;
    assert_eq!(plc.scan()?, Outcome::Breakpoint(4));
    assert_eq!(
        plc.call_stack(),
        vec![
            main_frame(0),
            CallFrame {
                routine: Some("inner".into()),
                entry: Some(4),
                call_source: Some(0),
                return_source: Some(1),
                source: Some(4),
            },
        ]
    );
    Ok(())
}

fn visible_then_transparent_program() -> Result<Program> {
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

#[test]
fn transparent_top_frame_reports_current_source() -> Result {
    let mut plc = Plc::new(&layout(), nested_program(true)?, timing())?;
    plc.breakpoints.insert(2);
    plc.set_mode(Mode::Run)?;
    assert_eq!(plc.scan()?, Outcome::Breakpoint(2));
    assert_eq!(plc.call_stack(), vec![main_frame(2)]);
    Ok(())
}

#[test]
fn transparent_top_belongs_to_previous_visible_routine() -> Result {
    let mut plc = Plc::new(&layout(), visible_then_transparent_program()?, timing())?;
    plc.breakpoints.insert(4);
    plc.set_mode(Mode::Run)?;
    assert_eq!(plc.scan()?, Outcome::Breakpoint(4));
    assert_eq!(
        plc.call_stack(),
        vec![
            main_frame(0),
            CallFrame {
                routine: Some("outer".into()),
                entry: Some(2),
                call_source: Some(0),
                return_source: Some(1),
                source: Some(4),
            },
        ]
    );
    Ok(())
}

#[test]
fn transparent_wrapper_phases_report_visible_caller_source() -> Result {
    let mut plc = Plc::new(&layout(), nested_program(true)?, timing())?;
    plc.set_mode(Mode::Run)?;
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ReadInputs)
    );
    assert_eq!(plc.call_stack(), vec![main_frame(0)]);
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(0))
    );
    assert_eq!(plc.call_stack(), vec![main_frame(2)]);
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(2))
    );
    assert_eq!(
        plc.call_stack(),
        vec![
            main_frame(0),
            CallFrame {
                routine: Some("inner".into()),
                entry: Some(4),
                call_source: Some(0),
                return_source: Some(1),
                source: Some(4),
            },
        ]
    );
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(4))
    );
    assert_eq!(plc.call_stack(), vec![main_frame(3)]);
    assert_eq!(
        plc.step_phase()?,
        PhaseOutcome::Phase(ScanPhase::ExecuteRung(3))
    );
    assert_eq!(plc.call_stack(), vec![main_frame(1)]);
    Ok(())
}

#[test]
fn append_and_remap_keep_routine_metadata_aligned() -> Result {
    let first_call = block("CALL", &[Operand::Target(1)])?;
    let later_call = block("CALL", &[Operand::Target(1)])?;
    let mut first = Program {
        networks: vec![
            network(0, vec![first_call]),
            network(1, vec![block("RET", &[])?]),
        ],
        main_len: 1,
        routines: vec![Routine::new(1, "first")],
    };
    let later = Program {
        networks: vec![
            network(10, vec![later_call]),
            network(11, vec![block("RET", &[])?]),
        ],
        main_len: 1,
        routines: vec![Routine::new(1, "later")],
    };
    first.append_main(later);
    assert_eq!(first.main_len, 2);
    assert_eq!(first.networks.len(), 4);
    assert_eq!(
        first
            .routines
            .iter()
            .map(|routine| (routine.entry, routine.name.as_str()))
            .collect::<Vec<_>>(),
        vec![(2, "later"), (3, "first")]
    );
    first.remap_targets(|target| target + 10);
    assert_eq!(
        first
            .routines
            .iter()
            .map(|routine| routine.entry)
            .collect::<Vec<_>>(),
        vec![12, 13]
    );
    Ok(())
}
