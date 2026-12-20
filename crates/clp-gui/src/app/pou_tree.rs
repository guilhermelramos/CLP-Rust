//! Árvore de POUs do projeto: programa principal, blocos de função (FB) e
//! funções (FC) do usuário, com a interface declarada, o corpo e as chamadas.
//! A leitura acompanha `Project::all_pous()`; abrir um programa leva ao editor.

use super::*;
use clp_scenario::{Pou, PouBody, PouKind, PouSection};

/// Editor destination of a POU tree entry's "Abrir no editor" button.
#[derive(Clone, Debug, PartialEq, Eq)]
enum OpenTarget {
    Ladder,
    MainSt,
    PouSt(String),
}

/// Program Main/Main_ST open the main Ladder/ST buffers; user POUs with a
/// Structured Text body open their own ST buffer. Ladder POU bodies are
/// read-only here and expose no editor button.
fn editor_target(pou: &Pou) -> Option<OpenTarget> {
    if pou.kind == PouKind::Program && (pou.name == "Main" || pou.name == "Main_ST") {
        return Some(match pou.body {
            PouBody::Ladder(_) => OpenTarget::Ladder,
            PouBody::St(_) => OpenTarget::MainSt,
        });
    }
    match pou.body {
        PouBody::St(_) => Some(OpenTarget::PouSt(pou.name.clone())),
        PouBody::Ladder(_) => None,
    }
}

/// Texto amigável do tipo de POU para a etiqueta da árvore.
fn kind_badge(kind: PouKind) -> &'static str {
    match kind {
        PouKind::Program => "PROGRAM",
        PouKind::FunctionBlock => "FB",
        PouKind::Function => "FC",
    }
}

fn kind_color(kind: PouKind, p: &Palette) -> Color32 {
    match kind {
        PouKind::Program => p.blue,
        PouKind::FunctionBlock => p.live,
        PouKind::Function => p.amber,
    }
}

fn body_label(body: &PouBody) -> (&'static str, String) {
    match body {
        PouBody::Ladder(diagram) => {
            let rungs = diagram.rungs.len();
            (
                "Ladder",
                format!("{rungs} {}", if rungs == 1 { "rede" } else { "redes" }),
            )
        }
        PouBody::St(source) => {
            let lines = source
                .lines()
                .filter(|line| !line.trim().is_empty())
                .count();
            (
                "Texto Estruturado",
                format!("{lines} {}", if lines == 1 { "linha" } else { "linhas" }),
            )
        }
    }
}

/// Chamadas de FB (`USE(instância, Tipo, ...)`) e de FC (`FC(Nome, ...)`) no
/// corpo Ladder, na ordem em que aparecem e sem repetir a mesma assinatura.
fn ladder_calls(diagram: &Diagram) -> Vec<String> {
    fn walk(elements: &[Element], calls: &mut Vec<String>) {
        for element in elements {
            match element {
                Element::Block { op, args } => {
                    let upper = op.to_ascii_uppercase();
                    let call = if upper == "USE" && args.len() >= 2 {
                        Some(format!("USE {} : {}", args[0], args[1]))
                    } else if upper == "FC" && !args.is_empty() {
                        Some(format!("FC {}", args[0]))
                    } else {
                        None
                    };
                    if let Some(call) = call
                        && !calls.contains(&call)
                    {
                        calls.push(call);
                    }
                }
                Element::Parallel(branches) => {
                    for branch in branches {
                        walk(branch, calls);
                    }
                }
            }
        }
    }
    let mut calls = Vec::new();
    for rung in &diagram.rungs {
        walk(&rung.elements, &mut calls);
    }
    calls
}

impl Workbench {
    /// Painel acoplável com a árvore de POUs do projeto aberto.
    pub(super) fn pou_tree_panel(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let pous = self.editor.project.all_pous();
        let programs = pous
            .iter()
            .filter(|pou| pou.kind == PouKind::Program)
            .count();
        let blocks = pous
            .iter()
            .filter(|pou| pou.kind == PouKind::FunctionBlock)
            .count();
        let functions = pous
            .iter()
            .filter(|pou| pou.kind == PouKind::Function)
            .count();
        let mut open: Option<OpenTarget> = None;

        ui.label(label(self.look.pane_title(Pane::Pous), 16.0, p.ink));
        ui.label(
            RichText::new(format!(
                "{programs} programa(s) · {blocks} bloco(s) de função · {functions} função(ões)"
            ))
            .size(11.5)
            .color(p.sub),
        );
        ui.separator();
        ScrollArea::vertical()
            .auto_shrink([false; 2])
            .id_salt("pou-tree")
            .show(ui, |ui| {
                for (index, pou) in pous.iter().enumerate() {
                    pou_entry(ui, &p, pou, index, &self.sim.instance_dbs, &mut open);
                    ui.add_space(2.0);
                }
                if self.editor.project.pous.is_empty() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Este projeto ainda não tem blocos de função (FB) nem funções (FC) do usuário. O programa principal continua disponível acima.",
                        )
                        .size(12.0)
                        .color(p.sub),
                    );
                }
            });

        if let Some(target) = open {
            let opened = match target {
                OpenTarget::Ladder => self.page == Page::Ladder || self.switch_page(Page::Ladder),
                OpenTarget::MainSt => {
                    self.open_st_main();
                    self.page == Page::St
                }
                OpenTarget::PouSt(name) => self.open_st_pou(&name),
            };
            if opened {
                self.focus(Pane::Editor);
            }
        }
    }
}

fn pou_entry(
    ui: &mut Ui,
    p: &Palette,
    pou: &Pou,
    index: usize,
    instances: &clp_scenario::InstanceDbs,
    open: &mut Option<OpenTarget>,
) {
    let id = ui.make_persistent_id(("pou-tree-entry", index, &pou.name));
    let (language, detail) = body_label(&pou.body);
    let state =
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true);
    let mut toggle = false;
    let mut header = state.show_header(ui, |ui| {
        ui.label(
            RichText::new(kind_badge(pou.kind))
                .monospace()
                .strong()
                .size(11.0)
                .color(kind_color(pou.kind, p)),
        );
        ui.add_space(6.0);
        if ui
            .add(
                egui::Label::new(RichText::new(&pou.name).strong().size(13.5).color(p.ink))
                    .sense(egui::Sense::click()),
            )
            .clicked()
        {
            toggle = true;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(language).monospace().size(11.0).color(p.sub));
        });
    });
    if toggle {
        header.toggle();
    }
    let is_open = header.is_open();
    header.body(|ui| {
        if !pou.comment.trim().is_empty() {
            ui.label(RichText::new(pou.comment.trim()).size(12.0).color(p.sub));
        }
        if !pou.interface.is_empty() {
            ui.add_space(2.0);
            ui.label(RichText::new("Interface").strong().size(12.0).color(p.sub));
            for section in [
                PouSection::Input,
                PouSection::Output,
                PouSection::InOut,
                PouSection::Local,
                PouSection::Temp,
            ] {
                let vars = pou.interface.section(section);
                if vars.is_empty() {
                    continue;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(section.as_str())
                            .monospace()
                            .size(11.0)
                            .color(p.blue),
                    );
                    for var in vars {
                        let mut text = format!("{} : {}", var.name, var.ty.name());
                        if let Some(initial) = &var.initial {
                            text.push_str(&format!(" := {initial}"));
                        }
                        ui.label(RichText::new(text).monospace().size(11.5).color(p.ink));
                        if !var.comment.trim().is_empty() {
                            ui.label(
                                RichText::new(format!("// {}", var.comment.trim()))
                                    .size(11.0)
                                    .color(p.sub),
                            );
                        }
                    }
                });
            }
        }
        ui.add_space(2.0);
        ui.label(
            RichText::new(format!("Corpo: {language} · {detail}"))
                .size(12.0)
                .color(p.sub),
        );
        if let PouBody::Ladder(diagram) = &pou.body {
            let calls = ladder_calls(diagram);
            if !calls.is_empty() {
                ui.add_space(2.0);
                ui.label(RichText::new("Chamadas").strong().size(12.0).color(p.sub));
                for call in calls {
                    ui.label(RichText::new(call).monospace().size(11.5).color(p.amber));
                }
            }
        }
        if pou.kind == PouKind::FunctionBlock {
            let own_instances: Vec<_> = instances
                .instances()
                .filter(|instance| instance.type_name == pou.name)
                .collect();
            if !own_instances.is_empty() {
                ui.add_space(2.0);
                ui.label(
                    RichText::new("Instâncias compiladas")
                        .strong()
                        .size(12.0)
                        .color(p.sub),
                );
                for instance in own_instances {
                    let mut extra = Vec::new();
                    if !instance.timers.is_empty() {
                        extra.push(format!("{} timer(s)", instance.timers.len()));
                    }
                    if !instance.counters.is_empty() {
                        extra.push(format!("{} contador(es)", instance.counters.len()));
                    }
                    let suffix = if extra.is_empty() {
                        String::new()
                    } else {
                        format!(" · {}", extra.join(" · "))
                    };
                    ui.label(
                        RichText::new(format!(
                            "{} · DB{} · {} campo(s){suffix}",
                            instance.name,
                            instance.number,
                            instance.fields.len()
                        ))
                        .monospace()
                        .size(11.5)
                        .color(p.ink),
                    );
                }
            }
        }
        if let Some(target) = editor_target(pou) {
            ui.add_space(2.0);
            let button = ui.small_button("Abrir no editor");
            let button = match &target {
                OpenTarget::Ladder => {
                    button.on_hover_text("Abrir o programa principal no editor Ladder")
                }
                OpenTarget::MainSt => {
                    button.on_hover_text("Abrir o Main ST na aba Texto Estruturado")
                }
                OpenTarget::PouSt(name) => button.on_hover_text(format!(
                    "Abrir o corpo Texto Estruturado do POU {name} na aba Texto Estruturado"
                )),
            };
            if button.clicked() {
                *open = Some(target);
            }
        }
    });
    if is_open {
        ui.add_space(1.0);
    }
}
