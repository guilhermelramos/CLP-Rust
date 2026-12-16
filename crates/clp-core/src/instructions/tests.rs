//! Direct factory and execution checks, independent of the Ladder parser.
use super::{
    Operand::{self, Literal, Ref, Target},
    Registry,
};
use crate::{
    Address, Area, Clock, Context, Error, Flow, Layout, Memory, ProcessImage,
    Value::{Bool, Int, Real, Time},
};

const MARK: Address = Address::new(Area::Marker, 0);
const WORD: Address = Address::new(Area::Word, 0);
const FLOAT: Address = Address::new(Area::Real, 0);
const TIMER: Address = Address::new(Area::TimerQ, 0);
const COUNT: Address = Address::new(Area::CounterQ, 0);
const PRESET: Address = Address::new(Area::Time, 0);

fn memory() -> Memory {
    Memory::new(&Layout {
        inputs: 1,
        outputs: 1,
        markers: 1,
        analog_inputs: 1,
        analog_outputs: 1,
        words: 1,
        dwords: 1,
        reals: 1,
        times: 1,
        timers: 1,
        counters: 1,
    })
}

fn context(memory: &mut Memory) -> Context<'_> {
    Context {
        memory,
        clock: Clock::default(),
        period_ms: 10,
        resolution_ms: 1,
        flow: Flow::Next,
    }
}

fn evaluate(name: &str, args: &[Operand], power: bool) -> Result<(bool, Memory), Error> {
    let mut image = memory();
    let result = Registry::standard()
        .create(name, args)?
        .execute(&mut context(&mut image), power)?;
    Ok((result, image))
}

macro_rules! word_case {
    ($test:ident, $op:literal, $expected:expr, $($n:expr),+) => {
        #[test]
        fn $test() -> Result<(),Error> {
            let args = [$(Literal(Int($n)),)+Ref(WORD)];
            let (power, image) = evaluate($op, &args,true)?;
            assert!(power);
            assert_eq!(image.read(WORD)?,Int($expected));
            let (power, image) = evaluate($op, &args,false)?;
            assert!(!power);
            assert_eq!(image.read(WORD)?, Int(0));
            Ok(())
        }
    }
}
word_case!(add, "ADD", 9, 7, 2);
word_case!(subtract, "SUB", 5, 7, 2);
word_case!(multiply, "MUL", 14, 7, 2);
word_case!(divide, "DIV", 3, 7, 2);
word_case!(remainder, "MOD", 1, 7, 2);
word_case!(negate, "NEG", -7, 7);
word_case!(absolute, "ABS", 7, -7);
word_case!(copy, "MOVE", 7, 7);
word_case!(and, "AND", 2, 6, 3);
word_case!(or, "OR", 7, 6, 3);
word_case!(xor, "XOR", 5, 6, 3);
word_case!(not, "NOT", -7, 6);
word_case!(shift_left, "SHL", 24, 6, 2);
word_case!(shift_right, "SHR", 3, 6, 1);
word_case!(rotate_left, "ROL", 3, -32767, 1);
word_case!(rotate_right, "ROR", -32767, 3, 1);

#[test]
fn comparisons_are_gated_by_input_power() -> Result<(), Error> {
    for (name, expected) in [
        ("EQ", [false, true, false]),
        ("NE", [true, false, true]),
        ("LT", [true, false, false]),
        ("LE", [true, true, false]),
        ("GT", [false, false, true]),
        ("GE", [false, true, true]),
    ] {
        for (a, want) in [-1, 0, 1].into_iter().zip(expected) {
            let args = [Literal(Int(a)), Literal(Int(0))];
            assert_eq!(evaluate(name, &args, true)?.0, want, "{name}");
            assert!(!evaluate(name, &args, false)?.0, "{name}");
        }
    }
    Ok(())
}

#[test]
fn contacts_remember_edges_without_continuity() -> Result<(), Error> {
    for (name, expected) in [
        ("NO", [false, false, true, false]),
        ("NC", [true, false, false, true]),
        ("P", [false, false, false, false]),
        ("N", [false, false, false, true]),
    ] {
        let mut read = Registry::standard().create(name, &[Ref(MARK)])?;
        let mut image = memory();
        for ((value, power), want) in [(false, true), (true, false), (true, true), (false, true)]
            .into_iter()
            .zip(expected)
        {
            image.write(MARK, Bool(value))?;
            assert_eq!(
                read.execute(&mut context(&mut image), power)?,
                want,
                "{name}"
            );
        }
        read.restart(true);
        image.write(MARK, Bool(true))?;
        assert_eq!(
            read.execute(&mut context(&mut image), true)?,
            matches!(name, "NO" | "P")
        );
    }
    Ok(())
}

#[test]
fn coils_preserve_power_and_latches_resolve_simultaneous_inputs() -> Result<(), Error> {
    for (name, initial, expected) in [
        ("COIL", false, [true, false]),
        ("NOT_COIL", true, [false, true]),
        ("SET", false, [true, true]),
        ("RESET", true, [false, false]),
    ] {
        let mut coil = Registry::standard().create(name, &[Ref(MARK)])?;
        let mut image = memory();
        image.write(MARK, Bool(initial))?;
        for (power, want) in [true, false].into_iter().zip(expected) {
            assert_eq!(coil.execute(&mut context(&mut image), power)?, power);
            assert_eq!(image.read(MARK)?, Bool(want), "{name}");
        }
    }
    for (name, want) in [("SR", true), ("RS", false)] {
        let (power, image) = evaluate(name, &[Ref(MARK), Literal(Bool(true))], true)?;
        assert_eq!(power, want);
        assert_eq!(image.read(MARK)?, Bool(want));
    }
    Ok(())
}

#[test]
fn timer_waveforms() -> Result<(), Error> {
    // ms         0 10 20 30 40 50
    let input = [0, 1, 1, 0, 0, 1];
    for (name, wave) in [
        ("TON", [0, 0, 1, 0, 0, 0]),
        ("TOF", [0, 1, 1, 1, 0, 1]),
        ("TP", [0, 1, 0, 0, 0, 1]),
        ("RTO", [0, 0, 1, 1, 1, 1]),
        ("TONR", [0, 0, 1, 1, 1, 1]),
    ] {
        let mut block = Registry::standard().create(name, &[Ref(TIMER), Literal(Time(10))])?;
        let mut image = memory();
        let mut ctx = context(&mut image);
        for (signal, want) in input.into_iter().zip(wave) {
            assert_eq!(block.execute(&mut ctx, signal == 1)?, want == 1, "{name}");
            assert_eq!(ctx.memory.read(TIMER)?, Bool(want == 1));
            ctx.clock.now_ms += ctx.period_ms;
        }
    }
    Ok(())
}

#[test]
fn pulse_timer_holds_elapsed_until_input_falls_and_rearms() -> Result<(), Error> {
    let mut block = Registry::standard().create("TP", &[Ref(TIMER), Literal(Time(30))])?;
    let mut image = memory();
    let mut ctx = context(&mut image);
    let et_address = Address::new(Area::TimerEt, 0);
    for (now, input, want_q, want_et) in [
        (0, true, true, 0),
        (10, true, true, 10),
        (20, true, true, 20),
        (30, true, false, 30),
        (40, true, false, 30),
        (50, false, false, 0),
        (60, true, true, 0),
        (70, false, true, 10),
        (100, false, false, 0),
    ] {
        ctx.clock.now_ms = now;
        assert_eq!(block.execute(&mut ctx, input)?, want_q, "Q at {now} ms");
        assert_eq!(
            ctx.memory.read(et_address)?,
            Time(want_et),
            "ET at {now} ms"
        );
    }
    Ok(())
}

#[test]
fn pulse_timer_edge_on_expiry_starts_a_new_pulse() -> Result<(), Error> {
    let mut block = Registry::standard().create("TP", &[Ref(TIMER), Literal(Time(25))])?;
    let mut image = memory();
    let mut ctx = context(&mut image);
    let et_address = Address::new(Area::TimerEt, 0);
    let mut trace = Vec::new();
    for (index, input) in [true, false, false, true, true, false, false]
        .into_iter()
        .enumerate()
    {
        ctx.clock.now_ms = index as u64 * 10;
        let q = block.execute(&mut ctx, input)?;
        let et = match ctx.memory.read(et_address)? {
            Time(ms) => ms,
            other => return Err(Error::Invalid(format!("ET inesperado: {other:?}"))),
        };
        trace.push((q, et));
    }
    assert_eq!(
        trace,
        vec![
            (true, 0),
            (true, 10),
            (true, 20),
            (true, 0),
            (true, 10),
            (true, 20),
            (false, 0)
        ]
    );
    Ok(())
}

#[test]
fn pulse_timer_reset_does_not_create_rising_edge() -> Result<(), Error> {
    let mut block =
        Registry::standard().create("TP", &[Ref(TIMER), Literal(Time(30)), Ref(MARK)])?;
    let mut image = memory();
    let mut ctx = context(&mut image);
    let et_address = Address::new(Area::TimerEt, 0);
    for (now, input, reset, want_q) in [
        (0, true, false, true),
        (10, true, true, false),
        (20, true, false, false),
        (30, false, false, false),
        (40, true, false, true),
    ] {
        ctx.clock.now_ms = now;
        ctx.memory.write(MARK, Bool(reset))?;
        assert_eq!(block.execute(&mut ctx, input)?, want_q, "Q at {now} ms");
    }
    assert_eq!(ctx.memory.read(et_address)?, Time(0));
    Ok(())
}

#[test]
fn pulse_timer_with_zero_preset_never_energizes() -> Result<(), Error> {
    let mut block = Registry::standard().create("TP", &[Ref(TIMER), Literal(Time(0))])?;
    let mut image = memory();
    let mut ctx = context(&mut image);
    for now in [0, 10] {
        ctx.clock.now_ms = now;
        assert!(!block.execute(&mut ctx, true)?);
        assert_eq!(ctx.memory.read(TIMER)?, Bool(false));
    }
    Ok(())
}

#[test]
fn pulse_timer_after_expiry_shows_current_preset_without_reenergizing() -> Result<(), Error> {
    let args = [Ref(TIMER), Ref(PRESET), Ref(MARK)];
    let mut block = Registry::standard().create("TP", &args)?;
    let mut image = memory();
    let mut ctx = context(&mut image);
    let et_address = Address::new(Area::TimerEt, 0);
    ctx.memory.write(PRESET, Time(100))?;
    for (now, input, reset, pt, want_q, want_et) in [
        (0, true, false, 100, true, 0),
        (50, true, false, 100, true, 50),
        (100, true, false, 100, false, 100),
        (110, true, false, 50, false, 50),
        (120, true, false, 300, false, 300),
        (130, true, false, 150, false, 150),
        (140, true, true, 150, false, 0),
        (150, true, false, 150, false, 0),
        (160, true, false, 150, false, 0),
        (170, false, false, 150, false, 0),
        (180, true, false, 150, true, 0),
    ] {
        ctx.clock.now_ms = now;
        ctx.memory.write(PRESET, Time(pt))?;
        ctx.memory.write(MARK, Bool(reset))?;
        assert_eq!(
            block.execute(&mut ctx, input)?,
            want_q,
            "Q at {now} ms with PT {pt} ms"
        );
        assert_eq!(
            ctx.memory.read(et_address)?,
            Time(want_et),
            "ET at {now} ms with PT {pt} ms"
        );
    }
    // The held-after-expiry flag survives a PLC snapshot.
    ctx.clock.now_ms = 190;
    ctx.memory.write(PRESET, Time(100))?;
    ctx.memory.write(MARK, Bool(false))?;
    assert!(block.execute(&mut ctx, true)?);
    ctx.clock.now_ms = 290;
    assert!(!block.execute(&mut ctx, true)?);
    let state = block
        .snapshot()
        .ok_or_else(|| Error::Invalid("TP deve guardar estado".into()))?;
    let mut restored = Registry::standard().create("TP", &args)?;
    restored.restore(Some(&state))?;
    ctx.clock.now_ms = 300;
    ctx.memory.write(PRESET, Time(40))?;
    assert!(!restored.execute(&mut ctx, true)?);
    assert_eq!(ctx.memory.read(et_address)?, Time(40));
    ctx.memory.write(PRESET, Time(250))?;
    assert!(!restored.execute(&mut ctx, true)?);
    assert_eq!(ctx.memory.read(et_address)?, Time(250));
    Ok(())
}

#[test]
fn counter_waveforms() -> Result<(), Error> {
    // scan       1  2  3  4  5
    let input = [0, 1, 1, 0, 1];
    let aux = [1, 0, 0, 1, 0];
    for (name, counts) in [
        ("CTU", [0, 1, 1, 0, 1]),
        ("CTD", [2, 1, 1, 2, 1]),
        ("CTUD", [-1, 0, 0, -1, 0]),
    ] {
        let mut block =
            Registry::standard().create(name, &[Ref(COUNT), Literal(Int(2)), Ref(MARK)])?;
        let mut image = memory();
        for ((bit, extra), want) in input.into_iter().zip(aux).zip(counts) {
            image.write(MARK, Bool(extra == 1))?;
            block.execute(&mut context(&mut image), bit == 1)?;
            assert_eq!(
                image.read(Address::new(Area::CounterCv, 0))?,
                Int(want),
                "{name}"
            );
        }
    }
    Ok(())
}

#[test]
fn scaling_and_pid_units() -> Result<(), Error> {
    let args = [
        Literal(Int(20)),
        Literal(Int(30)),
        Literal(Int(60)),
        Ref(FLOAT),
    ];
    assert_eq!(evaluate("NORM_X", &args, true)?.1.read(FLOAT)?, Real(0.25));
    let args = [
        Literal(Int(20)),
        Literal(Real(0.25)),
        Literal(Int(60)),
        Ref(WORD),
    ];
    assert_eq!(evaluate("SCALE_X", &args, true)?.1.read(WORD)?, Int(30));
    let args = [
        Literal(Real(12.0)),
        Literal(Real(10.0)),
        Literal(Real(2.0)),
        Literal(Real(50.0)),
        Literal(Real(0.0)),
        Literal(Bool(true)),
        Literal(Real(0.0)),
        Ref(FLOAT),
    ];
    assert_eq!(evaluate("PID", &args, true)?.1.read(FLOAT)?, Real(5.0));
    Ok(())
}

#[test]
fn scale_x_checks_overflow_after_rounding() -> Result<(), Error> {
    for (input, want, overflow) in [
        (1.00001, 32767, false),
        (1.00002, 32767, true),
        (-1.00006, -32768, true),
    ] {
        let args = [
            Literal(Int(0)),
            Literal(Real(input)),
            Literal(Int(32767)),
            Ref(WORD),
        ];
        let (_, image) = evaluate("SCALE_X", &args, true)?;
        assert_eq!(image.read(WORD)?, Int(want), "input {input}");
        assert_eq!(
            image.read(crate::OVERFLOW)?,
            Bool(overflow),
            "overflow for {input}"
        );
    }
    Ok(())
}

#[test]
fn control_instructions_only_branch_with_continuity() -> Result<(), Error> {
    for (op, args, flow) in [
        ("JMP", vec![Target(9)], Flow::Jump(9)),
        ("LABEL", vec![], Flow::Next),
        ("CALL", vec![Target(1)], Flow::Call(1)),
        ("RET", vec![], Flow::Return),
    ] {
        let mut block = Registry::standard().create(op, &args)?;
        let mut image = memory();
        let mut ctx = context(&mut image);
        block.execute(&mut ctx, false)?;
        assert_eq!(ctx.flow, Flow::Next);
        block.execute(&mut ctx, true)?;
        assert_eq!(ctx.flow, flow);
    }
    Ok(())
}
