//! Achado confirmado na rodada 23: mensagem enganosa para tag não declarada.
//!
//! Quando o programa usa um nome como `START` que não está na tabela de tags e também não é
//! um endereço do perfil, `resolve_scalar_with` cai em `profile.address(token)` e o erro diz
//! que o *endereço* é inválido ou está fora da faixa. Para um aluno, a causa é a tag não
//! declarada, e a mensagem deveria dizer isso. Fica `#[ignore]` até a correção entrar;
//! rode com `cargo test -p clp-scenario --test tester_round23_findings -- --ignored`.
use clp_ladder::{Severity, diagnose};
use clp_scenario::Project;
use std::error::Error;

type TestResult = Result<(), Box<dyn Error>>;

#[test]
#[ignore = "T-56: tag não declarada recebe mensagem de endereço fora da faixa, sem dizer que falta declarar a tag"]
fn undeclared_tag_must_say_so() -> TestResult {
    let project = Project::free("Erros de compilacao", "siemens")?;
    assert!(project.tags.is_empty());
    let program = "NO(I0.0) COIL(Q0.0)\nNO(START) COIL(Q0.1)".parse()?;
    let errors: Vec<_> = diagnose(&program, &project.profile, &project.tags)
        .into_iter()
        .filter(|issue| issue.severity == Severity::Error)
        .collect();

    assert_eq!(errors.len(), 1, "esperado um erro: {errors:?}");
    assert_eq!(errors[0].rung, Some(1), "o erro deve apontar a rede 2");
    let message = errors[0].message.to_ascii_lowercase();
    assert!(
        message.contains("start") && message.contains("declarad"),
        "T-56: a mensagem deve dizer que a tag START não foi declarada; veio: {}",
        errors[0].message
    );
    Ok(())
}
