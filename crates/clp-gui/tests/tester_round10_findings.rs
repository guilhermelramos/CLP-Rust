//! Findings from CLP-Tester round 10, kept ignored until the owners fix them.
//! Run with `cargo test -p clp-gui --test tester_round10_findings -- --ignored`.
use clp_gui::Workbench;
use clp_plant::{ContactForm, IoElement, IoKind};
use clp_scenario::Project;
use eframe::egui;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn frame(
    app: &mut Workbench,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::ClippedShape> {
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1400.0, 900.0),
        )),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |ui| app.show(ui));
    out.textures_delta.clear();
    out.shapes
}

fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    shapes
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}

fn text_center(
    shapes: &[egui::epaint::ClippedShape],
    predicate: impl Fn(&str) -> bool,
) -> Option<egui::Pos2> {
    shapes.iter().find_map(|item| match &item.shape {
        egui::Shape::Text(text) if predicate(text.galley.text()) => {
            Some(text.visual_bounding_rect().center())
        }
        _ => None,
    })
}

fn click_at(app: &mut Workbench, ctx: &egui::Context, pos: egui::Pos2) {
    for pressed in [true, false] {
        frame(
            app,
            ctx,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    for _ in 0..2 {
        frame(app, ctx, vec![]);
    }
}

fn click_where(
    app: &mut Workbench,
    ctx: &egui::Context,
    predicate: impl Fn(&str) -> bool,
    what: &str,
) -> Result<()> {
    let shapes = frame(app, ctx, vec![]);
    let pos = text_center(&shapes, predicate).ok_or_else(|| format!("não achei {what}"))?;
    click_at(app, ctx, pos);
    Ok(())
}

fn key(k: egui::Key, modifiers: egui::Modifiers, pressed: bool) -> egui::Event {
    egui::Event::Key {
        key: k,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }
}

fn palette_command(app: &mut Workbench, ctx: &egui::Context, query: &str) {
    frame(
        app,
        ctx,
        vec![key(egui::Key::K, egui::Modifiers::COMMAND, true)],
    );
    frame(
        app,
        ctx,
        vec![key(egui::Key::K, egui::Modifiers::COMMAND, false)],
    );
    frame(app, ctx, vec![]);
    frame(
        app,
        ctx,
        vec![
            egui::Event::Text(query.into()),
            key(egui::Key::Enter, egui::Modifiers::NONE, true),
            key(egui::Key::Enter, egui::Modifiers::NONE, false),
        ],
    );
    for _ in 0..3 {
        frame(app, ctx, vec![]);
    }
}

fn current_texts(app: &mut Workbench, ctx: &egui::Context) -> Vec<String> {
    for _ in 0..2 {
        frame(app, ctx, vec![]);
    }
    texts(&frame(app, ctx, vec![]))
}

fn workbench(project: Project) -> Result<(Workbench, egui::Context)> {
    let mut app = Workbench::new(project)?;
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    Ok((app, ctx))
}

/// Select `old` in the Tags pane (`Painel lateral: Tags` is opened first).
fn select_tag_row(app: &mut Workbench, ctx: &egui::Context, name: &str) -> Result<()> {
    palette_command(app, ctx, "Painel lateral: Tags");
    let shapes = frame(app, ctx, vec![]);
    // The tag name also appears in the Ladder on the left; the Tags table is the rightmost.
    let row = shapes
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(text) if text.galley.text() == name => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .max_by(|a, b| a.x.total_cmp(&b.x))
        .ok_or_else(|| format!("não achei a tag {name} na tabela do painel Tags"))?;
    click_at(app, ctx, row);
    for _ in 0..2 {
        frame(app, ctx, vec![]);
    }
    Ok(())
}

/// Rename `old` to `new` through the Tags pane dialog.
fn rename_tag_via_dialog(
    app: &mut Workbench,
    ctx: &egui::Context,
    old: &str,
    new: &str,
) -> Result<()> {
    select_tag_row(app, ctx, old)?;
    palette_command(app, ctx, "Renomear tag");
    click_where(
        app,
        ctx,
        |text| text == "Ex.: PARTIDA",
        "campo Ex.: PARTIDA",
    )?;
    frame(app, ctx, vec![egui::Event::Text(new.into())]);
    for _ in 0..2 {
        frame(app, ctx, vec![]);
    }
    click_where(app, ctx, |text| text == "Renomear", "botão Renomear")?;
    for _ in 0..3 {
        frame(app, ctx, vec![]);
    }
    let after = current_texts(app, ctx);
    if after.iter().any(|text| text == "Renomear tag") {
        return Err(
            format!("a janela Renomear tag continuou aberta depois de {old} -> {new}").into(),
        );
    }
    Ok(())
}

/// T-36: Renaming a tag leaves the Ladder simulation cache with the old tag names while the
/// project is paused in PROGRAM. The grid resolves operands against the stale `Simulation`, so
/// every renamed operand is drawn in red as "inválido" (and loses its live value) until RUN/F5
/// recompiles, even though the project compiles cleanly and the status bar says 0 errors.
#[test]
#[ignore = "T-36: Ladder shows renamed tags as inválido until F5/RUN"]
fn rename_tag_does_not_show_renamed_operands_as_invalid_in_ladder() -> Result<()> {
    let mut project = Project::free("Memória", "siemens")?;
    project.add_io(IoElement::new(
        "start",
        IoKind::Button {
            form: ContactForm::NormallyOpen,
            latching: false,
        },
    ))?;
    project.add_io(IoElement::new("lamp", IoKind::Lamp))?;
    project.program = "NO(START) COIL(LAMP)".parse()?;
    let (mut app, ctx) = workbench(project)?;

    rename_tag_via_dialog(&mut app, &ctx, "START", "PARTIDA")?;
    let after = current_texts(&mut app, &ctx);
    let invalid = after
        .iter()
        .filter(|text| text.as_str() == "inválido")
        .count();
    if invalid > 0 {
        return Err(format!(
            "T-36: depois de Renomear tag START -> PARTIDA, o Ladder mostrou {invalid} operando(s) renomeado(s) em vermelho como 'inválido' (o projeto compila e o status diz 0 erros) até apertar F5/RUN; textos: {after:?}"
        )
        .into());
    }
    Ok(())
}

/// T-38: Inside an FB definition the Ladder grid resolves formal pins directly in `Simulation`
/// without replacing them by the actual USE arguments. Every pin in a reusable block is drawn
/// in red as "inválido" even though the project compiles and runs (the cards' Edge example).
#[test]
#[ignore = "T-38: FB pins shown as inválido in Ladder"]
fn fb_formal_pins_are_not_rendered_as_invalid_in_ladder() -> Result<()> {
    let mut project = Project::free("Bloco", "siemens")?;
    project.tags.insert("START".into(), "I0.0".into());
    project.tags.insert("PULSE".into(), "Q0.0".into());
    project.program =
        "USE(E1, Edge, START, PULSE)\nFB(Edge, In, Out)\nP(In) COIL(Out)\nEND()".parse()?;
    let (mut app, ctx) = workbench(project)?;
    let after = current_texts(&mut app, &ctx);
    let invalid = after
        .iter()
        .filter(|text| text.as_str() == "inválido")
        .count();
    if invalid > 0 {
        return Err(format!(
            "T-38: um FB válido (exemplo da carta USE/FB com pinos In/Out) compilou e roda, mas o Ladder marcou {invalid} pino(s) formal(is) do corpo como 'inválido' em vermelho; textos: {after:?}"
        )
        .into());
    }
    Ok(())
}

/// T-39: Changing the PLC profile with the Tags pane open and a tag selected updates the program,
/// the tags table and the Ladder, but not the selected tag's form: the Endereço field keeps the
/// old profile address and shows the red error "Endereço inválido para o perfil atual." (and the
/// Atualizar tag button fails until the user retypes a valid address).
#[test]
#[ignore = "T-39: Tags form keeps old address after profile switch"]
fn changing_profile_refreshes_selected_tag_form_address() -> Result<()> {
    let mut project = Project::free("Perfil", "siemens")?;
    project.add_io(IoElement::new("lamp", IoKind::Lamp))?;
    project.tags.insert("START".into(), "I0.0".into());
    project.program = "NO(START) COIL(LAMP)".parse()?;
    let (mut app, ctx) = workbench(project)?;
    select_tag_row(&mut app, &ctx, "START")?;
    let before = current_texts(&mut app, &ctx);
    if !before.iter().any(|text| text == "Atualizar tag") {
        return Err("T-39: o formulário da tag START não abriu em Editar tag".into());
    }

    palette_command(&mut app, &ctx, "Converter perfil: Genérico IEC 61131-3");
    let after = current_texts(&mut app, &ctx);
    if !after.iter().any(|text| text.contains("%IX0.0")) {
        return Err(format!(
            "T-39: a conversão para IEC não atualizou a tabela/Ladder para %IX0.0; textos: {after:?}"
        )
        .into());
    }
    if let Some(error) = after
        .iter()
        .find(|text| text.contains("Endereço inválido para o perfil atual"))
    {
        return Err(format!(
            "T-39: depois de converter Siemens -> IEC com START selecionada, o formulário do painel Tags continuou com o endereço antigo I0.0 e mostrou '{error}' em vermelho, embora a tabela e o Ladder já usem %IX0.0; textos: {after:?}"
        )
        .into());
    }
    Ok(())
}
