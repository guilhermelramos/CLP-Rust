//! F5 progression track: 8-10 ordered lessons with working solutions and failing starters.
use clp_scenario::lesson::{self, LessonCategory, LessonLanguage, LessonSpec, PhysicalContact};
use clp_scenario::{Project, verify};
use std::collections::BTreeSet;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn passes_all(spec: &LessonSpec, project: &Project) -> Result<bool> {
    for test in &spec.cenarios_teste {
        let compiled = test.compile(project)?;
        let mut candidate = project.clone();
        candidate.scenarios[0].name = test.nome.clone();
        candidate.scenarios[0].description = test.falha_msg.clone();
        candidate.scenarios[0].duration_ms = compiled.duration_ms;
        candidate.scenarios[0].events = compiled.events;
        candidate.scenarios[0].assertions = compiled.assertions;
        match verify(&candidate) {
            Ok(report) if report.passed() => {}
            Ok(_) | Err(_) => return Ok(false),
        }
    }
    Ok(true)
}

#[test]
fn track_has_eight_to_ten_ordered_lessons_covering_the_curriculum() -> Result {
    let track = lesson::TRACK_LESSONS;
    assert!(
        (8..=10).contains(&track.len()),
        "trilha tem {} aulas",
        track.len()
    );
    let mut ids = BTreeSet::new();
    let mut last_level = None;
    let mut previous_id = "";
    for entry in track {
        assert_eq!(entry.category, LessonCategory::Track);
        assert!(ids.insert(entry.id));
        assert!(
            entry.id > previous_id,
            "ordem crescente: {} depois de {previous_id}",
            entry.id
        );
        previous_id = entry.id;
        let spec = entry.spec()?;
        assert_eq!(spec.meta.id, entry.id);
        assert!(!spec.meta.title.trim().is_empty());
        assert!(!spec.meta.objective.trim().is_empty());
        assert!(!spec.teoria.resumo.trim().is_empty(), "{}", entry.id);
        assert!(!spec.teoria.dicas.is_empty(), "{}", entry.id);
        if let Some(previous) = last_level {
            assert!(
                spec.meta.nivel >= previous,
                "{}: nível não pode regredir",
                entry.id
            );
        }
        last_level = Some(spec.meta.nivel);
        assert!(!spec.bornes.is_empty());
        assert!(!spec.cenarios_teste.is_empty());
        for test in &spec.cenarios_teste {
            assert!(!test.falha_msg.trim().is_empty(), "{}", entry.id);
            assert!(!test.passos.is_empty(), "{}", entry.id);
        }
        let solution = spec.solution()?;
        assert!(
            passes_all(&spec, &solution)?,
            "{}: a solução não passa em todos os cenários",
            entry.id
        );
        let starter = spec.starter()?;
        assert!(
            !passes_all(&spec, &starter)?,
            "{}: o programa inicial não deveria passar direto",
            entry.id
        );
    }
    let joined: String = track
        .iter()
        .map(|entry| {
            let spec = entry
                .spec()
                .unwrap_or_else(|_| unreachable!("spec validada acima"));
            format!(
                "{} {} {} {}",
                spec.meta.title,
                spec.meta.objective,
                spec.teoria.resumo,
                spec.teoria.dicas.join(" ")
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
        .to_lowercase();
    for topic in [
        "selo",
        "estrela",
        "semáforo",
        "contador",
        "esteira",
        "bornes",
        "caça-falhas",
        "texto estruturado",
    ] {
        assert!(joined.contains(topic), "tema ausente na trilha: {topic}");
    }
    let final_lesson = lesson::find("08_texto_estruturado")
        .ok_or("aula final ausente")?
        .spec()?;
    assert_eq!(final_lesson.meta.linguagem, LessonLanguage::St);
    assert!(
        lesson::TRACK_LESSONS
            .iter()
            .filter_map(|entry| entry.spec().ok())
            .any(|spec| spec
                .bornes
                .iter()
                .any(|borne| borne.contact == Some(PhysicalContact::NormallyClosed)))
    );
    Ok(())
}

#[test]
fn track_ids_are_unique_against_the_converted_catalog() -> Result {
    let mut seen = BTreeSet::new();
    for entry in lesson::all() {
        assert!(
            seen.insert(entry.id),
            "id repetido no catálogo: {}",
            entry.id
        );
    }
    assert_eq!(
        lesson::all().count(),
        lesson::TRACK_LESSONS.len()
            + lesson::GUIDED_LESSONS.len()
            + lesson::CHALLENGE_LESSONS.len()
            + lesson::MINI_LESSONS.len()
    );
    Ok(())
}
