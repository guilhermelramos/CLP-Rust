//! Achado confirmado na rodada 23: mensagem enganosa para tag não declarada.
//!
//! Quando o programa usa um nome como `START` que não está na tabela de tags e também não é
//! um endereço do perfil, `resolve_scalar_with` caía em `profile.address(token)` e o erro
//! dizia que o *endereço* era inválido ou estava fora da faixa. Corrigido em T-56: a
//! mensagem agora diz que a tag não foi declarada e sugere declará-la.
use clp_ladder::{Severity, diagnose};
use clp_scenario::Project;
use std::error::Error;

type TestResult = Result<(), Box<dyn Error>>;

#[test]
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
