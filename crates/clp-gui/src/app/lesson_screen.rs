//! Tela de aulas da F5: catálogo declarativo (`clp_scenario::lesson`), teoria,
//! dicas progressivas, cenários de teste e o botão **Validar Solução**, que roda
//! cada cenário no motor virtual sem tocar na simulação ao vivo.

use super::*;
use clp_scenario::Project;
use clp_scenario::lesson::{
    Borne, LessonCategory, LessonLevel, LessonReport, LessonSpec, PhysicalContact,
    all as all_lessons,
};
use std::sync::OnceLock;

#[derive(Clone)]
struct CatalogEntry {
    id: &'static str,
    category: LessonCategory,
    spec: std::result::Result<LessonSpec, String>,
}

fn catalog() -> &'static [CatalogEntry] {
    static CATALOG: OnceLock<Vec<CatalogEntry>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        all_lessons()
            .map(|lesson| CatalogEntry {
                id: lesson.id,
                category: lesson.category,
                spec: lesson.spec().map_err(|error| error.to_string()),
            })
            .collect()
    })
}

/// Uma verificação de cenário da última validação.
#[derive(Debug, Clone)]
pub(super) struct ScenarioOutcome {
    pub(super) name: String,
    pub(super) passed: bool,
    /// `falha_msg` da aula ou o erro de compilação do cenário.
    pub(super) message: String,
    /// Verificações que falharam, na ordem do relatório.
    pub(super) details: Vec<String>,
    pub(super) hints: Vec<String>,
}

/// Resultado da última execução de **Validar Solução**.
#[derive(Debug, Clone)]
pub(super) struct LessonValidation {
    pub(super) revision: u64,
    pub(super) lesson_id: String,
    pub(super) outcomes: Vec<ScenarioOutcome>,
    pub(super) stars: u8,
    pub(super) feedback: String,
    pub(super) message: String,
    pub(super) all_passed: bool,
}

#[derive(Debug, Clone, Default)]
pub(super) struct LessonScreen {
    pub(super) open: bool,
    pub(super) selected: Option<String>,
    pub(super) show_all: bool,
    pub(super) hint_level: usize,
    pub(super) result: Option<LessonValidation>,
    pub(super) notice: Option<String>,
    followed: Option<String>,
}

fn category_label(category: LessonCategory) -> &'static str {
    match category {
        LessonCategory::Track => "Trilha",
        LessonCategory::Guided => "Aula guiada",
        LessonCategory::Challenge => "Desafio",
        LessonCategory::Mini => "Mini-aula",
    }
}

fn level_label(level: LessonLevel) -> &'static str {
    match level {
        LessonLevel::Basic => "Básico",
        LessonLevel::Intermediate => "Intermediário",
        LessonLevel::Advanced => "Avançado",
    }
}

fn contact_label(contact: PhysicalContact) -> &'static str {
    match contact {
        PhysicalContact::NormallyOpen => "NA",
        PhysicalContact::NormallyClosed => "NF",
    }
}

fn borne_summary(borne: &Borne) -> String {
    let mut parts = Vec::new();
    if let Some(symbol) = &borne.simbolo {
        parts.push(symbol.clone());
    }
    if let Some(entrada) = &borne.entrada {
        parts.push(entrada.clone());
    }
    if let Some(saida) = &borne.saida {
        parts.push(format!("saída {saida}"));
    }
    if let Some(port) = &borne.porta {
        parts.push(format!("porta {port}"));
    }
    if let Some(kind) = borne.tipo {
        parts.push(kind.label().to_owned());
    }
    if let Some(contact) = borne.contact {
        parts.push(contact_label(contact).to_owned());
    }
    if let Some(role) = &borne.papel {
        parts.push(role.clone());
    }
    parts.join(" · ")
}

/// Identifica a aula declarativa aberta pela combinação de título e planta do
/// projeto (os projetos montados por `LessonSpec::starter`/`solution` e
/// `practice_starter` usam os dois campos do `[meta]`).
pub(super) fn identify_lesson(project: &Project) -> Option<&'static str> {
    let scenario = project.scenario().ok()?;
    catalog()
        .iter()
        .find(|entry| {
            entry.spec.as_ref().is_ok_and(|spec| {
                spec.meta.title == scenario.name && spec.meta.planta == scenario.plant
            })
        })
        .map(|entry| entry.id)
}

fn outcomes_from_report(report: &LessonReport) -> Vec<ScenarioOutcome> {
    report
        .scenarios
        .iter()
        .map(|scenario| {
            let hints = scenario.dicas.clone();
            let mut details = Vec::new();
            if !scenario.passed {
                if scenario.checks_total > 0 {
                    details.push(format!(
                        "{}/{} verificações passaram ({}%)",
                        scenario.checks_passed, scenario.checks_total, scenario.nota
                    ));
                }
                if let Some(at) = scenario.failed_at_ms {
                    details.push(format!("Primeira falha em {at} ms"));
                }
                if scenario.failures.is_empty() {
                    // Erro de compilação/execução: o motor deixa `failures` vazio
                    // e coloca o texto do erro em `observed`/`falha_msg`.
                    for observed in &scenario.observed {
                        if !observed.is_empty() {
                            details.push(observed.clone());
                        }
                    }
                } else {
                    for failure in &scenario.failures {
                        let mut line = format!("{} ms", failure.em_ms);
                        let message = failure.mensagem.trim();
                        if !message.is_empty() {
                            line.push_str(&format!(" · {message}"));
                        }
                        line.push_str(&format!(" · esperado: {}", failure.esperado));
                        if !failure.observado.is_empty() {
                            line.push_str(&format!(
                                " · observado: {}",
                                failure.observado.join(", ")
                            ));
                        }
                        details.push(line);
                    }
                }
            }
            let message = if scenario.passed {
                String::new()
            } else {
                scenario.falha_msg.clone().unwrap_or_default()
            };
            ScenarioOutcome {
                name: scenario.nome.clone(),
                passed: scenario.passed,
                message,
                details,
                hints,
            }
        })
        .collect()
}

impl Workbench {
    /// Abre a tela de aulas; se o projeto atual veio de uma aula declarativa,
    /// ela já fica selecionada.
    pub(super) fn open_lesson_screen(&mut self) {
        self.lesson_screen.open = true;
        let active = identify_lesson(&self.editor.project);
        if self.lesson_screen.selected.is_none() {
            self.lesson_screen.selected = active
                .map(str::to_owned)
                .or_else(|| catalog().first().map(|entry| entry.id.to_owned()));
        }
        // Se o projeto aberto veio do acervo convertido (fora da trilha), abre a
        // lista completa para a aula atual continuar visível e selecionada.
        if let Some(id) = active
            && catalog()
                .iter()
                .any(|entry| entry.id == id && entry.category != LessonCategory::Track)
        {
            self.lesson_screen.show_all = true;
        }
    }

    pub(super) fn select_lesson(&mut self, id: &str) {
        if self.lesson_screen.selected.as_deref() != Some(id) {
            self.lesson_screen.selected = Some(id.to_owned());
            self.lesson_screen.hint_level = 0;
            self.lesson_screen.result = None;
            self.lesson_screen.notice = None;
        }
    }

    /// Carrega a solução de referência (`practice == false`) ou o projeto para
    /// praticar do zero (`practice == true`): mesma planta, painel, fiação, tags
    /// e perfil, mas com o programa em branco mesmo quando a aula define código
    /// inicial.
    pub(super) fn open_declarative_lesson(&mut self, id: &str, practice: bool) {
        let Some(entry) = catalog().iter().find(|entry| entry.id == id) else {
            self.lesson_screen.notice = Some(format!("Aula não encontrada: {id}"));
            return;
        };
        let spec = match &entry.spec {
            Ok(spec) => spec,
            Err(error) => {
                let text = format!("Não foi possível ler a aula '{id}': {error}");
                self.log(text.clone(), true);
                self.lesson_screen.notice = Some(text);
                return;
            }
        };
        let profile = self.editor.project.profile.clone();
        let built = if practice {
            spec.practice_starter_in(profile)
                .or_else(|_| spec.practice_starter())
        } else {
            spec.solution_in(profile).or_else(|_| spec.solution())
        };
        match built {
            Ok(project) => {
                self.lesson_screen.selected = Some(id.to_owned());
                self.lesson_screen.followed = Some(id.to_owned());
                self.lesson_screen.result = None;
                self.lesson_screen.hint_level = 0;
                self.lesson_screen.notice = None;
                let after = if practice {
                    AfterOpen::Practice
                } else {
                    AfterOpen::None
                };
                self.request_open_then(project, None, after);
            }
            Err(error) => {
                let text = format!("Não foi possível abrir a aula '{id}': {error}");
                self.log(text.clone(), true);
                self.lesson_screen.notice = Some(text);
            }
        }
    }

    /// Roda todos os cenários de teste da aula selecionada pelo motor oficial
    /// (`LessonSpec::validate_solution_with_hints`), sem tocar na simulação ao
    /// vivo, e grava a tentativa no progresso versionado.
    pub(super) fn validate_lesson_solution(&mut self) {
        self.lesson_screen.notice = None;
        let Some(id) = self.lesson_screen.selected.clone() else {
            self.lesson_screen.notice = Some("Escolha uma aula para validar.".into());
            return;
        };
        let Some(entry) = catalog().iter().find(|entry| entry.id == id) else {
            self.lesson_screen.notice = Some(format!("Aula não encontrada: {id}"));
            return;
        };
        let spec = match &entry.spec {
            Ok(spec) => spec,
            Err(error) => {
                self.lesson_screen.notice =
                    Some(format!("Não foi possível ler a aula '{id}': {error}"));
                return;
            }
        };
        if !self.commit_text() {
            self.lesson_screen.notice =
                Some("O texto Ladder tem um erro. Corrija-o antes de validar.".into());
            self.lesson_screen.result = None;
            return;
        }
        let revision = self.editor.revision;
        let hints_used = u32::try_from(self.lesson_screen.hint_level).unwrap_or(u32::MAX);
        let report = match spec.validate_solution_with_hints(&self.editor.project, hints_used) {
            Ok(report) => report,
            Err(error) => {
                let text = format!("Não foi possível validar: {error}");
                self.log(text.clone(), true);
                self.lesson_screen.notice = Some(text);
                self.lesson_screen.result = None;
                return;
            }
        };
        if self.progress_persist {
            let saved = platform::save_lesson_validation(&id, &report, platform::now_ms());
            if let Some(updated) = self.record_result(saved) {
                self.progress = updated;
            }
        } else {
            self.progress.record_lesson_validation(&id, &report);
        }
        let outcomes = outcomes_from_report(&report);
        let total = report.scenarios.len();
        let passed_count = report.completed();
        let all_passed = report.passed();
        let stars = report.stars;
        let feedback = report.feedback.clone();
        let message = if total == 0 {
            "Nenhum cenário de teste nesta aula".into()
        } else {
            format!("{passed_count} de {total} cenários passaram")
        };
        let log_text = if all_passed {
            format!(
                "Validar Solução ({id}): {message} · {}",
                trail::star_glyphs(stars)
            )
        } else {
            format!("Validar Solução ({id}): {message}")
        };
        self.log(log_text, !all_passed);
        self.lesson_screen.result = Some(LessonValidation {
            revision,
            lesson_id: id,
            outcomes,
            stars,
            feedback,
            message,
            all_passed,
        });
    }

    /// Janela da tela de aulas: catálogo/trilha à esquerda e detalhe da aula à
    /// direita, com cenários, dicas e o botão **Validar Solução**.
    pub(super) fn lesson_window(&mut self, ctx: &egui::Context) {
        if !self.lesson_screen.open {
            return;
        }
        let active = identify_lesson(&self.editor.project).map(str::to_owned);
        if active != self.lesson_screen.followed {
            self.lesson_screen.followed = active.clone();
            self.lesson_screen.hint_level = 0;
            self.lesson_screen.result = None;
            self.lesson_screen.notice = None;
            if let Some(id) = active {
                self.lesson_screen.selected = Some(id);
            }
        }

        let mut open = self.lesson_screen.open;
        let mut selected = self.lesson_screen.selected.clone();
        let mut show_all = self.lesson_screen.show_all;
        let mut hint_level = self.lesson_screen.hint_level;
        let result = self.lesson_screen.result.clone();
        let notice = self.lesson_screen.notice.clone();
        let stars_map = self.progress.stars.clone();
        let revision = self.editor.revision;
        let track_exists = !clp_scenario::lesson::TRACK_LESSONS.is_empty();
        let entries: Vec<&CatalogEntry> = catalog()
            .iter()
            .filter(|entry| !track_exists || show_all || entry.category == LessonCategory::Track)
            .collect();
        if let Some(id) = selected.as_deref()
            && !entries.iter().any(|entry| entry.id == id)
        {
            selected = entries.first().map(|entry| entry.id.to_owned());
        }
        if selected.is_none() {
            selected = entries.first().map(|entry| entry.id.to_owned());
        }

        let mut select: Option<String> = None;
        let mut validate = false;
        let mut open_solution: Option<String> = None;
        let mut practice: Option<String> = None;
        let screen = ctx.content_rect();
        let width = (screen.width() - 40.0).clamp(360.0, 860.0);
        let height = (screen.height() - 36.0).clamp(240.0, 600.0);
        let body_height = (height - 76.0).max(120.0);
        let list_width = (width * 0.34).clamp(150.0, 270.0);

        egui::Window::new("Tela de aulas")
            .open(&mut open)
            .collapsible(false)
            .default_size(egui::vec2(width, height))
            .show(ctx, |ui| {
                let p = palette(ui);
                ui.horizontal_wrapped(|ui| {
                    ui.label(label("Aprender praticando", 13.0, p.sub));
                    if track_exists {
                        let label_all = if show_all {
                            "Ver só a trilha"
                        } else {
                            "Ver todas as aulas"
                        };
                        if ui.small_button(label_all).clicked() {
                            show_all = !show_all;
                        }
                    } else {
                        ui.label(
                            RichText::new(
                                "A trilha nova ainda não tem aulas próprias; mostrando o acervo convertido.",
                            )
                            .size(11.5)
                            .color(p.sub),
                        );
                    }
                    ui.separator();
                    ui.label(
                        RichText::new(format!("{} aula(s) no catálogo", entries.len()))
                            .size(11.5)
                            .color(p.sub),
                    );
                });
                ui.separator();
                let selected_id = selected.clone().unwrap_or_default();
                let selected_entry = entries
                    .iter()
                    .copied()
                    .find(|entry| entry.id == selected_id)
                    .or_else(|| entries.first().copied());
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(list_width, body_height),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ScrollArea::vertical()
                                .id_salt("lesson-catalog-list")
                                .max_height(body_height)
                                .show(ui, |ui| {
                                    for entry in &entries {
                                        let title = entry
                                            .spec
                                            .as_ref()
                                            .map_or_else(|_| entry.id.to_owned(), |spec| {
                                                spec.meta.title.clone()
                                            });
                                        let is_selected = entry.id == selected_id;
                                        ui.horizontal(|ui| {
                                            if ui
                                                .selectable_label(is_selected, &title)
                                                .on_hover_text(format!(
                                                    "{} · {}",
                                                    category_label(entry.category),
                                                    entry.id
                                                ))
                                                .clicked()
                                            {
                                                select = Some(entry.id.to_owned());
                                            }
                                            let stars = stars_map
                                                .get(entry.id)
                                                .copied()
                                                .unwrap_or(0);
                                            if stars > 0 {
                                                ui.label(label(
                                                    trail::star_glyphs(stars),
                                                    12.0,
                                                    p.amber,
                                                ));
                                            }
                                        });
                                        let kind = match &entry.spec {
                                            Ok(spec) => format!(
                                                "{} · {}",
                                                category_label(entry.category),
                                                level_label(spec.meta.nivel)
                                            ),
                                            Err(_) => {
                                                format!("{} · erro de leitura", category_label(entry.category))
                                            }
                                        };
                                        ui.label(RichText::new(kind).size(10.5).color(p.sub));
                                        ui.add_space(3.0);
                                    }
                                });
                        },
                    );
                    ui.separator();
                    let detail_width = ui.available_width().max(180.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(detail_width, body_height),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ScrollArea::vertical()
                                .id_salt("lesson-detail")
                                .max_height((body_height - 42.0).max(80.0))
                                .show(ui, |ui| {
                                    let Some(entry) = selected_entry else {
                                        ui.label(label(
                                            "Nenhuma aula disponível no catálogo.",
                                            13.0,
                                            p.sub,
                                        ));
                                        return;
                                    };
                                    let spec = match &entry.spec {
                                        Ok(spec) => spec,
                                        Err(error) => {
                                            ui.label(label(
                                                format!("Não foi possível ler esta aula: {error}"),
                                                13.0,
                                                p.red,
                                            ));
                                            return;
                                        }
                                    };
                                    ui.label(label(&spec.meta.title, 16.0, p.ink));
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(label(
                                            category_label(entry.category),
                                            12.0,
                                            p.blue,
                                        ));
                                        ui.label(label(
                                            level_label(spec.meta.nivel),
                                            12.0,
                                            p.amber,
                                        ));
                                        if let Some(duration) = &spec.meta.duracao {
                                            ui.label(label(duration, 12.0, p.sub));
                                        }
                                        let language = match spec.meta.linguagem {
                                            clp_scenario::lesson::LessonLanguage::Ladder => "Ladder",
                                            clp_scenario::lesson::LessonLanguage::St => {
                                                "Texto Estruturado"
                                            }
                                        };
                                        ui.label(label(language, 12.0, p.sub));
                                    });
                                    ui.add_space(4.0);
                                    if !spec.meta.objective.trim().is_empty() {
                                        ui.label(label("Objetivo", 12.5, p.blue));
                                        ui.label(
                                            RichText::new(spec.meta.objective.trim())
                                                .size(12.5)
                                                .color(p.ink),
                                        );
                                        ui.add_space(4.0);
                                    }
                                    if !spec.teoria.resumo.trim().is_empty()
                                        && spec.teoria.resumo.trim() != spec.meta.objective.trim()
                                    {
                                        ui.label(label("Resumo", 12.5, p.blue));
                                        ui.label(
                                            RichText::new(spec.teoria.resumo.trim())
                                                .size(12.5)
                                                .color(p.ink),
                                        );
                                        ui.add_space(4.0);
                                    }
                                    if !spec.bornes.is_empty() {
                                        egui::CollapsingHeader::new(label(
                                            format!("Bornes e sinais ({})", spec.bornes.len()),
                                            12.0,
                                            p.sub,
                                        ))
                                        .id_salt(("lesson-bornes", entry.id))
                                        .default_open(false)
                                        .show(ui, |ui| {
                                            for borne in &spec.bornes {
                                                let summary = borne_summary(borne);
                                                if !summary.is_empty() {
                                                    ui.label(
                                                        RichText::new(summary)
                                                            .monospace()
                                                            .size(11.0)
                                                            .color(p.ink),
                                                    );
                                                }
                                            }
                                        });
                                        ui.add_space(3.0);
                                    }

                                    let current_result = result.as_ref().filter(|result| {
                                        result.lesson_id == selected_id
                                            && result.revision == revision
                                    });
                                    let hints: Vec<String> = if !spec.teoria.dicas.is_empty() {
                                        spec.teoria.dicas.clone()
                                    } else {
                                        current_result.map_or_else(Vec::new, |result| {
                                            result
                                                .outcomes
                                                .iter()
                                                .filter(|outcome| !outcome.passed)
                                                .flat_map(|outcome| outcome.hints.iter().cloned())
                                                .collect()
                                        })
                                    };
                                    if !hints.is_empty() {
                                        ui.horizontal_wrapped(|ui| {
                                            if hint_level < hints.len() {
                                                if ui
                                                    .add(button("Pedir dica", p.amber))
                                                    .clicked()
                                                {
                                                    hint_level += 1;
                                                }
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{hint_level} de {} dica(s)",
                                                        hints.len()
                                                    ))
                                                    .size(11.5)
                                                    .color(p.sub),
                                                );
                                            } else {
                                                ui.label(label(
                                                    "Todas as dicas abertas",
                                                    12.0,
                                                    p.sub,
                                                ));
                                            }
                                        });
                                        for (index, hint) in
                                            hints.iter().take(hint_level.min(hints.len())).enumerate()
                                        {
                                            ui.label(
                                                RichText::new(format!("Dica {}: {hint}", index + 1))
                                                    .size(12.0)
                                                    .color(p.ink),
                                            );
                                        }
                                        ui.add_space(4.0);
                                    }

                                    if let Some(result) = current_result {
                                        ui.add_space(3.0);
                                        let summary = if result.all_passed && result.stars > 0 {
                                            format!(
                                                "{} · {}",
                                                result.message,
                                                trail::star_glyphs(result.stars)
                                            )
                                        } else {
                                            result.message.clone()
                                        };
                                        ui.label(label(
                                            &summary,
                                            12.5,
                                            if result.all_passed { p.live } else { p.red },
                                        ));
                                        if !result.feedback.is_empty() {
                                            ui.label(
                                                RichText::new(&result.feedback)
                                                    .size(11.5)
                                                    .color(p.sub),
                                            );
                                        }
                                    } else if let Some(result) = &result
                                        && result.lesson_id == selected_id
                                        && result.revision != revision
                                    {
                                        ui.label(
                                            RichText::new(
                                                "O programa mudou depois da última validação. Valide de novo.",
                                            )
                                            .size(11.5)
                                            .color(p.amber),
                                        );
                                    }
                                    ui.label(label(
                                        format!("Cenários de teste ({})", spec.cenarios_teste.len()),
                                        12.5,
                                        p.blue,
                                    ));
                                    if spec.cenarios_teste.is_empty() {
                                        ui.label(
                                            RichText::new(
                                                "Esta aula não declara cenários de teste.",
                                            )
                                            .size(12.0)
                                            .color(p.sub),
                                        );
                                    }
                                    for (index, test) in spec.cenarios_teste.iter().enumerate() {
                                        let outcome = current_result
                                            .and_then(|result| result.outcomes.get(index));
                                        let (status, color) = match outcome {
                                            Some(outcome) if outcome.passed => ("PASSOU", p.live),
                                            Some(_) => ("FALHOU", p.red),
                                            None => ("—", p.sub),
                                        };
                                        Frame::NONE
                                            .fill(p.pale)
                                            .stroke(Stroke::new(
                                                1.0,
                                                if outcome.is_some_and(|o| !o.passed) {
                                                    p.red
                                                } else {
                                                    p.line
                                                },
                                            ))
                                            .corner_radius(5)
                                            .inner_margin(Margin::symmetric(8, 5))
                                            .show(ui, |ui| {
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.label(
                                                        RichText::new(status)
                                                            .monospace()
                                                            .strong()
                                                            .size(10.5)
                                                            .color(color),
                                                    );
                                                    let scenario_name = outcome
                                                        .map_or(test.nome.as_str(), |outcome| {
                                                            outcome.name.as_str()
                                                        });
                                                    ui.label(
                                                        RichText::new(scenario_name)
                                                            .size(12.0)
                                                            .color(p.ink),
                                                    );
                                                });
                                                if let Some(outcome) = outcome
                                                    && !outcome.passed
                                                {
                                                    if !outcome.message.is_empty() {
                                                        ui.label(
                                                            RichText::new(&outcome.message)
                                                                .size(11.5)
                                                                .color(p.red),
                                                        );
                                                    }
                                                    for detail in &outcome.details {
                                                        ui.label(
                                                            RichText::new(detail)
                                                                .monospace()
                                                                .size(10.5)
                                                                .color(p.sub),
                                                        );
                                                    }
                                                }
                                            });
                                        ui.add_space(2.0);
                                    }
                                    if let Some(notice) = &notice {
                                        ui.label(RichText::new(notice).size(12.0).color(p.red));
                                    }
                                });
                            let action_id = selected_id.clone();
                            ui.separator();
                            ui.horizontal_wrapped(|ui| {
                                if ui.add(button("Validar Solução", p.blue)).clicked() {
                                    validate = true;
                                }
                                if ui.button("Praticar do zero").clicked() {
                                    practice = Some(action_id.clone());
                                }
                                if ui.button("Abrir solução").clicked() {
                                    open_solution = Some(action_id);
                                }
                            });
                        },
                    );
                });
            });

        self.lesson_screen.open = open;
        let mut selection_changed = false;
        if let Some(id) = select {
            self.select_lesson(&id);
            selection_changed = true;
        } else if let Some(id) = selected
            && self.lesson_screen.selected.as_deref() != Some(id.as_str())
        {
            self.select_lesson(&id);
            selection_changed = true;
        }
        self.lesson_screen.show_all = show_all;
        if !selection_changed {
            self.lesson_screen.hint_level = hint_level.min(64);
        }
        if validate {
            self.validate_lesson_solution();
        }
        if let Some(id) = practice {
            self.open_declarative_lesson(&id, true);
        } else if let Some(id) = open_solution {
            self.open_declarative_lesson(&id, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    #[test]
    fn declarative_catalog_has_unique_entries_with_scenarios() -> Result<(), Box<dyn Error>> {
        let mut ids = std::collections::BTreeSet::new();
        for entry in catalog() {
            assert!(ids.insert(entry.id), "duplicate lesson id {}", entry.id);
            let spec = entry
                .spec
                .as_ref()
                .map_err(|error| format!("{}: {error}", entry.id))?;
            assert!(
                !spec.cenarios_teste.is_empty(),
                "{} should have test scenarios",
                entry.id
            );
            assert!(!spec.meta.title.is_empty());
        }
        assert!(catalog().len() >= 41);
        assert!(clp_scenario::lesson::find("motor").is_some());
        Ok(())
    }

    #[test]
    fn lesson_hint_tiers_are_available() -> Result<(), Box<dyn Error>> {
        let lesson = clp_scenario::lesson::find("motor").ok_or("missing motor lesson")?;
        let spec = lesson.spec()?;
        assert!(spec.cenarios_teste[0].falha_msg.len() > 4);
        Ok(())
    }

    #[test]
    fn outcomes_from_report_use_structured_failures_and_scenario_hints() {
        use clp_scenario::lesson::{ScenarioFailure, ScenarioResult};

        let report = LessonReport {
            lesson_id: "demo".into(),
            scenarios: vec![
                ScenarioResult {
                    nome: "Selo".into(),
                    passed: false,
                    falha_msg: Some("KM desligou ao soltar START.".into()),
                    nota: 75,
                    checks_passed: 3,
                    checks_total: 4,
                    failed_at_ms: Some(250),
                    observed: vec!["KM=false".into()],
                    failures: vec![ScenarioFailure {
                        mensagem: "KM deve estar selado".into(),
                        esperado: "KM == TRUE".into(),
                        observado: vec!["KM=false".into()],
                        em_ms: 250,
                    }],
                    dicas: vec!["Veja o contato de selo.".into()],
                },
                ScenarioResult {
                    nome: "Erro de execução".into(),
                    passed: false,
                    falha_msg: Some("Falha ao executar o cenário.".into()),
                    nota: 0,
                    checks_passed: 0,
                    checks_total: 0,
                    failed_at_ms: None,
                    observed: vec!["Q0.0 não existe".into()],
                    failures: Vec::new(),
                    dicas: Vec::new(),
                },
                ScenarioResult {
                    nome: "Passa".into(),
                    passed: true,
                    falha_msg: None,
                    nota: 100,
                    checks_passed: 2,
                    checks_total: 2,
                    failed_at_ms: None,
                    observed: Vec::new(),
                    failures: Vec::new(),
                    dicas: vec!["Dica de cenário aprovado".into()],
                },
            ],
            stars: 0,
            hints_used: 0,
            checks_passed: 3,
            checks_total: 6,
            error: None,
            feedback: "Revise a lógica.".into(),
        };

        let outcomes = outcomes_from_report(&report);
        assert_eq!(outcomes.len(), 3);
        assert_eq!(outcomes[0].message, "KM desligou ao soltar START.");
        assert_eq!(
            outcomes[0].hints,
            vec!["Veja o contato de selo.".to_owned()]
        );
        assert!(
            outcomes[0]
                .details
                .iter()
                .any(|detail| detail == "3/4 verificações passaram (75%)")
        );
        assert!(
            outcomes[0].details.iter().any(|detail| {
                detail.contains("250 ms")
                    && detail.contains("KM deve estar selado")
                    && detail.contains("esperado: KM == TRUE")
                    && detail.contains("observado: KM=false")
            }),
            "{:?}",
            outcomes[0].details
        );
        assert!(
            !outcomes[0]
                .details
                .iter()
                .any(|detail| detail == "KM=false"),
            "structured failure observed values must not repeat as flat observed"
        );
        assert_eq!(
            outcomes[1].details.last().map(String::as_str),
            Some("Q0.0 não existe")
        );
        assert!(outcomes[2].details.is_empty());
        assert!(outcomes[2].message.is_empty());
    }
}
