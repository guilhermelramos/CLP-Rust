//! Painel acoplável **Diagnóstico da CPU** (F6): lê o anel determinístico de
//! `Simulation::diagnostics()` sem alterar a simulação nem o buffer, filtra os
//! eventos por classe e salta para a rede ou linha de origem no editor.

use super::*;
use clp_scenario::diagnostics::{CpuEvent, DiagnosticClass, DiagnosticOrigin};

/// Estado de visualização do painel; o filtro vive na bancada e não no buffer.
#[derive(Debug, Clone, Default)]
pub(super) struct CpuDiagnosticsState {
    /// `None` mostra todas as classes; `Some` mostra só a classe escolhida.
    pub(super) filter: Option<DiagnosticClass>,
}

fn class_label(class: DiagnosticClass) -> &'static str {
    match class {
        DiagnosticClass::Info => "Info",
        DiagnosticClass::Warning => "Aviso",
        DiagnosticClass::Fault => "Falha",
    }
}

fn class_color(p: &Palette, class: DiagnosticClass) -> Color32 {
    match class {
        DiagnosticClass::Info => p.blue,
        DiagnosticClass::Warning => p.amber,
        DiagnosticClass::Fault => p.red,
    }
}

/// Origem legível em português: rede 1-based, linha 1-based, POU e endereço.
fn origin_label(origin: &DiagnosticOrigin) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(rung) = origin.network {
        parts.push(format!("rede {}", rung + 1));
    }
    if let Some(line) = origin.line {
        parts.push(format!("linha {line}"));
    }
    if let Some(pou) = origin.pou.as_deref() {
        parts.push(format!("POU {pou}"));
    }
    if let Some(address) = origin.address.as_deref() {
        parts.push(address.to_owned());
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// Eventos com rede ou linha (fora de POU, que ainda não tem editor próprio)
/// podem levar o editor ao ponto de origem.
fn jumpable(origin: &DiagnosticOrigin) -> bool {
    origin.network.is_some() || (origin.line.is_some() && origin.pou.is_none())
}

fn jump_tooltip(origin: &DiagnosticOrigin) -> &'static str {
    if origin.network.is_some() {
        "Clique para ir à rede de origem no editor"
    } else {
        "Clique para ir à linha de origem no editor"
    }
}

impl Workbench {
    /// Leva o editor ao ponto de origem do evento: rede Ladder (`network`
    /// 0-based), linha do Texto Estruturado ou linha do texto Ladder.
    pub(super) fn jump_to_cpu_origin(&mut self, origin: &DiagnosticOrigin) -> bool {
        if let Some(rung) = origin.network
            && self.jump_to_ladder_rung(rung)
        {
            return true;
        }
        let Some(line) = origin.line else {
            return false;
        };
        // O editor de POUs do usuário ainda é somente leitura na árvore; quando
        // ele existir, `origin.pou` abrirá o corpo certo antes de ir à linha.
        if origin.pou.is_some() {
            return false;
        }
        let st_lines = self
            .editor
            .project
            .st
            .as_deref()
            .map_or(0, |source| source.lines().count());
        if self.page == Page::St && line <= st_lines.max(1) {
            self.jump_to_st_line(line)
        } else if self.page == Page::Text && line <= self.source.lines().count().max(1) {
            self.jump_to_text_line(line)
        } else if st_lines > 0 && line <= st_lines {
            self.jump_to_st_line(line)
        } else {
            self.jump_to_text_line(line)
        }
    }

    fn cpu_diagnostic_row(ui: &mut Ui, p: &Palette, event: &CpuEvent) -> Option<()> {
        let color = class_color(p, event.class);
        let origin = origin_label(&event.origin);
        let can_jump = jumpable(&event.origin);
        let row = Frame::NONE
            .fill(p.pale)
            .corner_radius(4)
            .inner_margin(Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(
                        RichText::new(format!("{:>8.3} s", event.clock.now_ms as f64 / 1000.0))
                            .monospace()
                            .size(11.0)
                            .color(p.sub),
                    );
                    ui.label(
                        RichText::new(format!("scan {}", event.clock.scans))
                            .monospace()
                            .size(10.5)
                            .color(p.sub),
                    );
                    ui.label(label(class_label(event.class), 11.0, color));
                    ui.label(
                        RichText::new(event.code.as_str())
                            .monospace()
                            .size(10.5)
                            .color(p.sub),
                    );
                });
                ui.label(RichText::new(&event.message).size(12.5).color(
                    if event.class == DiagnosticClass::Fault {
                        p.red
                    } else {
                        p.ink
                    },
                ));
                if let Some(origin) = &origin {
                    ui.label(
                        RichText::new(format!("origem: {origin}"))
                            .monospace()
                            .size(10.5)
                            .color(if can_jump { p.blue } else { p.sub }),
                    );
                }
            });
        if can_jump {
            row.response
                .interact(egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(jump_tooltip(&event.origin))
                .clicked()
                .then_some(())
        } else {
            None
        }
    }

    pub(super) fn cpu_diagnostics_panel(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let snapshot = self.sim.diagnostics();
        let events = snapshot.events;
        let total = events.len();
        let count_class =
            |class: DiagnosticClass| events.iter().filter(|event| event.class == class).count();
        let info = count_class(DiagnosticClass::Info);
        let warning = count_class(DiagnosticClass::Warning);
        let fault = count_class(DiagnosticClass::Fault);

        ui.horizontal_wrapped(|ui| {
            ui.label(label(
                self.look.pane_title(Pane::CpuDiagnostics),
                16.0,
                p.ink,
            ));
            ui.label(
                RichText::new(format!(
                    "{total}/{} eventos · relógio virtual",
                    snapshot.capacity
                ))
                .size(11.5)
                .color(p.sub),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(RichText::new("Classe:").size(12.0).color(p.sub));
            if ui
                .selectable_label(
                    self.cpu_diagnostics.filter.is_none(),
                    format!("Todos ({total})"),
                )
                .clicked()
            {
                self.cpu_diagnostics.filter = None;
            }
            for (class, count, color) in [
                (DiagnosticClass::Info, info, p.blue),
                (DiagnosticClass::Warning, warning, p.amber),
                (DiagnosticClass::Fault, fault, p.red),
            ] {
                let selected = self.cpu_diagnostics.filter == Some(class);
                let text = RichText::new(format!("{} ({count})", class_label(class))).color(color);
                if ui.selectable_label(selected, text).clicked() {
                    self.cpu_diagnostics.filter = Some(class);
                }
            }
        });
        ui.separator();
        if total == 0 {
            ui.label(
                RichText::new("Nenhum evento de diagnóstico registrado.")
                    .size(13.0)
                    .color(p.sub),
            );
            if self.look.explanations() {
                ui.label(
                    RichText::new(
                        "Inicie, pare ou pause o CLP para registrar transições, falhas e avisos.",
                    )
                    .size(11.5)
                    .color(p.sub),
                );
            }
            return;
        }
        let filter = self.cpu_diagnostics.filter;
        let visible: Vec<&CpuEvent> = events
            .iter()
            .rev()
            .filter(|event| filter.is_none_or(|class| event.class == class))
            .collect();
        if visible.is_empty() {
            ui.label(
                RichText::new(format!(
                    "Nenhum evento da classe {}.",
                    filter.map_or("", class_label)
                ))
                .size(12.5)
                .color(p.sub),
            );
            return;
        }
        let footer = if self.look.explanations() { 28.0 } else { 0.0 };
        let mut clicked: Option<DiagnosticOrigin> = None;
        ScrollArea::vertical()
            .id_salt("cpu_diagnostics_list")
            .max_height((ui.available_height() - footer).max(45.0))
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                for event in visible {
                    if Self::cpu_diagnostic_row(ui, &p, event).is_some() {
                        clicked = Some(event.origin.clone());
                    }
                    ui.add_space(3.0);
                }
            });
        if self.look.explanations() {
            ui.separator();
            ui.label(
                RichText::new(
                    "Clique em um evento com origem para ir à rede ou linha correspondente.",
                )
                .size(11.5)
                .color(p.sub),
            );
        }
        if let Some(origin) = clicked {
            self.jump_to_cpu_origin(&origin);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, RawInput, Rect, pos2, vec2};
    use std::error::Error;

    type TestResult = Result<(), Box<dyn Error>>;

    fn project(st: Option<&str>) -> Result<Project, Box<dyn Error>> {
        let mut project = Project::free("Diagnóstico CPU GUI", "siemens")?;
        project.program = "NO(I0.0) COIL(Q0.0)\nNO(I0.1) COIL(Q0.1)".parse()?;
        project.st = st.map(str::to_owned);
        Ok(project)
    }

    fn project_with_st() -> Result<Project, Box<dyn Error>> {
        project(Some("VAR X : INT; END_VAR\nX := 1;"))
    }

    fn render_shapes(
        app: &mut Workbench,
        ctx: &Context,
        events: Vec<egui::Event>,
    ) -> Vec<egui::epaint::ClippedShape> {
        let mut raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 880.0))),
            ..Default::default()
        };
        raw.events = events;
        let mut output = ctx.run_ui(raw, |ui| app.show(ui));
        output.textures_delta.clear();
        output.shapes
    }

    fn texts(app: &mut Workbench, ctx: &Context) -> Vec<String> {
        render_shapes(app, ctx, vec![])
            .iter()
            .filter_map(|item| match &item.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    fn click_text(app: &mut Workbench, ctx: &Context, target: &str) -> TestResult {
        let pos = render_shapes(app, ctx, vec![])
            .iter()
            .find_map(|item| match &item.shape {
                egui::Shape::Text(text) if text.galley.text() == target => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            })
            .ok_or_else(|| format!("missing widget {target}"))?;
        for pressed in [true, false] {
            render_shapes(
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
        Ok(())
    }

    #[test]
    fn panel_filters_by_class_shows_virtual_clock_and_jumps_to_network() -> TestResult {
        let mut app = Workbench::new(project_with_st()?)?;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        // Workbench::new leaves the PLC in RUN and logs STOP -> RUN at t = 0.
        app.sim.tick(false)?;
        app.sim.record_hot_swap_refused("teste de diagnóstico");
        app.sim.plc.timing.watchdog_us = 1;
        assert!(app.sim.tick(false).is_err());
        let snapshot = app.sim.diagnostics();
        let fault_message = snapshot.events[2].message.clone();
        assert_eq!(snapshot.len(), 3);
        assert_eq!(snapshot.events[0].class, DiagnosticClass::Info);
        assert_eq!(snapshot.events[1].class, DiagnosticClass::Warning);
        assert_eq!(snapshot.events[2].class, DiagnosticClass::Fault);
        assert_eq!(snapshot.events[2].origin.network, Some(0));

        app.reveal(Pane::CpuDiagnostics);
        for _ in 0..2 {
            render_shapes(&mut app, &ctx, vec![]);
        }
        let shown = texts(&mut app, &ctx);
        for expected in [
            "Diagnóstico da CPU",
            "3/128 eventos · relógio virtual",
            "Todos (3)",
            "Info (1)",
            "Aviso (1)",
            "Falha (1)",
            "Watchdog excedido na rede 1",
            "origem: rede 1",
            "0.010 s",
            "scan 1",
        ] {
            assert!(
                shown.iter().any(|text| text.contains(expected)),
                "missing {expected:?} in {shown:?}"
            );
        }

        click_text(&mut app, &ctx, "Falha (1)")?;
        let fault_only = texts(&mut app, &ctx);
        assert!(
            fault_only
                .iter()
                .any(|text| text.contains("Watchdog excedido na rede 1"))
        );
        assert!(
            !fault_only
                .iter()
                .any(|text| text.contains("Online edit recusado"))
        );

        click_text(&mut app, &ctx, "Aviso (1)")?;
        let warning_only = texts(&mut app, &ctx);
        assert!(
            warning_only
                .iter()
                .any(|text| text.contains("Online edit recusado"))
        );
        assert!(
            !warning_only
                .iter()
                .any(|text| text.contains("Watchdog excedido"))
        );

        click_text(&mut app, &ctx, "Todos (3)")?;
        app.editor.selected = Cursor::root(1, 0);
        click_text(&mut app, &ctx, &fault_message)?;
        assert_eq!(app.editor.selected.rung, 0);
        assert_eq!(app.scroll_to_rung, Some(0));
        Ok(())
    }

    #[test]
    fn cpu_origin_jumps_to_st_line_text_line_and_ignores_pou() -> TestResult {
        let mut app = Workbench::new(project_with_st()?)?;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        let mut bad = app.editor.project.clone();
        bad.st = Some("VAR X : INT; END_VAR\nX := ;".into());
        assert!(app.sim.hot_swap(&bad).is_err());
        let events = app.sim.diagnostics().events;
        let event = events
            .iter()
            .rev()
            .find(|event| event.code == clp_scenario::DiagnosticCode::HotSwapRefused)
            .ok_or("missing refused online edit")?;
        assert_eq!(event.origin.line, Some(2));

        let mut st_app = app;
        assert!(st_app.jump_to_cpu_origin(&event.origin));
        assert!(matches!(st_app.page, Page::St));
        assert_eq!(st_app.st_jump_line, Some(2));
        render_shapes(&mut st_app, &ctx, vec![]);
        assert_eq!(st_app.st_jump_line, None, "the ST editor consumes the jump");

        let mut text_app = Workbench::new(project(None)?)?;
        assert!(text_app.jump_to_cpu_origin(&DiagnosticOrigin::line(2)));
        assert!(matches!(text_app.page, Page::Text));
        let offset = text_app
            .take_diagnostic_line_jump()
            .ok_or("missing text line jump")?;
        let tail: String = text_app.source.chars().skip(offset).take(8).collect();
        assert_eq!(tail, "NO(I0.1)");

        let mut untouched = Workbench::new(project(None)?)?;
        assert!(!untouched.jump_to_cpu_origin(&DiagnosticOrigin::line(1).with_pou("MeuFB")));
        assert!(matches!(untouched.page, Page::Ladder));
        assert!(!untouched.jump_to_cpu_origin(&DiagnosticOrigin::address("coil 3")));
        Ok(())
    }

    #[test]
    fn cpu_origin_st_jump_returns_from_pou_body_to_main_st() -> TestResult {
        use super::super::st::StTarget;
        use clp_scenario::{Pou, PouBody, PouInterface, PouType, PouVar};

        let mut project = Project::free("Diagnóstico CPU POU", "siemens")?;
        project.program = Diagram::default();
        project.st = Some("VAR Inst : Latch; END_VAR\nInst(In := I0.0, Out => Q0.0);".into());
        let interface = PouInterface {
            inputs: vec![PouVar::new("In", PouType::Bool)],
            outputs: vec![PouVar::new("Out", PouType::Bool)],
            ..PouInterface::default()
        };
        project.pous = vec![Pou::function_block(
            "Latch",
            interface,
            PouBody::St("Out := In;".into()),
        )];
        let mut app = Workbench::new(project)?;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        assert!(app.open_st_pou("Latch"));
        assert_eq!(app.st_target, StTarget::Pou("Latch".into()));

        assert!(app.jump_to_cpu_origin(&DiagnosticOrigin::line(2)));
        assert!(matches!(app.page, Page::St));
        assert_eq!(app.st_target, StTarget::Main);
        assert_eq!(app.st_jump_line, Some(2));
        render_shapes(&mut app, &ctx, vec![]);
        assert_eq!(
            app.st_jump_line, None,
            "the Main ST editor consumes the jump"
        );
        assert_eq!(
            app.st_source,
            app.editor.project.st.clone().unwrap_or_default()
        );
        Ok(())
    }

    #[test]
    fn empty_diagnostics_panel_explains_the_ring() -> TestResult {
        let mut app = Workbench::new(project(None)?)?;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        app.sim.clear_diagnostics();
        app.reveal(Pane::CpuDiagnostics);
        for _ in 0..2 {
            render_shapes(&mut app, &ctx, vec![]);
        }
        let shown = texts(&mut app, &ctx);
        assert!(
            shown
                .iter()
                .any(|text| text == "Nenhum evento de diagnóstico registrado.")
        );
        Ok(())
    }
}
