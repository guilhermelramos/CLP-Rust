//! Findings from CLP-Tester round 7, kept ignored until the owners fix them.
//! Run with `cargo test -p clp-gui --test tester_round7_findings -- --ignored`.
use clp_gui::Workbench;
use clp_plant::Fault;
use clp_scenario::{Action, Event, LESSONS};
use eframe::egui;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn frame_with(
    app: &mut Workbench,
    ctx: &egui::Context,
    time: Option<f64>,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::ClippedShape> {
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1400.0, 900.0),
        )),
        time,
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |ui| app.show(ui));
    out.textures_delta.clear();
    out.shapes
}

fn frame(
    app: &mut Workbench,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::ClippedShape> {
    frame_with(app, ctx, None, events)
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

fn tap(app: &mut Workbench, ctx: &egui::Context, k: egui::Key, modifiers: egui::Modifiers) {
    frame(app, ctx, vec![key(k, modifiers, true)]);
    frame(app, ctx, vec![key(k, modifiers, false)]);
    for _ in 0..2 {
        frame(app, ctx, vec![]);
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

/// Opens a lesson, the Electrical pane and the Events tab (so logs are readable as shapes).
fn open_electrical(lesson: &str) -> Result<(Workbench, egui::Context)> {
    let mut app = Workbench::from_lesson(lesson)?;
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    for _ in 0..4 {
        frame(&mut app, &ctx, vec![]);
    }
    click_where(
        &mut app,
        &ctx,
        |text| text == "Visão elétrica",
        "o botão Visão elétrica",
    )?;
    for _ in 0..2 {
        frame(&mut app, &ctx, vec![]);
    }
    // Bring the Events pane to the front so the log lines are rendered.
    if text_center(&frame(&mut app, &ctx, vec![]), |text| text == "Eventos").is_some() {
        click_where(&mut app, &ctx, |text| text == "Eventos", "a aba Eventos")?;
    }
    Ok((app, ctx))
}

fn click_device(app: &mut Workbench, ctx: &egui::Context, caption_suffix: &str) -> Result<()> {
    let shapes = frame(app, ctx, vec![]);
    let caption = text_center(&shapes, |text| text.ends_with(caption_suffix))
        .ok_or_else(|| format!("não achei o dispositivo {caption_suffix} na Visão elétrica"))?;
    click_at(app, ctx, caption - egui::vec2(0.0, 22.0));
    Ok(())
}

fn current_texts(app: &mut Workbench, ctx: &egui::Context) -> Vec<String> {
    for _ in 0..2 {
        frame(app, ctx, vec![]);
    }
    texts(&frame(app, ctx, vec![]))
}

fn has_log(lines: &[String], expected: &str) -> bool {
    lines.iter().any(|line| line.contains(expected))
}

/// T-22: Visão elétrica held controls use the PLC image instead of the plant control state, so in
/// STOP/PROGRAM clicking a held control does not invert it, and the Manual/Auto selector can keep
/// both positions on at once. The plant panel and the I/O checkboxes do not behave that way.
#[test]
#[ignore = "T-22: Visão elétrica alterna controles mantidos pela imagem do CLP e deixa Manual+Auto juntos"]
fn electrical_view_held_controls_follow_the_plant_and_selector_is_exclusive() -> Result<()> {
    let mut failures = Vec::new();

    // 1. Em STOP, a emergência NF (solta = 1) deve travar em 0 e destravar em 1 a cada clique.
    {
        let (mut app, ctx) = open_electrical("panel")?;
        tap(&mut app, &ctx, egui::Key::F6, egui::Modifiers::NONE);
        click_device(&mut app, &ctx, "· ESTOP")?;
        let after_first = current_texts(&mut app, &ctx);
        if !has_log(&after_first, "Emergência solta (NF) = 0") {
            failures.push(format!(
                "STOP: primeiro clique na emergência (NF) não registrou 'Emergência solta (NF) = 0' (logs: {:?})",
                after_first
                    .iter()
                    .filter(|line| line.contains("Emergência"))
                    .collect::<Vec<_>>()
            ));
        }
        click_device(&mut app, &ctx, "· ESTOP")?;
        let after_second = current_texts(&mut app, &ctx);
        if !has_log(&after_second, "Emergência solta (NF) = 1") {
            failures.push(
                "STOP: segundo clique na emergência (NF) não a destravou de volta para 1"
                    .to_owned(),
            );
        }
    }

    // 2. Em STOP, a seletora Manual (0 -> 1 -> 0) precisa desligar no segundo clique.
    {
        let (mut app, ctx) = open_electrical("panel")?;
        tap(&mut app, &ctx, egui::Key::F6, egui::Modifiers::NONE);
        click_device(&mut app, &ctx, "· SEL_MANUAL")?;
        let after_first = current_texts(&mut app, &ctx);
        if !has_log(&after_first, "Seletora em Manual = 1") {
            failures.push("STOP: primeiro clique em SEL_MANUAL não ligou a posição".to_owned());
        }
        click_device(&mut app, &ctx, "· SEL_MANUAL")?;
        let after_second = current_texts(&mut app, &ctx);
        if !has_log(&after_second, "Seletora em Manual = 0") {
            failures.push(
                "STOP: segundo clique em SEL_MANUAL não desligou a posição (ela ficou presa em 1)"
                    .to_owned(),
            );
        }
    }

    // 3. Em RUN, clicar Auto e depois Manual deve desligar Auto (só uma posição por vez).
    {
        let (mut app, ctx) = open_electrical("panel")?;
        tap(&mut app, &ctx, egui::Key::F10, egui::Modifiers::NONE);
        click_device(&mut app, &ctx, "· SEL_AUTO")?;
        let after_auto = current_texts(&mut app, &ctx);
        if !has_log(&after_auto, "Seletora em Auto = 1") {
            failures.push("RUN: clique em SEL_AUTO não ligou a posição".to_owned());
        }
        // Atualiza a imagem do CLP antes do segundo clique (continua em Manual = 0).
        tap(&mut app, &ctx, egui::Key::F10, egui::Modifiers::NONE);
        click_device(&mut app, &ctx, "· SEL_MANUAL")?;
        let after_manual = current_texts(&mut app, &ctx);
        if !has_log(&after_manual, "Seletora em Manual = 1") {
            failures.push("RUN: clique em SEL_MANUAL não ligou a posição".to_owned());
        }
        if !has_log(&after_manual, "Seletora em Auto = 0") {
            failures.push(
                "RUN: clicar Manual com Auto ligado deixou as duas posições em 1 (faltou 'Seletora em Auto = 0')"
                    .to_owned(),
            );
        }
    }

    assert!(
        failures.is_empty(),
        "T-22: Visão elétrica não segue o estado da planta nos controles mantidos: {}",
        failures.join("; ")
    );
    Ok(())
}

fn open_power_tab(app: &mut Workbench, ctx: &egui::Context) -> Result<()> {
    for _ in 0..4 {
        frame(app, ctx, vec![]);
    }
    click_where(
        app,
        ctx,
        |text| text == "Visão elétrica",
        "o botão Visão elétrica",
    )?;
    for _ in 0..2 {
        frame(app, ctx, vec![]);
    }
    click_where(app, ctx, |text| text == "Força", "a aba Força")?;
    for _ in 0..2 {
        frame(app, ctx, vec![]);
    }
    Ok(())
}

/// T-23: In the Power tab, the footer and motor highlight report ideal operating messages even
/// when the plant is not in that state: with K2 and K3 closed together the motor model detects a
/// conflict and stops (rpm 0), and with the thermal relay tripped while K1 stays closed the motor
/// keeps running. The view still says "Partida em estrela..." and "o comando abre K1 e o motor
/// para...", contradicting the plant state and the contactor card (star+delta = short circuit).
#[test]
#[ignore = "T-23: Visão elétrica/Força mostra partida normal em conflito estrela-triângulo e com térmico disparado"]
fn power_view_reports_conflict_and_tripped_states_honestly() -> Result<()> {
    let mut failures = Vec::new();

    // 1. K1, K2 e K3 fechados juntos: a planta acusa conflito e para o motor (rpm 0).
    {
        let lesson = LESSONS
            .iter()
            .find(|lesson| lesson.id == "star_delta")
            .ok_or("aula star_delta ausente")?;
        let mut project = lesson.project()?;
        project.program =
            "NO(TRUE) COIL(MAIN)\nNO(TRUE) COIL(STAR)\nNO(TRUE) COIL(DELTA)".parse()?;
        let mut app = Workbench::new(project)?;
        let ctx = egui::Context::default();
        Workbench::configure(&ctx);
        open_power_tab(&mut app, &ctx)?;
        tap(&mut app, &ctx, egui::Key::F10, egui::Modifiers::NONE);
        let lines = current_texts(&mut app, &ctx);
        if lines
            .iter()
            .any(|line| line.contains("Partida em estrela: K1 e K2 fechados"))
        {
            failures.push(
                "estrela-triângulo: com K2 e K3 fechados juntos (conflito na planta) o rodapé ainda diz 'Partida em estrela: K1 e K2 fechados, cada bobina recebe a tensão reduzida'"
                    .to_owned(),
            );
        }
    }

    // 2. Térmico disparado com K1 ainda fechado (o programa ignora THERMAL): a planta continua
    //    girando, mas o rodapé afirma que o comando abre K1 e o motor para.
    {
        let lesson = LESSONS
            .iter()
            .find(|lesson| lesson.id == "motor")
            .ok_or("aula motor ausente")?;
        let mut project = lesson.project()?;
        project.program = "NO(TRUE) COIL(KM)".parse()?;
        project.scenarios[0].events.push(Event {
            at_ms: 0,
            action: Action::Fault,
            target: "thermal".into(),
            value: None,
            fault: Some(Fault::Overload),
        });
        let mut app = Workbench::new(project)?;
        let ctx = egui::Context::default();
        Workbench::configure(&ctx);
        for _ in 0..4 {
            frame(&mut app, &ctx, vec![]);
        }
        // Queue the scenario events (including the overload at 0 ms), then run one scan.
        palette_command(&mut app, &ctx, "reproduzir cenario");
        open_power_tab(&mut app, &ctx)?;
        tap(&mut app, &ctx, egui::Key::F10, egui::Modifiers::NONE);
        let lines = current_texts(&mut app, &ctx);
        if lines
            .iter()
            .any(|line| line.contains("o comando abre K1 e o motor para"))
        {
            failures.push(
                "sobrecarga: com K1 ainda fechado e o motor girando, o rodapé afirma 'Relé térmico disparou: o comando abre K1 e o motor para até alguém rearmar'"
                    .to_owned(),
            );
        }
    }

    assert!(
        failures.is_empty(),
        "T-23: a aba Força dá diagnóstico falso quando o circuito não está em operação normal: {}",
        failures.join("; ")
    );
    Ok(())
}

/// T-27: The NF emergency stop tooltip labels signal 1 as "acionado" and 0 as "repouso",
/// although the contact rests closed at 1 and opens when actuated (signal 0). The same tooltip
/// repeats "fechado em repouso (sinal 1)" right below, contradicting itself.
#[test]
#[ignore = "T-27: dica da emergência NF chama o sinal 1 de acionado e o 0 de repouso"]
fn emergency_stop_tooltip_labels_nf_rest_and_actuation_correctly() -> Result<()> {
    let (mut app, ctx) = open_electrical("panel")?;
    // One scan latches the released emergency input at 1 in the PLC image.
    tap(&mut app, &ctx, egui::Key::F10, egui::Modifiers::NONE);
    let shapes = frame(&mut app, &ctx, vec![]);
    let caption = text_center(&shapes, |text| text.ends_with("· ESTOP"))
        .ok_or("não achei a legenda da emergência")?;
    let pos = caption - egui::vec2(0.0, 22.0);
    let mut tooltip: Option<String> = None;
    for index in 0..15u32 {
        let events = if index == 0 {
            vec![egui::Event::PointerMoved(pos)]
        } else {
            vec![]
        };
        let shapes = frame_with(&mut app, &ctx, Some(100.0 + f64::from(index) * 0.2), events);
        for text in texts(&shapes) {
            if text.contains("ESTOP (I0.4)") && text.contains("Contato NF") {
                tooltip = Some(text);
            }
        }
    }
    let tooltip = tooltip.ok_or("a dica da emergência não apareceu ao passar o mouse")?;
    let wrong_rest = tooltip.contains("Sinal: 1 (acionado)");
    let wrong_actuated = tooltip.contains("Sinal: 0 (repouso)");
    assert!(
        !wrong_rest && !wrong_actuated,
        "T-27: a dica da emergência NF inverte os rótulos de repouso e acionamento: {tooltip:?}"
    );
    Ok(())
}
