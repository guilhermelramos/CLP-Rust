//! Achados confirmados na rodada 19, após o merge de #165 na main `f7bdf02`.
//!
//! Ambos passavam em `e8ce41d` (main com #167, antes do #165) e falham em `f7bdf02`. Ficam
//! `#[ignore]` até a correção entrar; rode com:
//! `cargo test -p clp-gui --test tester_round19_findings -- --ignored --nocapture`.
use clp_gui::Workbench;
use eframe::egui;
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn frame(
    app: &mut Workbench,
    ctx: &egui::Context,
    width: f32,
    height: f32,
    insets: Option<[f32; 4]>,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::ClippedShape> {
    let mut raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(width, height),
        )),
        events,
        ..Default::default()
    };
    if let Some([left, right, top, bottom]) = insets {
        raw.safe_area_insets = Some(egui::SafeAreaInsets(egui::epaint::MarginF32 {
            left,
            right,
            top,
            bottom,
        }));
    }
    let mut out = ctx.run_ui(raw, |ui| app.show(ui));
    out.textures_delta.clear();
    out.shapes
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

fn command(app: &mut Workbench, ctx: &egui::Context, width: f32, height: f32, query: &str) {
    for events in [
        vec![key(egui::Key::K, egui::Modifiers::COMMAND, true)],
        vec![key(egui::Key::K, egui::Modifiers::COMMAND, false)],
        vec![],
        vec![egui::Event::Text(query.into())],
        vec![],
    ] {
        frame(app, ctx, width, height, None, events);
    }
    for pressed in [true, false] {
        frame(
            app,
            ctx,
            width,
            height,
            None,
            vec![key(egui::Key::Enter, egui::Modifiers::NONE, pressed)],
        );
    }
    for _ in 0..3 {
        frame(app, ctx, width, height, None, vec![]);
    }
}

fn click_visible_text(
    app: &mut Workbench,
    ctx: &egui::Context,
    width: f32,
    height: f32,
    label: &str,
) -> bool {
    let shapes = frame(app, ctx, width, height, None, vec![]);
    let Some(pos) = shapes.iter().find_map(|item| match &item.shape {
        egui::Shape::Text(t) if t.galley.text() == label => {
            let rect = t.visual_bounding_rect();
            item.clip_rect
                .contains(rect.center())
                .then_some(rect.center())
        }
        _ => None,
    }) else {
        return false;
    };
    for pressed in [true, false] {
        frame(
            app,
            ctx,
            width,
            height,
            None,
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
    frame(app, ctx, width, height, None, vec![]);
    true
}

/// D-43 (regressão pós-#165): em janelas baixas, o botão de resposta "Partida" do
/// Caça-falhas fica fora da área recortada do painel Exercício. O aluno não consegue vê-lo
/// nem clicar sem descobrir uma rolagem escondida. Antes do #165 o controle cabia.
#[test]
#[ignore = "D-43: respostas do Caça-falhas clipadas após o merge do arraste de painéis"]
fn fault_hunt_answers_are_clipped_in_short_windows() -> Result {
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    let mut failures = Vec::new();
    for (width, height) in [(800.0_f32, 600.0_f32), (920.0, 600.0)] {
        let mut app = Workbench::from_lesson("tank")?;
        command(&mut app, &ctx, width, height, "caca falhas");
        if !click_visible_text(&mut app, &ctx, width, height, "Iniciar caça-falhas") {
            failures.push(format!(
                "{width:.0}x{height:.0}: Iniciar caça-falhas ausente"
            ));
            continue;
        }
        let shapes = frame(&mut app, &ctx, width, height, None, vec![]);
        let found = shapes.iter().find_map(|item| match &item.shape {
            egui::Shape::Text(t) if t.galley.text() == "Partida" => {
                Some((t.visual_bounding_rect(), item.clip_rect))
            }
            _ => None,
        });
        let Some((rect, clip)) = found else {
            failures.push(format!("{width:.0}x{height:.0}: Partida ausente"));
            continue;
        };
        if rect.top() < clip.top() - 0.5 || rect.bottom() > clip.bottom() + 0.5 {
            failures.push(format!(
                "{width:.0}x{height:.0}: Partida {rect:?} clipada por {clip:?}"
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "D-43: respostas do Caça-falhas devem caber no painel: {}",
        failures.join("; ")
    );
    Ok(())
}

/// D-42 (regressão pós-#165): numa janela de navegador pequena (920×620 com a faixa de aviso
/// de 82 px, equivalente a 800×600 de canvas), o clique direito numa rede não abre mais o menu
/// de contexto — nenhum item ("Editar comentário", "Copiar rede", ...) aparece.
#[test]
#[ignore = "D-42: menu de contexto do Ladder some em janela pequena após o merge do arraste"]
fn ladder_context_menu_is_missing_in_small_browser_window() -> Result {
    let ctx = egui::Context::default();
    Workbench::configure(&ctx);
    let mut app = Workbench::from_lesson("tank")?;
    app.restore_layout(None);
    let (width, height) = (920.0_f32, 620.0_f32);
    let insets = [0.0, 120.0, 0.0, 102.0];
    for _ in 0..4 {
        frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    }
    let shapes = frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    let target = shapes
        .iter()
        .find_map(|item| match &item.shape {
            egui::Shape::Text(t) if t.galley.text().starts_with("Enche até") => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .ok_or("comentário da segunda rede ausente")?;
    for pressed in [true, false] {
        frame(
            &mut app,
            &ctx,
            width,
            height,
            Some(insets),
            vec![
                egui::Event::PointerMoved(target),
                egui::Event::PointerButton {
                    pos: target,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    let shapes = frame(&mut app, &ctx, width, height, Some(insets), vec![]);
    let mut missing = Vec::new();
    for label in [
        "Editar comentário",
        "Copiar rede",
        "Recortar rede",
        "Colar rede",
        "Duplicar rede",
        "Remover rede",
    ] {
        if !shapes.iter().any(|item| match &item.shape {
            egui::Shape::Text(t) => t.galley.text() == label,
            _ => false,
        }) {
            missing.push(label);
        }
    }
    assert!(
        missing.is_empty(),
        "D-42: itens do menu de contexto ausentes: {:?}",
        missing
    );
    Ok(())
}
