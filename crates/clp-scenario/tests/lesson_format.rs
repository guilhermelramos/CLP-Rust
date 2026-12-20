//! F5 lesson TOML format: catalog coverage, parity with legacy content and
//! the declarative step compiler.
use clp_plant::{ContactForm, Direction};
use clp_profiles::Profile;
use clp_scenario::challenge::CHALLENGES;
use clp_scenario::lesson::{self, LessonCategory, LessonLanguage, LessonSpec, PhysicalContact};
use clp_scenario::tours::all_mini_lessons;
use clp_scenario::{Action, AlarmPriority, Event, LESSONS, Project, Scenario, verify};
use std::collections::BTreeSet;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn guided_spec(id: &str) -> Result<LessonSpec> {
    let bundled = lesson::find(id).ok_or_else(|| format!("aula {id} ausente"))?;
    assert_eq!(bundled.category, LessonCategory::Guided);
    Ok(bundled.spec()?)
}

fn challenge_spec(id: &str) -> Result<LessonSpec> {
    let bundled = lesson::find(id).ok_or_else(|| format!("desafio {id} ausente"))?;
    assert_eq!(bundled.category, LessonCategory::Challenge);
    Ok(bundled.spec()?)
}

fn mini_id(plant: &str) -> String {
    format!("mini_{plant}")
}

fn challenge_profile(base: Option<&str>) -> Result<String> {
    match base {
        Some(id) => {
            let lesson = LESSONS
                .iter()
                .find(|lesson| lesson.id == id)
                .ok_or_else(|| format!("aula base {id} ausente"))?;
            Ok(Scenario::parse(lesson.scenario)?.profile)
        }
        None => Ok("iec".into()),
    }
}

fn run_compiled_on(project: &Project, test: &lesson::TestScenario) -> Result<bool> {
    let compiled = test.compile(project)?;
    let mut candidate = project.clone();
    candidate.scenarios[0].name = test.nome.clone();
    candidate.scenarios[0].description = test.falha_msg.clone();
    candidate.scenarios[0].duration_ms = compiled.duration_ms;
    candidate.scenarios[0].events = compiled.events;
    candidate.scenarios[0].assertions = compiled.assertions;
    Ok(verify(&candidate)?.passed())
}

#[test]
fn catalog_converts_every_existing_lesson_challenge_and_mini_lesson() -> Result {
    assert_eq!(lesson::GUIDED_LESSONS.len(), LESSONS.len());
    assert_eq!(lesson::CHALLENGE_LESSONS.len(), CHALLENGES.len());
    assert_eq!(lesson::MINI_LESSONS.len(), all_mini_lessons()?.len());
    assert_eq!(
        lesson::all().count(),
        lesson::TRACK_LESSONS.len() + LESSONS.len() + CHALLENGES.len() + all_mini_lessons()?.len()
    );

    let mut ids = BTreeSet::new();
    for bundled in lesson::all() {
        assert!(ids.insert(bundled.id), "id repetido {}", bundled.id);
        let spec = bundled.spec()?;
        assert_eq!(spec.meta.id, bundled.id);
        assert!(!spec.meta.title.trim().is_empty(), "{}", bundled.id);
        assert!(!spec.meta.objective.trim().is_empty(), "{}", bundled.id);
        assert!(!spec.bornes.is_empty(), "{}", bundled.id);
        assert!(!spec.cenarios_teste.is_empty(), "{}", bundled.id);
        for test in &spec.cenarios_teste {
            assert!(!test.falha_msg.trim().is_empty(), "{}", bundled.id);
            assert!(!test.passos.is_empty(), "{}", bundled.id);
            let compiled = test.compile(&spec.starter()?)?;
            assert!(!compiled.assertions.is_empty(), "{}", bundled.id);
        }
        let starter = spec.starter()?;
        let solution = spec.solution()?;
        assert_eq!(starter.panel.is_some(), spec.meta.planta == "free");
        assert_eq!(solution.panel.is_some(), spec.meta.planta == "free");
        assert_eq!(
            spec.profile()?,
            Profile::builtin(&spec.meta.default_profile)?
        );
    }
    Ok(())
}

#[test]
fn guided_lessons_keep_programs_wiring_tags_and_tests() -> Result {
    for legacy in LESSONS {
        let spec = guided_spec(legacy.id)?;
        let scenario = Scenario::parse(legacy.scenario)?;
        let original = legacy.project()?;
        let starter = spec.starter()?;
        assert_eq!(spec.meta.title, scenario.name, "{}", legacy.id);
        assert_eq!(spec.meta.objective, scenario.description, "{}", legacy.id);
        assert_eq!(spec.meta.default_profile, scenario.profile, "{}", legacy.id);
        assert_eq!(spec.meta.planta, scenario.plant, "{}", legacy.id);
        assert_eq!(spec.meta.linguagem, LessonLanguage::Ladder);
        assert_eq!(starter.program, original.program, "{}", legacy.id);
        assert_eq!(starter.tags, original.tags, "{}", legacy.id);
        assert_eq!(starter.wiring, original.wiring, "{}", legacy.id);
        assert_eq!(starter.panel, original.panel, "{}", legacy.id);
        assert_eq!(starter.alarms, scenario.alarms, "{}", legacy.id);
        assert_eq!(spec.solution()?.alarms, scenario.alarms, "{}", legacy.id);
        assert_eq!(starter.scenarios[0].seed, scenario.seed, "{}", legacy.id);
        assert_eq!(
            starter.scenarios[0].scan_ms, scenario.scan_ms,
            "{}",
            legacy.id
        );
        assert_eq!(
            starter.scenarios[0].step_ms, scenario.step_ms,
            "{}",
            legacy.id
        );
        assert_eq!(
            starter.scenarios[0].variation, scenario.variation,
            "{}",
            legacy.id
        );
        assert_eq!(spec.solution()?.program, original.program, "{}", legacy.id);
        assert_eq!(spec.cenarios_teste.len(), 1, "{}", legacy.id);
        let test = &spec.cenarios_teste[0];
        assert_eq!(test.nome, scenario.name, "{}", legacy.id);
        assert_eq!(test.falha_msg, scenario.description, "{}", legacy.id);
        assert_eq!(test.duracao_ms, Some(scenario.duration_ms), "{}", legacy.id);
        let compiled = test.compile(&starter)?;
        assert_eq!(compiled.events, scenario.events, "{}", legacy.id);
        assert_eq!(compiled.assertions, scenario.assertions, "{}", legacy.id);
        assert_eq!(compiled.duration_ms, scenario.duration_ms, "{}", legacy.id);
        assert!(
            run_compiled_on(&starter, test)?,
            "a solução da aula {} não passa",
            legacy.id
        );
    }
    Ok(())
}

#[test]
fn converted_challenges_keep_devices_hints_requirements_and_solution() -> Result {
    for challenge in CHALLENGES {
        let spec = challenge.spec()?;
        let lesson_spec = challenge_spec(challenge.id)?;
        assert_eq!(lesson_spec.meta.title, spec.title, "{}", challenge.id);
        assert_eq!(
            lesson_spec.meta.objective, spec.statement,
            "{}",
            challenge.id
        );
        assert_eq!(
            lesson_spec.cenarios_teste.len(),
            spec.requirements.len(),
            "{}",
            challenge.id
        );
        let profile_id = challenge_profile(spec.base.as_deref())?;
        assert_eq!(
            lesson_spec.meta.default_profile, profile_id,
            "{}",
            challenge.id
        );
        let legacy_starter = challenge.starter(&profile_id)?;
        let starter = lesson_spec.starter()?;
        assert_eq!(starter.program.rungs.len(), 0, "{}", challenge.id);
        assert_eq!(starter.tags, legacy_starter.tags, "{}", challenge.id);
        assert_eq!(starter.wiring, legacy_starter.wiring, "{}", challenge.id);
        assert_eq!(starter.panel, legacy_starter.panel, "{}", challenge.id);
        assert_eq!(
            starter.scenarios[0].plant, legacy_starter.scenarios[0].plant,
            "{}",
            challenge.id
        );

        let legacy_solution = challenge.solution(&profile_id)?;
        let solution = lesson_spec.solution()?;
        assert_eq!(solution.tags, legacy_solution.tags, "{}", challenge.id);
        assert_eq!(solution.wiring, legacy_solution.wiring, "{}", challenge.id);
        assert_eq!(solution.panel, legacy_solution.panel, "{}", challenge.id);
        assert!(!solution.program.rungs.is_empty(), "{}", challenge.id);

        for (test, requirement) in lesson_spec.cenarios_teste.iter().zip(&spec.requirements) {
            assert_eq!(test.nome, requirement.text, "{}", challenge.id);
            assert_eq!(test.falha_msg, requirement.text, "{}", challenge.id);
            assert_eq!(test.dicas, requirement.hints, "{}", challenge.id);
            assert_eq!(
                test.duracao_ms,
                Some(requirement.duration_ms),
                "{}",
                challenge.id
            );
            let compiled = test.compile(&solution)?;
            assert_eq!(compiled.events, requirement.events, "{}", challenge.id);
            assert_eq!(
                compiled.assertions, requirement.assertions,
                "{}",
                challenge.id
            );
            assert!(
                run_compiled_on(&solution, test)?,
                "a solução do desafio {} não passa em '{}'",
                challenge.id,
                test.nome
            );
        }
        let broken = starter.clone();
        let mut blank_passes = true;
        for test in &lesson_spec.cenarios_teste {
            blank_passes &= run_compiled_on(&broken, test)?;
        }
        assert!(
            !blank_passes,
            "programa em branco do desafio {} não deveria resolver todos os requisitos",
            challenge.id
        );
    }
    Ok(())
}

#[test]
fn converted_mini_lessons_keep_tour_text_roles_and_linked_lesson() -> Result {
    for mini in all_mini_lessons()? {
        let id = mini_id(&mini.plant);
        let bundled = lesson::find(&id).ok_or_else(|| format!("mini-aula {id} ausente"))?;
        assert_eq!(bundled.category, LessonCategory::Mini);
        let spec = bundled.spec()?;
        assert_eq!(spec.meta.title, mini.title, "{id}");
        assert_eq!(spec.meta.objective, mini.goal, "{id}");
        assert_eq!(spec.meta.default_profile, {
            let lesson = LESSONS
                .iter()
                .find(|lesson| lesson.id == mini.lesson_id)
                .ok_or("aula relacionada")?;
            Scenario::parse(lesson.scenario)?.profile
        });
        assert_eq!(spec.meta.planta, mini.plant, "{id}");
        assert_eq!(spec.meta.duracao.as_deref(), Some(mini.duration.as_str()));
        assert_eq!(
            spec.meta.related_lesson.as_deref(),
            Some(mini.lesson_id.as_str())
        );
        assert_eq!(spec.teoria.resumo, mini.machine, "{id}");
        assert_eq!(spec.teoria.dicas, vec![mini.challenge.hint.clone()]);
        let challenge = spec
            .desafio_pratico
            .as_ref()
            .ok_or_else(|| format!("{id}: desafio prático ausente"))?;
        assert_eq!(challenge.titulo, mini.challenge.title);
        assert_eq!(challenge.enunciado, mini.challenge.prompt);
        assert_eq!(challenge.dica, mini.challenge.hint);
        assert_eq!(challenge.alvo, mini.challenge.target);

        for note in &mini.sensors {
            assert!(
                spec.bornes.iter().any(|borne| {
                    borne.simbolo.as_deref() == Some(note.tag.as_str())
                        && borne.papel.as_deref() == Some(note.role.as_str())
                        && borne.entrada.as_deref() == Some(note.address.as_str())
                }),
                "{id}: sensor {} não preservado",
                note.tag
            );
        }
        for note in &mini.actuators {
            assert!(
                spec.bornes.iter().any(|borne| {
                    borne.simbolo.as_deref() == Some(note.tag.as_str())
                        && borne.papel.as_deref() == Some(note.role.as_str())
                        && borne.saida.as_deref() == Some(note.address.as_str())
                }),
                "{id}: atuador {} não preservado",
                note.tag
            );
        }

        let lesson = LESSONS
            .iter()
            .find(|lesson| lesson.id == mini.lesson_id)
            .ok_or("aula relacionada")?;
        let scenario = Scenario::parse(lesson.scenario)?;
        let project = lesson.project()?;
        let solution = spec.solution()?;
        assert_eq!(solution.tags, project.tags, "{id}");
        assert_eq!(solution.wiring, project.wiring, "{id}");
        assert_eq!(solution.program, project.program, "{id}");
        let test = &spec.cenarios_teste[0];
        let compiled = test.compile(&solution)?;
        assert_eq!(compiled.events, scenario.events, "{id}");
        assert_eq!(compiled.assertions, scenario.assertions, "{id}");
        assert_eq!(compiled.duration_ms, scenario.duration_ms, "{id}");
        assert!(run_compiled_on(&solution, test)?, "{id}");
    }
    Ok(())
}

#[test]
fn alarm_lessons_declare_alarms_and_ack_steps_while_old_lessons_still_parse() -> Result {
    let source = r#"
[meta]
id = "aula_alarmes"
titulo = "Aula com alarmes"
objetivo = "Reconhecer um alarme e reconhecer todos."
marca_padrao = "iec"
planta = "free"
linguagem = "ladder"

[[bornes]]
porta = "botao"
simbolo = "BOTAO"
tipo = "pulsante"
contato_fisico = "NA"

[[bornes]]
porta = "lampada"
simbolo = "LAMPADA"
tipo = "lampada"

[[alarmes]]
nome = "Botão travado"
mensagem = "Botão ficou acionado"
prioridade = "critica"
tag = "BOTAO"

[[cenarios_teste]]
nome = "Reconhece um e depois todos"
falha_msg = "O alarme deve reconhecer e normalizar."
duracao_ms = 300
passos = [
  { acao = "set", alvo = "botao", valor = true },
  { acao = "avancar_tempo", ms = 50 },
  { assercao = "expressao", expr = 'alarm["Botão travado"].active && alarm["Botão travado"].unacknowledged && alarms.active == 1', tipo = "at", em_ms = 50 },
  { acao = "avancar_tempo", ms = 10 },
  { acao = "reconhecer", alvo = "Botão travado" },
  { assercao = "expressao", expr = 'alarm["Botão travado"].active && !alarm["Botão travado"].unacknowledged && alarms.unacknowledged == 0', tipo = "at", em_ms = 80 },
  { acao = "avancar_tempo", ms = 30 },
  { acao = "set", alvo = "botao", valor = false },
  { acao = "avancar_tempo", ms = 30 },
  { assercao = "expressao", expr = '!alarm["Botão travado"].active && alarms.pending == 0', tipo = "at", em_ms = 140 },
  { acao = "reconhecer_todos" },
]
"#;
    let spec = LessonSpec::parse(source)?;
    assert_eq!(spec.alarmes.len(), 1);
    assert_eq!(spec.alarmes[0].priority, AlarmPriority::Critical);
    let starter = spec.starter()?;
    assert_eq!(starter.alarms, spec.alarmes);
    let compiled = spec.cenarios_teste[0].compile(&starter)?;
    assert!(
        compiled
            .events
            .iter()
            .any(|event| { event.action == Action::Ack && event.target == "Botão travado" })
    );
    assert!(
        compiled
            .events
            .iter()
            .any(|event| event.action == Action::AckAll)
    );
    let report = spec.validate_solution(&starter)?;
    assert!(report.passed(), "{:?}", report.scenarios);

    let mut bad = spec.clone();
    let ack_step = bad.cenarios_teste[0]
        .passos
        .iter_mut()
        .find(|step| step.acao.as_deref() == Some("reconhecer"))
        .ok_or("passo de reconhecer ausente")?;
    ack_step.alvo = Some("Inexistente".into());
    let error = bad.cenarios_teste[0]
        .compile(&starter)
        .err()
        .ok_or("alarme inexistente aceito no passo")?;
    assert!(error.to_string().contains("não existe"), "{error}");

    let duplicate = source.replace(
        "tag = \"BOTAO\"",
        "tag = \"BOTAO\"\n\n[[alarmes]]\nnome = \"Botão travado\"\nmensagem = \"Outra\"\ntag = \"BOTAO\"",
    );
    assert!(LessonSpec::parse(&duplicate).is_err());

    // Lessons written before the optional `[[alarmes]]` field still parse and build.
    let legacy = guided_spec("panel")?;
    assert!(legacy.alarmes.is_empty());
    assert!(legacy.starter()?.alarms.is_empty());
    Ok(())
}

#[test]
fn plan_style_steps_compile_to_events_and_assertions() -> Result {
    let source = r#"
[meta]
id = "teste_plano"
titulo = "Teste do formato do plano"
objetivo = "Conferir passos no estilo do plano."
nivel = "basico"
marca_padrao = "iec"
planta = "free"
linguagem = "ladder"

[[bornes]]
porta = "botao"
simbolo = "BOTAO"
tipo = "pulsante"
contato_fisico = "NF"

[[bornes]]
porta = "lampada"
simbolo = "LAMPADA"
tipo = "lampada"

[teoria]
resumo = "Um contato NF em repouso fecha o campo."
dicas = ["Dica 1", "Dica 2"]

[[cenarios_teste]]
nome = "Pressionar e soltar"
falha_msg = "A saída deve desligar ao pressionar."
duracao_ms = 500
passos = [
  { acao = "pressionar", alvo = "botao", duracao_ms = 200 },
  { acao = "soltar", alvo = "botao" },
  { acao = "avancar_tempo", ms = 100 },
  { assercao = "saida_igual", alvo = "LAMPADA", esperado = true },
  { assercao = "expressao", expr = "!LAMPADA", tipo = "at", em_ms = 400 },
]
"#;
    let spec = LessonSpec::parse(source)?;
    assert_eq!(spec.hint_levels(), 2);
    assert_eq!(spec.hint(0), Some("Dica 1"));
    assert_eq!(spec.hint(9), Some("Dica 2"));
    let starter = spec.starter()?;
    assert!(starter.panel.is_some());
    let scenario = spec
        .cenarios_teste
        .first()
        .ok_or("cenário de teste ausente")?;
    assert_eq!(scenario.dicas.len(), 0);
    let compiled = scenario.compile(&starter)?;
    assert_eq!(compiled.duration_ms, 500);
    assert_eq!(
        compiled.events,
        vec![
            Event {
                at_ms: 0,
                action: clp_scenario::Action::Set,
                target: "botao".into(),
                value: Some(clp_scenario::Scalar::Boolean(true)),
                fault: None,
            },
            Event {
                at_ms: 200,
                action: clp_scenario::Action::Set,
                target: "botao".into(),
                value: Some(clp_scenario::Scalar::Boolean(false)),
                fault: None,
            },
        ]
    );
    assert_eq!(compiled.assertions.len(), 2);
    assert_eq!(compiled.assertions[0].expr, "LAMPADA == true");
    assert_eq!(compiled.assertions[0].at_ms, Some(300));
    assert_eq!(compiled.assertions[1].expr, "!LAMPADA");
    assert_eq!(compiled.assertions[1].at_ms, Some(400));
    Ok(())
}

#[test]
fn step_fault_by_terminal_address_resolves_to_plant_port() -> Result {
    let mut spec = LessonSpec::parse(
        r#"
[meta]
id = "teste_falha"
titulo = "Falha por endereço"
objetivo = "Injetar fio rompido pelo endereço do borne."
marca_padrao = "iec"
planta = "free"
linguagem = "ladder"

[[bornes]]
porta = "botao"
simbolo = "BOTAO"
tipo = "pulsante"
contato_fisico = "NF"

[[bornes]]
porta = "lampada"
simbolo = "LAMPADA"
tipo = "lampada"

[[cenarios_teste]]
nome = "Fio rompido"
falha_msg = "A entrada deve cair."
duracao_ms = 100
passos = [
  { acao = "injetar_falha", borne = "%IX0.0", falha = "fio_rompido" },
  { acao = "avancar_tempo", ms = 50 },
  { assercao = "expressao", expr = "!port.botao", tipo = "at", em_ms = 50 },
]
"#,
    )?;
    let starter = spec.starter()?;
    let compiled = spec.cenarios_teste[0].compile(&starter)?;
    assert_eq!(compiled.events.len(), 1);
    assert_eq!(compiled.events[0].target, "botao");
    assert_eq!(compiled.events[0].fault, Some(clp_plant::Fault::BrokenWire));

    spec.cenarios_teste[0].passos[0].borne = Some("%IX9.9".into());
    assert!(spec.cenarios_teste[0].compile(&starter).is_err());
    Ok(())
}

#[test]
fn structured_text_lesson_builds_from_starter_and_solution_code() -> Result {
    let source = r#"
[meta]
id = "teste_st"
titulo = "Aula em Texto Estruturado"
objetivo = "Ligar a lâmpada com o botão em ST."
nivel = "avancado"
marca_padrao = "iec"
planta = "free"
linguagem = "st"

[[bornes]]
porta = "botao"
simbolo = "BOTAO"
tipo = "pulsante"
contato_fisico = "NA"

[[bornes]]
porta = "lampada"
simbolo = "LAMPADA"
tipo = "lampada"

[solucao]
formato = "st"
conteudo = "LAMPADA := BOTAO;"

[[cenarios_teste]]
nome = "Botão acende"
falha_msg = "LAMPADA deve seguir BOTAO."
duracao_ms = 100
passos = [
  { acao = "set", alvo = "botao", valor = true },
  { acao = "avancar_tempo", ms = 50 },
  { assercao = "expressao", expr = "port.lampada", tipo = "at", em_ms = 50 },
]
"#;
    let spec = LessonSpec::parse(source)?;
    let starter = spec.starter()?;
    assert_eq!(starter.st, None);
    let solution = spec.solution()?;
    assert_eq!(solution.st.as_deref(), Some("LAMPADA := BOTAO;"));
    assert!(run_compiled_on(&solution, &spec.cenarios_teste[0])?);
    assert!(!run_compiled_on(&starter, &spec.cenarios_teste[0])?);
    Ok(())
}

#[test]
fn invalid_lessons_are_rejected_with_clear_errors() -> Result {
    let valid = r#"
[meta]
id = "erro_teste"
titulo = "Teste"
objetivo = "Objetivo"
marca_padrao = "iec"
planta = "free"
linguagem = "ladder"

[[bornes]]
porta = "botao"
tipo = "pulsante"

[[cenarios_teste]]
nome = "Cenário"
falha_msg = "Falha"
duracao_ms = 100
passos = [
  { acao = "pressionar", alvo = "botao" },
  { assercao = "expressao", expr = "port.botao", tipo = "at", em_ms = 50 },
]
"#;
    assert!(LessonSpec::parse(valid).is_ok());

    let missing_failure = valid.replace("falha_msg = \"Falha\"\n", "");
    let error = LessonSpec::parse(&missing_failure)
        .err()
        .ok_or("falta de falha_msg aceita")?;
    assert!(error.to_string().contains("falha_msg"), "{error}");

    let no_assertion = valid.replace(
        "  { assercao = \"expressao\", expr = \"port.botao\", tipo = \"at\", em_ms = 50 },\n",
        "",
    );
    let error = LessonSpec::parse(&no_assertion)
        .err()
        .ok_or("cenário sem asserção aceito")?;
    assert!(error.to_string().contains("asserção"), "{error}");

    let bad_action = valid.replace("\"pressionar\"", "\"voar\"");
    assert!(LessonSpec::parse(&bad_action).is_err());

    let bad_id = valid.replace("id = \"erro_teste\"", "id = \"ID INVÁLIDO\"");
    assert!(LessonSpec::parse(&bad_id).is_err());

    let bad_plant = valid.replace("planta = \"free\"", "planta = \"inexistente\"");
    assert!(LessonSpec::parse(&bad_plant).is_err());
    Ok(())
}

#[test]
fn free_panel_contacts_keep_normally_closed_form() -> Result {
    let spec = LessonSpec::parse(
        r#"
[meta]
id = "contato_nf"
titulo = "Contato NF"
objetivo = "Preservar o contato NF do borne."
marca_padrao = "iec"
planta = "free"
linguagem = "ladder"

[[bornes]]
porta = "emergencia"
simbolo = "EMERGENCIA"
tipo = "trava"
contato_fisico = "NF"

[[bornes]]
porta = "lampada"
simbolo = "LAMPADA"
tipo = "lampada"

[[cenarios_teste]]
nome = "Lâmpada"
falha_msg = "Lâmpada apagada."
duracao_ms = 100
passos = [
  { acao = "set", alvo = "emergencia", valor = false },
  { assercao = "expressao", expr = "port.lampada || true", tipo = "always" },
]
"#,
    )?;
    let project = spec.starter()?;
    let panel = project.panel.as_ref().ok_or("painel ausente")?;
    let element = panel
        .elements
        .iter()
        .find(|element| element.name == "emergencia")
        .ok_or("emergência ausente")?;
    match element.kind {
        clp_plant::IoKind::Button { form, latching } => {
            assert_eq!(form, ContactForm::NormallyClosed);
            assert!(latching);
        }
        other => return Err(format!("tipo inesperado {other:?}").into()),
    }
    assert_eq!(
        spec.bornes[0].contact,
        Some(PhysicalContact::NormallyClosed)
    );
    Ok(())
}

#[test]
fn profile_conversion_moves_lesson_to_another_dialect() -> Result {
    let spec = guided_spec("motor")?;
    let converter = spec.starter_in(Profile::builtin("mitsubishi")?)?;
    assert_eq!(converter.profile, Profile::builtin("mitsubishi")?);
    assert_eq!(converter.tags["KM"], "Y0");
    assert_eq!(converter.tags["START"], "X0");
    let solution = spec.solution_in(Profile::builtin("slc")?)?;
    assert_eq!(solution.profile, Profile::builtin("slc")?);
    assert_eq!(solution.tags["KM"], "O:0/0");
    assert!(
        Direction::Control
            == solution
                .engine()?
                .ports()
                .iter()
                .find(|port| port.name == "start")
                .ok_or("porta start")?
                .direction
    );
    Ok(())
}
