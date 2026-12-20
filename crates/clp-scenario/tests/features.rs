use clp_scenario::features::{all, find};
use std::collections::BTreeSet;

#[test]
fn every_feature_card_is_complete_and_unique() -> clp_scenario::Result<()> {
    let cards = all()?;
    assert!(
        cards.len() >= 83,
        "expected at least one card per toolbar button and menu command, got {}",
        cards.len()
    );
    let mut ids = BTreeSet::new();
    for card in cards {
        assert!(ids.insert(card.id.as_str()), "duplicate id {}", card.id);
        assert!(!card.name.trim().is_empty());
        assert!(!card.category.trim().is_empty());
        assert!(!card.summary.trim().is_empty());
        assert!(!card.inputs.is_empty(), "{}: missing inputs", card.id);
        assert!(!card.outputs.is_empty(), "{}: missing outputs", card.id);
        assert!(
            card.common_errors.len() >= 2,
            "{}: needs at least two common errors",
            card.id
        );
        if let Some(example) = &card.example {
            assert!(example.program.trim().len() > 2);
        }
    }
    Ok(())
}

#[test]
fn feature_card_lookup_covers_toolbar_and_menu_cards() -> clp_scenario::Result<()> {
    for id in [
        "novo_projeto",
        "abrir_projeto",
        "salvar_projeto",
        "desfazer",
        "refazer",
        "executar",
        "parar",
        "modo_program",
        "pausar",
        "retomar",
        "passo_scan",
        "ponto_parada",
        "fases_scan",
        "velocidade",
        "tempo_virtual",
        "tema",
        "planta_ampliada",
        "painel_tags",
        "painel_observacao_forca",
        "restaurar_layout",
        "validar_compilar",
        "liberar_forcas",
        "modo_online_offline",
        "comparar_online",
        "painel_alarmes",
        "diagnosticos",
        "colecao_cartas",
        "paleta_comandos",
    ] {
        assert!(find(id)?.is_some(), "missing feature card for {id:?}");
    }
    assert!(find("NAO_EXISTE")?.is_none());
    Ok(())
}
