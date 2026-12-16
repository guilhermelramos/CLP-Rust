//! Findings from CLP-Tester round 7, kept ignored until the owners fix them.
//! Run with `cargo test -p clp-ladder --test tester_round7_findings -- --ignored`.
use clp_ladder::{Diagram, Tags, compile, diagnose_with_udts};
use clp_profiles::Profile;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// T-25: The FB card says "O bloco precisa de pelo menos um parâmetro" and lists declaring an FB
/// with no parameter as a common error, but `FB(F)` plus `USE(U,F)` compiles and runs.
#[test]
#[ignore = "T-25: compilador aceita FB sem nenhum parâmetro, contra a carta FB"]
fn function_block_requires_at_least_one_parameter() -> Result<()> {
    let profile = Profile::builtin("iec")?;
    let source = "USE(U,F)\nFB(F)\nNO(%IX0.0) COIL(%QX0.0)\nEND()";
    let diagram: Diagram = source.parse()?;
    let compiled = compile(&diagram, &profile, &Tags::new());
    assert!(
        compiled.is_err(),
        "T-25: FB(F) sem pinos foi aceito e gerou {} redes; a carta FB exige pelo menos um parâmetro",
        compiled.map_or(0, |program| program.program.networks.len())
    );
    Ok(())
}

/// T-26: FB bodies that are never instantiated skip compilation and diagnostics completely, so
/// forbidden constructs (USE inside an FB), type errors and duplicate labels pass with zero
/// networks and no diagnostic, even though instantiating the same block fails.
#[test]
#[ignore = "T-26: corpos de FB nunca instanciados não são validados (USE dentro de FB, ADD inválido e LABEL duplicado passam com Erros 0)"]
fn unused_function_blocks_are_validated_like_used_ones() -> Result<()> {
    let profile = Profile::builtin("iec")?;
    let tags = Tags::new();
    let cases = [
        (
            "USE dentro de FB",
            "FB(Outer, A)\nUSE(I, Inner, A)\nEND()\nFB(Inner, X)\nNO(X) COIL(%QX0.0)\nEND()",
        ),
        (
            "operando de tipo errado",
            "FB(Bad, In)\nADD(In, 1.0, %QX0.0)\nEND()",
        ),
        ("rótulo duplicado", "FB(Dup, A)\nLABEL(X)\nLABEL(X)\nEND()"),
    ];
    let mut accepted = Vec::new();
    for (label, source) in cases {
        let diagram: Diagram = source.parse()?;
        let diagnostics = diagnose_with_udts(&diagram, &profile, &tags, &Default::default());
        let errors = diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity == clp_ladder::Severity::Error)
            .count();
        if compile(&diagram, &profile, &tags).is_ok() && errors == 0 {
            accepted.push(label);
        }
    }
    assert!(
        accepted.is_empty(),
        "T-26: declarações de FB nunca usadas passaram sem erro de compilação nem diagnóstico: {accepted:?}"
    );
    Ok(())
}
