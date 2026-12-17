//! Achado confirmado na rodada 21: SCALE_X e NORM_X com limites invertidos ou iguais.
//!
//! A Siemens documenta ENO = 0 quando MIN >= MAX em SCALE_X e NORM_X. No simulador, o valor
//! lógico devolvido por `Instruction::execute` é o ENO (é o que `LIMIT` já faz: com limites
//! invertidos devolve `false`). Aqui os dois blocos devolvem `true` e ainda escrevem um valor
//! calculado a partir de uma faixa inválida.
//!
//! Fica `#[ignore]` até a correção entrar; rode com:
//! `cargo test -p clp-core --test tester_round21_findings -- --ignored`.
use clp_core::{
    Address, Area, Clock, Context, Error, Flow, Layout, Memory, Operand, Registry, Value,
};

fn context(mem: &mut Memory) -> Context<'_> {
    Context {
        memory: mem,
        clock: Clock::default(),
        period_ms: 10,
        resolution_ms: 1,
        flow: Flow::Next,
    }
}

fn layout() -> Layout {
    Layout {
        inputs: 1,
        outputs: 1,
        markers: 1,
        analog_inputs: 1,
        analog_outputs: 1,
        words: 2,
        dwords: 1,
        reals: 2,
        times: 1,
        timers: 1,
        counters: 1,
    }
}

fn eno(name: &str, args: &[Operand]) -> Result<bool, Error> {
    let mut block = Registry::standard().create(name, args)?;
    let mut image = Memory::new(&layout());
    block.execute(&mut context(&mut image), true)
}

/// T-54: MIN >= MAX é erro de parâmetro em SCALE_X/NORM_X (ENO = 0), não uma faixa ao contrário.
#[test]
#[ignore = "T-54: SCALE_X/NORM_X devolvem ENO=1 com MIN>=MAX, contradizendo a norma e a Siemens"]
fn inverted_or_equal_limits_must_clear_eno() -> Result<(), Error> {
    let word = Address::new(Area::Word, 0);
    let real = Address::new(Area::Real, 0);
    let cases = [
        (
            "SCALE_X invertida",
            "SCALE_X",
            &[
                Operand::Literal(Value::Int(10)),
                Operand::Literal(Value::Real(0.5)),
                Operand::Literal(Value::Int(0)),
                Operand::Ref(word),
            ][..],
        ),
        (
            "SCALE_X igual",
            "SCALE_X",
            &[
                Operand::Literal(Value::Int(5)),
                Operand::Literal(Value::Real(0.5)),
                Operand::Literal(Value::Int(5)),
                Operand::Ref(word),
            ][..],
        ),
        (
            "NORM_X invertida",
            "NORM_X",
            &[
                Operand::Literal(Value::Int(10)),
                Operand::Literal(Value::Int(5)),
                Operand::Literal(Value::Int(0)),
                Operand::Ref(real),
            ][..],
        ),
    ];
    let mut failures = Vec::new();
    for (label, name, args) in cases {
        if eno(name, args)? {
            failures.push(label);
        }
    }
    assert!(
        failures.is_empty(),
        "T-54: com MIN>=MAX o ENO deve ser 0; ENO=1 em: {}",
        failures.join(", ")
    );
    Ok(())
}
