//! F6: single versioned `.clpsim` project file, legacy RON migration and clear errors.
use clp_core::DataType;
use clp_ladder::UdtDef;
use clp_scenario::{
    CLPSIM_FORMAT_VERSION, ContactForm, Error, IoElement, IoKind, LESSONS, Project, TagMeta,
};
use std::{
    error::Error as StdError,
    fs,
    path::{Path, PathBuf},
};

type Result<T = ()> = std::result::Result<T, Box<dyn StdError>>;

fn rich_project() -> Result<Project> {
    let mut project = Project::free("Bancada completa", "siemens")?;
    project.add_io(IoElement::new(
        "btn",
        IoKind::Button {
            form: ContactForm::NormallyOpen,
            latching: true,
        },
    ))?;
    project.add_io(IoElement::new("sel", IoKind::Selector { positions: 3 }))?;
    project.add_io(IoElement::new("lamp", IoKind::Lamp))?;
    project.program = "NO(BTN) COIL(LAMP)".parse()?;
    project.st = Some("(* Texto Estruturado opcional *)\nIF BTN THEN LAMP := TRUE; END_IF;".into());
    project.tags.insert("STOP".into(), "I0.1".into());
    project.tag_meta.insert(
        "LAMP".into(),
        TagMeta {
            initial: Some("FALSE".into()),
            comment: "Lâmpada da bancada".into(),
        },
    );
    project.udts.insert(
        "Motor".into(),
        UdtDef {
            fields: [
                ("Run".into(), DataType::Bool),
                ("Speed".into(), DataType::Int),
            ]
            .into(),
        },
    );
    project.scenarios[0].name = "Partida com roteiro".into();
    project.scenarios[0].description = "Cenário salvo no arquivo único".into();
    project.scenarios[0].duration_ms = 12_000;
    project.scenarios[0].scan_ms = 10;
    project.scenarios[0].step_ms = 10;
    project.scenarios[0].retain = vec!["MW1".into()];
    Ok(project)
}

#[test]
fn rich_project_round_trips_through_clpsim_and_keeps_every_field() -> Result {
    let project = rich_project()?;
    let text = project.to_clpsim()?;
    assert!(
        text.contains(&format!("format_version: {CLPSIM_FORMAT_VERSION}")),
        "missing format_version in:\n{text}"
    );
    assert!(text.contains("st: Some("), "missing optional st field");
    assert!(text.contains("Lâmpada da bancada"), "missing tag comment");
    assert!(text.contains("elements:"), "missing panel layout");

    let reparsed = Project::parse_clpsim(&text)?;
    assert_eq!(reparsed, project);
    assert_eq!(reparsed.st, project.st);
    assert_eq!(reparsed.tag_meta, project.tag_meta);
    assert_eq!(reparsed.panel, project.panel);
    assert_eq!(reparsed.udts, project.udts);
    assert_eq!(reparsed.scenarios, project.scenarios);

    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bancada com espaços.clpsim");
    project.save(&path)?;
    assert_eq!(Project::load(&path)?, project);
    let saved = fs::read_to_string(&path)?;
    assert!(saved.contains(&format!("format_version: {CLPSIM_FORMAT_VERSION}")));

    // Without ST the optional field disappears from the file and stays absent.
    let mut no_st = project.clone();
    no_st.st = None;
    let text = no_st.to_clpsim()?;
    assert!(!text.contains("st:"), "empty st should be omitted:\n{text}");
    assert_eq!(Project::parse_clpsim(&text)?, no_st);
    assert!(!no_st.to_ron()?.contains("st:"));
    Ok(())
}

#[test]
fn legacy_ron_examples_migrate_to_clpsim_without_losing_data() -> Result {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files: Vec<PathBuf> = Vec::new();
    for dir in [
        root.join("examples/projects"),
        root.join("crates/clp-gui/tests/fixtures/phase1"),
    ] {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries {
            let path = entry?.path();
            if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("ron"))
            {
                files.push(path);
            }
        }
    }
    files.sort();
    assert!(
        files.len() >= 5,
        "expected the example and phase-1 fixture RON files, got {}",
        files.len()
    );

    let dir = tempfile::tempdir()?;
    for path in files {
        let legacy = fs::read_to_string(&path)?;
        assert!(!legacy.contains("format_version"), "{}", path.display());
        let project = Project::load(&path)?;
        // A legacy RON renamed or opened through the .clpsim path migrates as-is.
        assert_eq!(
            Project::parse_clpsim(&legacy)?,
            project,
            "{}",
            path.display()
        );
        let text = project.to_clpsim()?;
        assert!(
            text.contains(&format!("format_version: {CLPSIM_FORMAT_VERSION}")),
            "{}",
            path.display()
        );
        assert_eq!(Project::parse_clpsim(&text)?, project, "{}", path.display());
        let out = dir.path().join(
            path.file_stem()
                .ok_or("missing stem")?
                .to_string_lossy()
                .into_owned()
                + ".clpsim",
        );
        project.save(&out)?;
        assert_eq!(Project::load(&out)?, project, "{}", path.display());
    }
    Ok(())
}

#[test]
fn clpsim_rejects_corrupt_and_future_files_with_clear_errors() -> Result {
    let text = rich_project()?.to_clpsim()?;
    let check = |source: &str, needles: &[&str]| -> Result {
        let error = Project::parse_clpsim(source)
            .err()
            .ok_or("expected a parse error")?;
        let message = error.to_string();
        assert!(
            message.starts_with("Projeto .clpsim inválido: "),
            "{message}"
        );
        for needle in needles {
            assert!(
                message.contains(needle),
                "expected '{needle}' in: {message}"
            );
        }
        Ok(())
    };

    check("", &["1:1", "vazio"])?;
    check("isto", &["estrutura"])?;
    let truncated = &text[..text.len() / 2];
    check(truncated, &["Projeto .clpsim inválido: "])?;
    let current = format!("format_version: {CLPSIM_FORMAT_VERSION}");
    let future = text.replace(&current, "format_version: 99");
    check(
        &future,
        &[
            "format_version 99",
            "mais novo",
            &format!("versão atual {CLPSIM_FORMAT_VERSION}"),
        ],
    )?;
    let zero = text.replace(&current, "format_version: 0");
    check(&zero, &["format_version 0", "não é suportado"])?;
    let not_number = text.replace(&current, "format_version: \"um\"");
    check(&not_number, &["format_version", "número inteiro positivo"])?;
    check("(format_version: 1,)", &["falta o campo 'project'"])?;
    let extra = text.replacen(&format!("{current},"), &format!("{current}, extra: 2,"), 1);
    check(&extra, &["campo desconhecido 'extra'"])?;
    let bad_project = text.replacen("active: 0,", "active: 0, extra: 2,", 1);
    if bad_project != text {
        check(&bad_project, &["campo desconhecido 'extra'"])?;
    }
    check("(foo: 1)", &["format_version", "RON antigo"])?;
    Ok(())
}

#[test]
fn parse_clpsim_accepts_legacy_ron_directly() -> Result {
    let lesson = LESSONS
        .iter()
        .find(|lesson| lesson.id == "motor")
        .ok_or("motor lesson missing")?
        .project()?;
    let ron = lesson.to_ron()?;
    assert!(!ron.contains("format_version"));
    assert_eq!(Project::parse_clpsim(&ron)?, lesson);
    assert_eq!(Project::parse_clpsim(&ron.replace('\n', "\r\n"))?, lesson);
    Ok(())
}

#[test]
fn corrupt_project_still_uses_specific_errors() -> Result {
    let mut project = rich_project()?;
    project.active = 9;
    let text = project.to_clpsim()?;
    let error = Project::parse_clpsim(&text).err().ok_or("expected error")?;
    assert!(
        error
            .to_string()
            .contains("O cenário ativo 9 não existe (há 1 cenários)"),
        "{error}"
    );
    assert!(matches!(error, Error::Invalid(_)));
    Ok(())
}
