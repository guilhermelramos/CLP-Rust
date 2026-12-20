//! Concatenating two compiled programs must rebase their jumps and calls.
use clp_core::{
    Address, Area, Layout, Mode, Network, Node, Operand, Operation, Plc, ProcessImage, Program,
    Registry, Timing, Value,
};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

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

#[test]
fn append_main_rebases_jumps_calls_and_sources() -> Result {
    // First program: main calls its subroutine at index 2, then writes Word0.
    let call = block("CALL", &[Operand::Target(2)])?;
    let write_word0 = block(
        "MOVE",
        &[
            Operand::Literal(Value::Int(1)),
            Operand::Ref(Address::new(Area::Word, 0)),
        ],
    )?;
    let subroutine_value = block(
        "MOVE",
        &[
            Operand::Literal(Value::Int(7)),
            Operand::Ref(Address::new(Area::Word, 1)),
        ],
    )?;
    let ret = block("RET", &[])?;
    let mut first = Program {
        main_len: 2,
        networks: vec![
            network(0, vec![call]),
            network(1, vec![write_word0]),
            network(2, vec![subroutine_value, ret]),
        ],
        routines: Vec::new(),
    };
    // Later program: main jumps over a write and then writes Word3.
    let jump = block("JMP", &[Operand::Target(2)])?;
    let skipped = block(
        "MOVE",
        &[
            Operand::Literal(Value::Int(9)),
            Operand::Ref(Address::new(Area::Word, 2)),
        ],
    )?;
    let later_value = block(
        "MOVE",
        &[
            Operand::Literal(Value::Int(7)),
            Operand::Ref(Address::new(Area::Word, 3)),
        ],
    )?;
    let later = Program {
        main_len: 3,
        networks: vec![
            network(10, vec![jump]),
            network(11, vec![skipped]),
            network(12, vec![later_value]),
        ],
        routines: Vec::new(),
    };
    first.append_main(later);
    assert_eq!(first.main_len, 5);
    assert_eq!(first.networks.len(), 6);
    // Sources: first main keeps 0..1, later networks are renumbered after
    // the highest existing source (2), and the first subroutine stays at 2.
    assert_eq!(
        first
            .networks
            .iter()
            .map(|network| network.source)
            .collect::<Vec<_>>(),
        vec![0, 1, 3, 4, 5, 2]
    );

    let layout = Layout {
        inputs: 1,
        outputs: 1,
        markers: 1,
        analog_inputs: 1,
        analog_outputs: 1,
        words: 4,
        dwords: 1,
        reals: 1,
        times: 1,
        timers: 1,
        counters: 1,
    };
    let timing = Timing {
        period_ms: 10,
        resolution_ms: 1,
        watchdog_us: 100_000,
    };
    let mut plc = Plc::new(&layout, first, timing)?;
    plc.set_mode(Mode::Run)?;
    plc.scan()?;
    assert_eq!(plc.memory.read(Address::new(Area::Word, 0))?, Value::Int(1));
    assert_eq!(
        plc.memory.read(Address::new(Area::Word, 1))?,
        Value::Int(7),
        "CALL target was rebased to the subroutine after the ST networks"
    );
    assert_eq!(
        plc.memory.read(Address::new(Area::Word, 2))?,
        Value::Int(0),
        "JMP skipped the network before the appended program"
    );
    assert_eq!(plc.memory.read(Address::new(Area::Word, 3))?, Value::Int(7));
    Ok(())
}
