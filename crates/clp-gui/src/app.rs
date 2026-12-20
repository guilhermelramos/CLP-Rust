use crate::{Clip, Cursor, Editor, grid, platform, style::*};
use clp_core::{
    Address, Area, DataType, Mode, Outcome, PhaseOutcome, ProcessImage, ScanPhase, Snapshot, Speed,
    StepKind, StepOutcome, Value,
};
use clp_ladder::{Diagram, Element, resolve};
use clp_plant::{Direction, Fault};
use clp_profiles::{BUILTINS, Profile};
use clp_scenario::{AlarmConfig, Event, LESSONS, Project, Report, Simulation};
use eframe::egui::{
    self, Align, Color32, ComboBox, Frame, Key, Layout, Margin, Panel, Rect, RichText, ScrollArea,
    Stroke, TextEdit, Ui, vec2,
};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::PathBuf,
    time::Duration,
};

mod alarms;
mod brand;
mod call_stack;
mod cards_view;
mod challenge;
mod cpu_diagnostics;
mod diagnostics;
mod edit;
mod electrical;
mod experience;
mod hardware;
mod icons;
mod inspector;
mod lesson_screen;
mod menubar;
mod monitor;
mod new_project;
mod online;
mod palette;
mod panels;
mod plant_zoom;
mod pou_tree;
mod process;
mod recipes;
mod scenario_editor;
#[cfg(not(target_arch = "wasm32"))]
mod share;
mod shortcuts;
mod st;
mod structured;
mod terminals;
mod toolbar;
mod trail;
mod tutorial;
use experience::{Experience, Look};
use inspector::InspectorState;
use panels::{Pane, PanelLayout};
use trail::{HuntSession, StarAward};
use tutorial::{TutorialAnchors, TutorialStep};

#[derive(PartialEq, Eq, Clone, Copy)]
enum Page {
    Ladder,
    Text,
    St,
}
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum ExerciseTab {
    Verify,
    Hunt,
    Scenario,
}

struct BlockDialog {
    placement: Option<(crate::editor::Placement, clp_ladder::Rung)>,
    op: String,
    args: String,
    replace: bool,
}
struct Entry {
    at: u64,
    text: String,
    warning: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AfterOpen {
    None,
    NewProject,
    Practice,
    StartHunt(u64),
    StartMiniLesson(&'static str),
}

const TIMELINE_CAPACITY: usize = 600;

/// Ladder text in the dialect of the project profile.
pub(super) fn formatted_program(project: &Project) -> String {
    project.program.format_for_profile(&project.profile)
}

#[derive(Clone)]
pub(super) struct TimelineEntry {
    pub(super) id: u64,
    pub(super) time_ms: u64,
    pub(super) scan: u64,
    pub(super) powered: bool,
    pub(super) snapshot: Snapshot,
}

enum Pending {
    Open(Box<Project>, Option<PathBuf>, AfterOpen),
    Close,
}

struct RecoveryDraft {
    project: Project,
    origin: Option<PathBuf>,
    pending_text: Option<String>,
    label: String,
}

#[derive(Clone)]
enum Storage {
    Disabled,
    Platform,
    #[cfg(test)]
    Dir(PathBuf),
}

const AUTOSAVE_SECONDS: f64 = 5.0;
const AUTOSAVE_ERROR: &str = "Falha ao salvar o rascunho. Use Ctrl+S para guardar o projeto.";
const SLOW_PHASE_SECONDS: f32 = 0.65;

pub struct Workbench {
    editor: Editor,
    clipboard: Option<Clip>,
    sim: Simulation,
    compiled: Option<u64>,
    /// Editor revision whose online edit was already refused by errors, to log it once.
    edit_rejected: Option<u64>,
    saved: u64,
    speed: Speed,
    budget_ms: f64,
    playing: bool,
    last_notice: Option<String>,
    logs: VecDeque<Entry>,
    page: Page,
    panels: PanelLayout,
    panel_history: panels::LayoutHistory,
    zoom: f32,
    show_shortcuts: bool,
    comment: Option<(usize, String)>,
    block: Option<BlockDialog>,
    source: String,
    st_source: String,
    /// Which ST buffer (`Main` or a user POU body) the ST tab currently edits.
    st_target: st::StTarget,
    st_diagnostics: Vec<crate::st_editor::StDiagnostic>,
    st_diag_key: Option<(u64, u64)>,
    st_show_values: bool,
    /// 1-based Structured Text line requested by a diagnostic jump.
    st_jump_line: Option<usize>,
    st_monitor_cache: Option<st::StMonitorCache>,
    source_id: Option<egui::Id>,
    wiring_edit: BTreeMap<String, String>,
    wiring_open: bool,
    /// Online mode syncs edits to the PLC; offline keeps them local until download.
    online: bool,
    online_window: bool,
    recipe_window: recipes::RecipeWindow,
    hardware_window: hardware::HardwareWindow,
    alarms_edit_open: bool,
    alarms_edit_error: Option<String>,
    alarms_edit: Vec<AlarmConfig>,
    hover_tool: Option<menubar::Tool>,
    additional_watch: BTreeSet<Address>,
    watch_input: String,
    force_reason: String,
    plotted: BTreeSet<Address>,
    history: BTreeMap<Address, VecDeque<[f64; 2]>>,
    /// Oscilloscope settings and single-shot trigger state for the trend panel.
    scope_window_s: f64,
    scope_trigger: monitor::ScopeTrigger,
    scope_source: Option<Address>,
    scope_level: f64,
    scope_armed: bool,
    scope_capture: Option<f64>,
    /// Snapshot of the channel histories taken at the trigger, redrawn while frozen.
    scope_frozen: BTreeMap<Address, VecDeque<[f64; 2]>>,
    release_at: BTreeMap<String, (u64, Value)>,
    demonstration: Option<VecDeque<Event>>,
    exercise: Option<(Project, Option<PathBuf>)>,
    report: Option<Report>,
    selection: Option<platform::Selection>,
    open_path: Option<PathBuf>,
    pending: Option<Pending>,
    /// Profile waiting for the student to confirm ending an active fault hunt.
    profile_confirm: Option<Profile>,
    closing: bool,
    math_faults: [bool; 2],
    theme: AppTheme,
    references: clp_ladder::CrossReference,
    pulses: grid::PulseTracker,
    search_open: bool,
    search_query: String,
    search_focus: bool,
    search_index: usize,
    show_minimap: bool,
    scroll_to_rung: Option<usize>,
    wizard: Option<Box<new_project::Wizard>>,
    command_palette: bool,
    command_query: String,
    command_index: usize,
    command_focus: bool,
    hovered_address: Option<Address>,
    next_hovered_address: Option<Address>,
    #[cfg(not(target_arch = "wasm32"))]
    share: Option<share::ShareJob>,
    progress: platform::Progress,
    progress_persist: bool,
    show_trail: bool,
    challenge: challenge::ChallengeScreen,
    lesson_screen: lesson_screen::LessonScreen,
    plant_zoom: plant_zoom::PlantZoom,
    electrical: electrical::ElectricalState,
    hint_level: usize,
    star_award: Option<StarAward>,
    verified_revision: Option<u64>,
    exercise_subtab: ExerciseTab,
    scenario_check: Option<(u64, scenario_editor::ScenarioCheck)>,
    hunt: HuntSession,
    storage: Storage,
    recent_files: Vec<PathBuf>,
    recovery: Option<RecoveryDraft>,
    autosaved_revision: Option<u64>,
    autosaved_source: Option<String>,
    autosave_dirty_since: Option<f64>,
    next_draft_check: f64,
    autosaved_notice: bool,
    tutorial: Option<TutorialStep>,
    tutorial_persist: bool,
    tutorial_anchors: TutorialAnchors,
    guided: tutorial::GuidedState,
    slow_scan: bool,
    slow_auto: bool,
    slow_elapsed: f32,
    timeline: VecDeque<TimelineEntry>,
    next_timeline_id: u64,
    scrub_id: Option<u64>,
    scrub_clamped: bool,
    structured: structured::Form,
    inspector: InspectorState,
    diagnostics: diagnostics::DiagnosticsState,
    cpu_diagnostics: cpu_diagnostics::CpuDiagnosticsState,
    cards: cards_view::CardsState,
    /// Rectangles of the real toolbar buttons and menu labels, used by the feature-card spotlight.
    feature_rects: BTreeMap<String, Rect>,
    look: Look,
    experience_prompt: bool,
}

/// Creates the live simulation and, on the web, enables the wall clock used
/// by [`clp_scenario::Simulation::metrics`]; native builds already measure
/// with `Instant` inside `clp-core`.
fn new_simulation(project: &Project) -> clp_scenario::Result<Simulation> {
    let mut sim = Simulation::new(project)?;
    enable_wall_clock(&mut sim);
    Ok(sim)
}

#[cfg(target_arch = "wasm32")]
fn enable_wall_clock(sim: &mut Simulation) {
    if sim.plc.metrics_enabled() {
        return;
    }
    sim.plc.set_wall_clock(Some(Box::new(|| {
        eframe::web_sys::window()
            .and_then(|window| window.performance())
            .map_or(0, |performance| (performance.now() * 1000.0) as u64)
    })));
}

#[cfg(not(target_arch = "wasm32"))]
fn enable_wall_clock(_sim: &mut Simulation) {}

/// Builds the simulation for the editor draft, degrading only the broken
/// source(s) (Ladder, Structured Text or invalid POUs) so the remaining
/// editors stay usable while diagnostics explain what must be fixed.
fn simulation_for_draft(
    project: &Project,
) -> std::result::Result<(Simulation, Option<String>), clp_scenario::Error> {
    let mut draft = project.clone();
    let mut problem: Option<String> = None;
    let pous_invalid = !project.pous.is_empty()
        && project
            .diagnose_pous()
            .iter()
            .any(|diagnostic| diagnostic.severity == clp_ladder::Severity::Error);
    loop {
        match new_simulation(&draft) {
            Ok(sim) => return Ok((sim, problem)),
            Err(error) => {
                let message = match &error {
                    clp_scenario::Error::Invalid(msg) => msg.clone(),
                    other => other.to_string(),
                };
                let degraded = match &error {
                    clp_scenario::Error::Invalid(_) if pous_invalid && !draft.pous.is_empty() => {
                        draft.pous.clear();
                        true
                    }
                    clp_scenario::Error::Ladder(clp_ladder::Error::Invalid(_))
                        if pous_invalid && !draft.pous.is_empty() =>
                    {
                        draft.pous.clear();
                        true
                    }
                    clp_scenario::Error::Ladder(_) if !draft.program.rungs.is_empty() => {
                        draft.program = Diagram::default();
                        true
                    }
                    clp_scenario::Error::St(_) if draft.st.is_some() => {
                        draft.st = None;
                        true
                    }
                    _ => false,
                };
                if !degraded {
                    return Err(error);
                }
                problem.get_or_insert(message);
            }
        }
    }
}

impl Workbench {
    pub fn new(project: Project) -> clp_scenario::Result<Self> {
        let project = challenge::adopt_legacy(project);
        let (mut sim, problem) = simulation_for_draft(&project)?;
        let ready = problem.is_none();
        sim.mode(if ready { Mode::Run } else { Mode::Program })?;
        let wiring_edit = project.wiring.clone();
        let source = formatted_program(&project);
        let st_source = project.st.clone().unwrap_or_default();
        let references = build_references(&project);
        let mut timeline = VecDeque::with_capacity(TIMELINE_CAPACITY);
        timeline.push_back(TimelineEntry {
            id: 0,
            time_ms: sim.now_ms,
            scan: sim.plc.clock.scans,
            powered: sim.plant.powered(),
            snapshot: sim.plc.snapshot(),
        });
        let mut app = Self {
            editor: Editor::new(project),
            clipboard: None,
            sim,
            compiled: ready.then_some(0),
            edit_rejected: None,
            saved: 0,
            speed: Speed::Normal,
            budget_ms: 0.0,
            playing: ready,
            page: Page::Ladder,
            panels: PanelLayout::default(),
            panel_history: panels::LayoutHistory::default(),
            show_shortcuts: false,
            zoom: 1.0,
            comment: None,
            block: None,
            source,
            st_source,
            st_target: st::StTarget::Main,
            st_diagnostics: Vec::new(),
            st_diag_key: None,
            st_show_values: true,
            st_jump_line: None,
            st_monitor_cache: None,
            source_id: None,
            wiring_edit,
            wiring_open: false,
            online: true,
            online_window: false,
            recipe_window: recipes::RecipeWindow::default(),
            hardware_window: hardware::HardwareWindow::default(),
            alarms_edit_open: false,
            alarms_edit_error: None,
            alarms_edit: Vec::new(),
            hover_tool: None,
            watch_input: String::new(),
            force_reason: String::new(),
            additional_watch: BTreeSet::new(),
            plotted: BTreeSet::new(),
            history: BTreeMap::new(),
            scope_window_s: 5.0,
            scope_trigger: monitor::ScopeTrigger::Free,
            scope_source: None,
            scope_level: 0.5,
            scope_armed: false,
            scope_capture: None,
            scope_frozen: BTreeMap::new(),
            release_at: BTreeMap::new(),
            logs: VecDeque::new(),
            last_notice: None,
            demonstration: None,
            exercise: None,
            report: None,
            selection: None,
            open_path: None,
            pending: None,
            profile_confirm: None,
            closing: false,
            math_faults: [false; 2],
            theme: AppTheme::Light,
            references,
            pulses: grid::PulseTracker::default(),
            search_open: false,
            search_query: String::new(),
            search_focus: false,
            search_index: 0,
            show_minimap: true,
            scroll_to_rung: None,
            wizard: None,
            command_palette: false,
            command_query: String::new(),
            command_index: 0,
            command_focus: false,
            hovered_address: None,
            next_hovered_address: None,
            #[cfg(not(target_arch = "wasm32"))]
            share: None,
            progress: platform::Progress::default(),
            progress_persist: false,
            show_trail: false,
            challenge: challenge::ChallengeScreen::default(),
            lesson_screen: lesson_screen::LessonScreen::default(),
            plant_zoom: plant_zoom::PlantZoom::default(),
            electrical: electrical::ElectricalState::default(),
            hint_level: 0,
            star_award: None,
            verified_revision: None,
            exercise_subtab: ExerciseTab::Verify,
            scenario_check: None,
            hunt: HuntSession::default(),
            storage: Storage::Disabled,
            recent_files: Vec::new(),
            recovery: None,
            autosaved_revision: None,
            autosaved_source: None,
            autosave_dirty_since: None,
            next_draft_check: 0.0,
            autosaved_notice: false,
            tutorial: None,
            tutorial_persist: false,
            tutorial_anchors: TutorialAnchors::default(),
            guided: tutorial::GuidedState::default(),
            slow_scan: false,
            slow_auto: false,
            slow_elapsed: 0.0,
            timeline,
            next_timeline_id: 1,
            scrub_id: None,
            scrub_clamped: false,
            structured: structured::Form::default(),
            inspector: InspectorState::default(),
            diagnostics: diagnostics::DiagnosticsState::default(),
            cpu_diagnostics: cpu_diagnostics::CpuDiagnosticsState::default(),
            cards: cards_view::CardsState::default(),
            feature_rects: BTreeMap::new(),
            look: Look::default(),
            experience_prompt: false,
        };
        app.sync_brand();
        app.prepare_monitor();
        app.refresh_st_diagnostics();
        if let Some(error) = problem {
            app.log(format!("Rascunho em PROGRAM · {error}"), true);
        } else {
            app.log("Programa carregado", false);
        }
        for message in app.sim.warnings.clone() {
            app.log(message, true);
        }
        Ok(app)
    }

    pub fn from_path(path: PathBuf) -> clp_scenario::Result<Self> {
        let mut app = Self::new(Project::load(&path)?)?;
        app.set_path(path);
        Ok(app)
    }

    /// Enable draft recovery and, on desktop, file history and the native theme preference.
    pub fn enable_session_persistence(&mut self, ctx: &egui::Context, check_recovery: bool) {
        self.storage = Storage::Platform;
        if let Some(theme) = platform::load_theme() {
            self.theme = theme;
            crate::style::apply_theme(ctx, theme);
        }
        self.recent_files = platform::recent_files();
        if let Some(open) = self.open_path.clone() {
            platform::remember(&open);
            self.recent_files = platform::recent_files();
        }
        if check_recovery {
            self.load_pending_recovery();
        }
    }

    pub(super) fn load_pending_recovery(&mut self) {
        let Some(draft) = self.read_autosave() else {
            return;
        };
        match Project::parse_ron(&draft.ron) {
            Ok(project) => self.offer_recovery(project, draft.origin, draft.pending_text),
            Err(_) => {
                self.remove_autosave();
                self.log("Rascunho automático corrompido ignorado", true);
            }
        }
    }

    pub(super) fn offer_recovery(
        &mut self,
        project: Project,
        origin: Option<PathBuf>,
        pending_text: Option<String>,
    ) {
        let label = origin
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(ToOwned::to_owned)
            .or_else(|| project.scenario().ok().map(|s| s.name.clone()))
            .unwrap_or_else(|| "Projeto sem título".to_owned());
        self.recovery = Some(RecoveryDraft {
            project,
            origin,
            pending_text,
            label,
        });
    }

    pub(super) fn uses_native_settings(&self) -> bool {
        cfg!(not(target_arch = "wasm32")) && matches!(self.storage, Storage::Platform)
    }

    fn write_autosave(
        &self,
        ron: &str,
        origin: Option<&std::path::Path>,
        pending_text: Option<&str>,
    ) -> bool {
        match &self.storage {
            Storage::Disabled => false,
            Storage::Platform => platform::save_autosave(ron, origin, pending_text)
                .ok()
                .unwrap_or(false),
            #[cfg(test)]
            Storage::Dir(dir) => platform::save_autosave_in(dir, ron, origin, pending_text).is_ok(),
        }
    }

    fn read_autosave(&self) -> Option<platform::SessionDraft> {
        match &self.storage {
            Storage::Disabled => None,
            Storage::Platform => platform::load_autosave(),
            #[cfg(test)]
            Storage::Dir(dir) => platform::load_autosave_in(dir),
        }
    }

    fn remove_autosave(&self) {
        match &self.storage {
            Storage::Disabled => {}
            Storage::Platform => platform::clear_autosave(),
            #[cfg(test)]
            Storage::Dir(dir) => platform::clear_autosave_in(dir),
        }
    }

    pub(super) fn record_recent(&mut self, path: &std::path::Path) {
        if self.uses_native_settings() {
            platform::remember(path);
            self.recent_files = platform::recent_files();
            return;
        }
        let owned = path.to_path_buf();
        self.recent_files.retain(|p| p != &owned);
        self.recent_files.insert(0, owned);
        self.recent_files.truncate(8);
    }

    /// Clear autosave state for the active document. Never deletes an unreviewed crash draft.
    pub(super) fn clear_autosave_state(&mut self) {
        self.autosaved_revision = None;
        self.autosaved_source = None;
        self.autosave_dirty_since = None;
        self.next_draft_check = 0.0;
        self.autosaved_notice = false;
        if self.recovery.is_none() {
            self.remove_autosave();
        }
    }

    pub(super) fn discard_recovery(&mut self) {
        self.recovery = None;
        self.clear_autosave_state();
        self.log("Rascunho anterior descartado", false);
    }

    pub(super) fn serialize_draft(&self) -> Option<(String, Option<String>)> {
        let mut draft = self.editor.project.clone();
        let mut pending_text = None;
        if self.page == Page::Text && self.source != formatted_program(&draft) {
            if let Ok(parsed) = Diagram::parse_for_profile(&self.source, &draft.profile) {
                draft.program = parsed;
            } else {
                pending_text = Some(self.source.clone());
            }
        }
        Some((draft.to_ron().ok()?, pending_text))
    }

    fn tick_autosave(&mut self, ctx: &egui::Context) {
        if matches!(self.storage, Storage::Disabled) || self.recovery.is_some() {
            return;
        }
        if !self.dirty() {
            if self.autosaved_revision.is_some()
                || self.autosaved_notice
                || self.autosave_dirty_since.is_some()
            {
                self.clear_autosave_state();
            }
            return;
        }
        let text_dirty =
            self.page == Page::Text && self.source != formatted_program(&self.editor.project);
        let now = ctx.input(|i| i.time);
        let unchanged = self.autosaved_revision == Some(self.editor.revision)
            && self.autosaved_source.as_deref() == text_dirty.then_some(self.source.as_str());
        if unchanged {
            self.autosave_dirty_since = None;
            if self.uses_native_settings() {
                self.autosaved_notice = true;
                return;
            }
            // Browser tabs share one draft. Check on return and periodically, even in STOP.
            let focused = ctx.input(|i| i.events.contains(&egui::Event::WindowFocused(true)));
            if now < self.next_draft_check && !focused {
                ctx.request_repaint_after(Duration::from_secs_f64(self.next_draft_check - now));
                return;
            }
            if let Some(stored) = self.read_autosave() {
                // A different draft belongs to another tab. Never overwrite it just to refresh ours.
                self.autosaved_notice = self.serialize_draft().is_some_and(|(ron, pending)| {
                    stored.ron == ron && stored.pending_text == pending
                });
                self.schedule_draft_check(ctx, now);
                return;
            }
            // Our draft was discarded elsewhere. Restore it without a second five-second wait.
        } else {
            self.autosaved_notice = false;
            self.next_draft_check = 0.0;
            let since = *self.autosave_dirty_since.get_or_insert(now);
            let remaining = AUTOSAVE_SECONDS - (now - since);
            if remaining > 0.0 {
                ctx.request_repaint_after(Duration::from_secs_f64(remaining.max(0.05)));
                return;
            }
        }
        self.autosave_dirty_since = None;
        if let Some((ron, pending_text)) = self.serialize_draft()
            && self.write_autosave(&ron, self.open_path.as_deref(), pending_text.as_deref())
        {
            self.autosaved_revision = Some(self.editor.revision);
            self.autosaved_source = text_dirty.then(|| self.source.clone());
            self.autosaved_notice = true;
            if !self.uses_native_settings() {
                self.schedule_draft_check(ctx, now);
            }
            if self.last_notice.as_deref() == Some(AUTOSAVE_ERROR) {
                self.last_notice = None;
            }
        } else {
            self.autosaved_notice = false;
            self.autosaved_revision = None;
            self.autosaved_source = None;
            self.autosave_dirty_since = Some(now);
            ctx.request_repaint_after(Duration::from_secs_f64(AUTOSAVE_SECONDS));
            if self.last_notice.as_deref() != Some(AUTOSAVE_ERROR) {
                self.log(AUTOSAVE_ERROR, true);
            }
        }
    }

    fn schedule_draft_check(&mut self, ctx: &egui::Context, now: f64) {
        self.next_draft_check = now + AUTOSAVE_SECONDS;
        ctx.request_repaint_after(Duration::from_secs_f64(AUTOSAVE_SECONDS));
    }

    fn set_path(&mut self, path: PathBuf) {
        self.record_recent(&path);
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ron"))
        {
            self.open_path = Some(path);
        }
    }

    pub fn configure(ctx: &egui::Context) {
        crate::style::configure(ctx);
    }
    pub fn from_lesson(id: &str) -> clp_scenario::Result<Self> {
        let lesson = LESSONS
            .iter()
            .find(|l| l.id == id)
            .ok_or_else(|| clp_scenario::Error::Invalid(format!("Aula desconhecida: {id}")))?;
        Self::new(lesson.project()?)
    }

    fn record_result<T, E: std::fmt::Display>(&mut self, result: Result<T, E>) -> Option<T> {
        match result {
            Ok(v) => Some(v),
            Err(e) => {
                self.log(e.to_string(), true);
                None
            }
        }
    }

    fn log(&mut self, text: impl Into<String>, warning: bool) {
        let text = text.into();
        if warning {
            self.last_notice = Some(text.clone());
        }
        self.logs.push_front(Entry {
            at: self.sim.now_ms,
            text,
            warning,
        });
        self.logs.truncate(300);
    }

    pub(super) fn clear_verification(&mut self) {
        self.report = None;
        self.hint_level = 0;
        self.star_award = None;
        self.verified_revision = None;
    }

    fn reset_monitor(&mut self) {
        self.history.clear();
        self.math_faults = [false; 2];
        self.release_at.clear();
        self.budget_ms = 0.0;
        self.demonstration = None;
        if self.verified_revision != Some(self.editor.revision) {
            self.clear_verification();
        }
        self.last_notice = None;
        self.pulses.clear();
        self.scrub_id = None;
        self.scrub_clamped = false;
        self.timeline.clear();
        self.capture_snapshot();
    }

    pub(super) fn capture_snapshot(&mut self) {
        let time_ms = self.sim.now_ms;
        let scan = self.sim.plc.clock.scans;
        let powered = self.sim.plant.powered();
        let snapshot = self.sim.plc.snapshot();
        if let Some(last) = self.timeline.back_mut()
            && last.time_ms == time_ms
            && last.scan == scan
            && last.powered == powered
        {
            last.snapshot = snapshot;
            return;
        }
        let id = self.next_timeline_id;
        self.next_timeline_id = self.next_timeline_id.saturating_add(1);
        if self.timeline.len() == TIMELINE_CAPACITY {
            self.timeline.pop_front();
        }
        self.timeline.push_back(TimelineEntry {
            id,
            time_ms,
            scan,
            powered,
            snapshot,
        });
    }

    pub(super) fn inspected_entry(&self) -> Option<&TimelineEntry> {
        self.scrub_id
            .and_then(|id| self.timeline.iter().find(|entry| entry.id == id))
    }

    pub(super) fn inspected_snapshot(&self) -> Option<&Snapshot> {
        self.inspected_entry().map(|entry| &entry.snapshot)
    }

    pub(super) fn inspected_time_ms(&self) -> Option<u64> {
        self.inspected_entry().map(|entry| entry.time_ms)
    }

    pub(super) fn scrub_to_time(&mut self, seconds: f64) {
        let target_ms = (seconds.max(0.0) * 1000.0).round() as u64;
        let Some(oldest) = self.timeline.front() else {
            return;
        };
        // Pick the latest state at or before target_ms so inspection never jumps into a future state.
        let chosen = self
            .timeline
            .iter()
            .rev()
            .find(|entry| entry.time_ms <= target_ms)
            .unwrap_or(oldest);
        self.scrub_id = Some(chosen.id);
        self.scrub_clamped = target_ms < oldest.time_ms;
        self.playing = false;
    }

    pub(super) fn step_scrub(&mut self, delta: isize) {
        if self.timeline.is_empty() {
            return;
        }
        let pos = self
            .scrub_id
            .and_then(|id| self.timeline.iter().position(|entry| entry.id == id))
            .unwrap_or(self.timeline.len() - 1);
        let next = (pos as isize + delta).clamp(0, self.timeline.len() as isize - 1) as usize;
        self.scrub_id = Some(self.timeline[next].id);
        self.scrub_clamped = false;
        self.playing = false;
    }

    pub(super) fn exit_time_travel(&mut self) {
        self.scrub_id = None;
        self.scrub_clamped = false;
    }

    pub(super) fn restart_plc(&mut self, cold: bool, title: &str) {
        self.playing = false;
        let result = self.sim.restart(cold);
        self.record_result(result);
        self.reset_monitor();
        self.prepare_monitor();
        self.log(title, false);
    }

    fn recompile(&mut self) -> bool {
        self.recompile_inner(Some("o programa foi recompilado"))
    }

    /// Rebuilds the simulation, ending an active fault hunt with a visible notice unless the
    /// caller is deliberately replacing it (`hunt_end: None`).
    fn recompile_inner(&mut self, hunt_end: Option<&str>) -> bool {
        if !self.commit_text() {
            return false;
        }
        let Ok(mut sim) =
            new_simulation(&self.editor.project).map_err(|e| self.log(e.to_string(), true))
        else {
            return false;
        };
        sim.plc.breakpoints = self.sim.plc.breakpoints.clone();
        self.sim = sim;
        let ended_hunt = self.hunt.active.take().is_some();
        if ended_hunt {
            self.hunt.last_verdict = None;
            self.hunt.revealed = None;
        }
        self.references = build_references(&self.editor.project);
        self.compiled = Some(self.editor.revision);
        self.edit_rejected = None;
        self.reset_monitor();
        self.prepare_monitor();
        self.log("Programa compilado", false);
        for warning in self.sim.warnings.clone() {
            self.log(warning, true);
        }
        if let (true, Some(reason)) = (ended_hunt, hunt_end) {
            self.log(format!("Caça-falhas encerrado: {reason}."), true);
        }
        true
    }
    /// Whether the project program has no compilation error.
    fn program_compiles(&self) -> bool {
        let project = &self.editor.project;
        let ladder_ok = !clp_ladder::diagnose_with_udts(
            &project.program,
            &project.profile,
            &project.tags,
            &project.udts,
        )
        .iter()
        .any(|d| d.severity == clp_ladder::Severity::Error);
        ladder_ok
            && !project
                .diagnose_pous_and_st()
                .iter()
                .any(|diagnostic| diagnostic.severity == clp_ladder::Severity::Error)
    }

    /// Online edit is possible while the PLC runs normally: not in slow phases, pause holds a
    /// scan open, or a fault hunt is active.
    fn can_online_edit(&self) -> bool {
        self.online
            && self.sim.plc.mode() == Mode::Run
            && !self.sim.plc.paused()
            && !self.slow_scan
            && !self.sim.plc.phase_active()
            && self.hunt.active.is_none()
    }

    /// Swaps the edited program in between scans, keeping the clock, forces and retained memory.
    fn try_hot_swap(&mut self) -> bool {
        if let Err(error) = self.sim.hot_swap(&self.editor.project) {
            // A structural change (wiring, profile, memory) still falls back to PROGRAM; log it
            // without raising a status-bar notice that would outlive the edit.
            self.log(format!("Online edit recusado: {error}"), false);
            return false;
        }
        self.edit_rejected = None;
        self.compiled = Some(self.editor.revision);
        self.references = build_references(&self.editor.project);
        self.wiring_edit.clone_from(&self.editor.project.wiring);
        self.exit_time_travel();
        self.refresh_monitor_live();
        self.log("Programa atualizado em RUN (online edit)", false);
        for warning in self.sim.warnings.clone() {
            self.log(warning, true);
        }
        true
    }

    /// Applies pending editor changes: online in RUN when possible, otherwise recompiling.
    fn apply_edits(&mut self) -> bool {
        if !self.commit_text() {
            return false;
        }
        if !self.online {
            return true;
        }
        if self.compiled == Some(self.editor.revision) {
            return true;
        }
        if self.can_online_edit() && self.program_compiles() && self.try_hot_swap() {
            return true;
        }
        self.recompile()
    }

    fn edited(&mut self) {
        if self.verified_revision.is_some_and(|rev| {
            rev != self.editor.revision
                || (self.page == Page::Text
                    && self.source != formatted_program(&self.editor.project))
        }) {
            self.clear_verification();
        }
        if self.compiled == Some(self.editor.revision) {
            return;
        }
        if !self.online {
            self.edit_rejected = None;
            return;
        }
        // Online edit: with the PLC in RUN, a valid change enters between scans and keeps the
        // clock, forces and retained memory; an invalid draft never stops the running PLC.
        if self.can_online_edit() {
            if self.edit_rejected == Some(self.editor.revision) {
                return;
            }
            if !self.program_compiles() {
                self.edit_rejected = Some(self.editor.revision);
                let reason = "Programa com erros: o CLP continua com o último programa válido.";
                self.sim.record_hot_swap_refused(reason);
                self.log(reason, false);
                return;
            }
            if self.try_hot_swap() {
                return;
            }
        }
        self.edit_rejected = None;
        self.playing = false;
        self.slow_auto = false;
        self.exit_time_travel();
        self.demonstration = None;
        if self.sim.plc.mode() != Mode::Program {
            let result = self.sim.mode(Mode::Program);
            self.record_result(result);
        }
    }
    fn mode(&mut self, mode: Mode) {
        if mode == Mode::Run
            && (!self.commit_text()
                || (self.compiled != Some(self.editor.revision) && !self.apply_edits()))
        {
            return;
        }
        let result = self.sim.mode(mode);
        if self.record_result(result).is_some() {
            self.exit_time_travel();
            if mode == Mode::Run && self.slow_scan {
                self.playing = false;
                self.slow_auto = true;
                self.slow_elapsed = 0.0;
                self.step_phase();
            } else {
                self.slow_auto = false;
                self.playing = mode == Mode::Run;
                if self.playing && self.speed == Speed::Paused {
                    self.speed = Speed::Normal;
                }
            }
            if mode == Mode::Run {
                self.advance_tutorial(TutorialStep::Run);
            }
            self.budget_ms = 0.0;
            self.log(format!("Modo {}", mode_name(mode)), false);
        }
    }
    fn pause(&mut self) {
        self.playing = false;
        self.slow_auto = false;
        self.sim.pause();
        self.log("Execução pausada", false);
    }

    pub(super) fn toggle_slow_scan(&mut self) {
        if self.slow_scan {
            self.exit_slow_scan();
        } else {
            self.slow_scan = true;
            self.slow_elapsed = 0.0;
            self.playing = false;
            self.slow_auto = false;
            self.log("Modo câmera lenta ativado (passo por fase)", false);
        }
    }

    pub(super) fn exit_slow_scan(&mut self) {
        self.slow_scan = false;
        self.slow_auto = false;
        self.slow_elapsed = 0.0;
        let limit = self.sim.plc.program.networks.len() + 4;
        for _ in 0..limit {
            if !self.sim.plc.phase_active() {
                break;
            }
            if !self.step_phase_inner() {
                break;
            }
        }
        self.log("Modo câmera lenta desativado", false);
    }

    fn apply_due_events(&mut self, t: u64) -> bool {
        let releases: Vec<_> = self
            .release_at
            .iter()
            .filter(|(_, (at, _))| *at <= t)
            .map(|(k, (_, value))| (k.clone(), *value))
            .collect();
        for (name, value) in releases {
            self.release_at.remove(&name);
            self.control(&name, value);
        }
        while let Some(event) = self
            .demonstration
            .as_mut()
            .and_then(|events| events.pop_front_if(|e| e.at_ms <= t))
        {
            let result = self.sim.scheduled_event(&event);
            if self.record_result(result).is_none() {
                self.playing = false;
                self.slow_auto = false;
                self.demonstration = None;
                return false;
            }
            let label = match event.action {
                clp_scenario::Action::Set => "comando do cenário".to_owned(),
                clp_scenario::Action::Force => "forçamento".to_owned(),
                clp_scenario::Action::Release => "forçamento removido".to_owned(),
                clp_scenario::Action::Clear => "falha removida".to_owned(),
                clp_scenario::Action::Fault => event.fault.map_or_else(
                    || "falha".to_owned(),
                    |f| self.fault_label(&event.target, f),
                ),
                clp_scenario::Action::Ack => format!("alarme '{}' reconhecido", event.target),
                clp_scenario::Action::AckAll => "todos os alarmes reconhecidos".to_owned(),
            };
            let text = match event.action {
                clp_scenario::Action::Ack | clp_scenario::Action::AckAll => label,
                _ => format!("{} · {}", event.target, label),
            };
            self.log(text, false);
        }
        true
    }

    pub(super) fn step_phase(&mut self) {
        self.step_phase_inner();
    }

    fn step_phase_inner(&mut self) -> bool {
        if !self.commit_text()
            || (self.compiled != Some(self.editor.revision) && !self.apply_edits())
        {
            self.slow_auto = false;
            return false;
        }
        self.playing = false;
        if self.sim.plc.mode() != Mode::Run {
            let result = self.sim.mode(Mode::Run);
            if self.record_result(result).is_none() {
                self.slow_auto = false;
                return false;
            }
        }
        if !self.sim.plant.powered() {
            self.slow_auto = false;
            return false;
        }
        // Before starting a new phase-stepped scan, advance the plant and refresh field inputs.
        if !self.sim.plc.phase_active() {
            let t = self.sim.next_scan_ms;
            if !self.apply_due_events(t) {
                return false;
            }
            let step_ms = self.sim.plant.step_ms;
            if step_ms > 0 {
                let previous = self.sim.plant.time_ms;
                while self
                    .sim
                    .plant
                    .time_ms
                    .checked_add(step_ms)
                    .is_some_and(|next| next <= t)
                {
                    let res = self.sim.plant.step();
                    if self.record_result(res).is_none() {
                        self.slow_auto = false;
                        return false;
                    }
                }
                if previous != self.sim.plant.time_ms {
                    self.sim.state = self.sim.plant.state();
                }
                self.sim.now_ms = t;
            }
            let input_ports: Vec<(String, Address)> = self
                .sim
                .plant
                .ports()
                .iter()
                .filter(|p| p.direction != Direction::Actuator)
                .filter_map(|p| self.sim.links.get(p.name).map(|&a| (p.name.to_owned(), a)))
                .collect();
            for (name, addr) in input_ports {
                if let Ok(val) = self.sim.plant.signal(&name) {
                    let _ = self.sim.plc.memory.set_input(addr, val);
                }
            }
        }
        match self.sim.plc.step_phase() {
            Ok(PhaseOutcome::Phase(ScanPhase::ReadInputs)) => true,
            Ok(PhaseOutcome::Phase(ScanPhase::ExecuteRung(rung))) => {
                self.scroll_to_rung = Some(rung);
                true
            }
            Ok(PhaseOutcome::Phase(ScanPhase::WriteOutputs)) => {
                let mut commands = BTreeMap::new();
                for port in self.sim.plant.ports() {
                    if port.direction == Direction::Actuator
                        && let Some(&addr) = self.sim.links.get(port.name)
                        && let Ok(val) = self.sim.plc.memory.field(addr)
                    {
                        commands.insert(port.name.to_owned(), val);
                    }
                }
                let result = self.sim.plant.drive(&commands);
                self.record_result(result);
                self.sim.next_scan_ms = self
                    .sim
                    .next_scan_ms
                    .saturating_add(self.sim.plc.timing.period_ms);
                self.sample();
                for (i, (address, message)) in [
                    (clp_core::OVERFLOW, "Estouro numérico · $OVERFLOW"),
                    (clp_core::DIV_ZERO, "Divisão por zero · $DIV0"),
                ]
                .into_iter()
                .enumerate()
                {
                    let active = matches!(self.sim.plc.memory.read(address), Ok(Value::Bool(true)));
                    if active && !self.math_faults[i] {
                        self.log(message, true);
                    }
                    self.math_faults[i] = active;
                }
                if self.demonstration.is_some()
                    && self
                        .editor
                        .project
                        .scenario()
                        .is_ok_and(|s| self.sim.now_ms >= s.duration_ms)
                {
                    self.demonstration = None;
                    self.slow_auto = false;
                    self.log("Fim do cenário", false);
                }
                true
            }
            Ok(PhaseOutcome::Breakpoint(i)) => {
                self.slow_auto = false;
                self.log(format!("Ponto de parada na rede {}", i + 1), false);
                false
            }
            Ok(PhaseOutcome::Idle) => {
                self.slow_auto = false;
                false
            }
            Err(e) => {
                self.slow_auto = false;
                self.log(e.to_string(), true);
                false
            }
        }
    }

    pub(super) fn image_field_divergences(&self) -> Vec<(Address, Value, Value)> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for &a in self.history.keys().chain(self.sim.links.values()) {
            if !seen.insert(a) || (!a.area.is_input() && !a.area.is_output()) {
                continue;
            }
            if let (Ok(img), Ok(fld)) = (self.sim.plc.memory.read(a), self.sim.plc.memory.field(a))
                && img != fld
            {
                out.push((a, img, fld));
            }
        }
        out
    }
    fn step(&mut self) {
        if !self.commit_text()
            || (self.compiled != Some(self.editor.revision) && !self.apply_edits())
        {
            return;
        }
        if self.sim.plc.mode() == Mode::Program {
            self.mode(Mode::Stop);
        }
        self.playing = false;
        self.exit_time_travel();
        self.scan(true);
    }
    fn step_debug(&mut self, kind: StepKind) {
        if !self.commit_text()
            || (self.compiled != Some(self.editor.revision) && !self.apply_edits())
        {
            return;
        }
        self.playing = false;
        self.slow_auto = false;
        self.exit_time_travel();
        match self.sim.step_debug(kind) {
            Ok(StepOutcome::Idle) => self.log(
                "Pause num ponto de parada ou numa fase para dar passo Entrar, Pular ou Sair",
                false,
            ),
            Ok(StepOutcome::Paused(source)) => {
                self.slow_scan = false;
                if source < self.editor.project.program.rungs.len() {
                    self.editor.selected = Cursor::root(source, 0);
                    self.scroll_to_rung = Some(source);
                }
            }
            Ok(StepOutcome::Complete) => {
                self.slow_scan = false;
                self.capture_snapshot();
                self.sample();
                for (i, (address, message)) in [
                    (clp_core::OVERFLOW, "Estouro numérico · $OVERFLOW"),
                    (clp_core::DIV_ZERO, "Divisão por zero · $DIV0"),
                ]
                .into_iter()
                .enumerate()
                {
                    let active = matches!(self.sim.plc.memory.read(address), Ok(Value::Bool(true)));
                    if active && !self.math_faults[i] {
                        self.log(message, true);
                    }
                    self.math_faults[i] = active;
                }
            }
            Err(error) => self.log(error.to_string(), true),
        }
    }
    fn play_lesson(&mut self) {
        if !self.recompile() {
            return;
        }
        if let Ok(s) = self.editor.project.scenario() {
            let mut events = s.events.clone();
            events.sort_by_key(|e| e.at_ms);
            self.demonstration = Some(events.into());
            self.mode(Mode::Run);
            self.log("Reprodução do cenário iniciada", false);
        }
    }
    fn scan(&mut self, step: bool) {
        let t = self.sim.next_scan_ms;
        if !self.apply_due_events(t) {
            return;
        }
        match self.sim.tick(step) {
            Ok(Outcome::Breakpoint(i)) => {
                self.playing = false;
                self.log(format!("Ponto de parada na rede {}", i + 1), false);
            }
            Ok(_) => {
                self.capture_snapshot();
                self.sample();
                for (i, (address, message)) in [
                    (clp_core::OVERFLOW, "Estouro numérico · $OVERFLOW"),
                    (clp_core::DIV_ZERO, "Divisão por zero · $DIV0"),
                ]
                .into_iter()
                .enumerate()
                {
                    let active = matches!(self.sim.plc.memory.read(address), Ok(Value::Bool(true)));
                    if active && !self.math_faults[i] {
                        self.log(message, true);
                    }
                    self.math_faults[i] = active;
                }
                if self.demonstration.is_some()
                    && self
                        .editor
                        .project
                        .scenario()
                        .is_ok_and(|s| self.sim.now_ms >= s.duration_ms)
                {
                    self.demonstration = None;
                    self.pause();
                    self.log("Fim do cenário", false);
                }
            }
            Err(e) => {
                self.playing = false;
                self.log(e.to_string(), true);
            }
        }
    }
    fn advance(&mut self, ctx: &egui::Context) {
        self.tick_autosave(ctx);
        if self.slow_scan && self.slow_auto {
            let dt = ctx.input(|i| i.stable_dt.clamp(0.0, 0.2));
            self.slow_elapsed += dt;
            if self.slow_elapsed >= SLOW_PHASE_SECONDS {
                self.slow_elapsed = 0.0;
                self.step_phase();
            }
            ctx.request_repaint_after(Duration::from_millis(40));
            return;
        }
        if !self.playing || self.speed == Speed::Paused {
            return;
        }
        let dt = ctx.input(|i| i.stable_dt.min(0.2));
        let period = self.sim.plc.timing.period_ms as f64;
        let count = if let Some(rate) = self.speed.tenths() {
            self.budget_ms += f64::from(dt) * 100.0 * f64::from(rate);
            let n = (self.budget_ms / period).floor().min(400.0);
            self.budget_ms -= n * period;
            n as usize
        } else {
            400
        };
        for _ in 0..count {
            if !self.playing {
                break;
            }
            self.scan(false);
        }
        ctx.request_repaint_after(Duration::from_millis(if self.speed == Speed::Max {
            1
        } else {
            16
        }));
    }

    pub fn show(&mut self, ui: &mut Ui) {
        #[cfg(not(target_arch = "wasm32"))]
        self.poll_share();
        #[cfg(not(target_arch = "wasm32"))]
        if self.share.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        if crate::style::applied_theme(ui.ctx()) != Some(self.theme) {
            crate::style::apply_theme(ui.ctx(), self.theme);
        }
        if !self.closing && ui.ctx().input(|i| i.viewport().close_requested()) {
            if self.dirty() {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.pending = Some(Pending::Close);
            } else {
                self.clear_autosave_state();
            }
        }
        self.receive_file();
        self.shortcuts(ui.ctx());
        self.edited();
        self.diagnostics_tick(ui.ctx());
        self.next_hovered_address = None;
        self.tutorial_anchors.clear();
        self.feature_rects.clear();
        let p = palette(ui);
        Panel::top("header")
            .frame(
                Frame::NONE
                    .fill(p.header_bg)
                    .inner_margin(Margin::symmetric(14, 9)),
            )
            .show(ui, |ui| {
                self.header(ui);
                if let Some(accent) = self.look.accent(ui.visuals().dark_mode) {
                    let rect = ui.max_rect();
                    let stripe = egui::Rect::from_min_max(
                        egui::pos2(rect.left(), rect.bottom() + 5.0),
                        egui::pos2(rect.right(), rect.bottom() + 9.0),
                    );
                    ui.painter().rect_filled(stripe, 0.0, accent);
                }
            });
        if self.recovery.is_some() {
            Panel::top("recovery")
                .frame(
                    Frame::NONE
                        .fill(p.rung_selected)
                        .inner_margin(Margin::symmetric(14, 6)),
                )
                .show(ui, |ui| self.recovery_banner(ui));
        }
        if self.slow_scan || self.sim.plc.phase_active() {
            Panel::top("slow_scan")
                .frame(
                    Frame::NONE
                        .fill(p.pale)
                        .inner_margin(Margin::symmetric(14, 5)),
                )
                .show(ui, |ui| self.slow_scan_bar(ui));
        }
        if self.inspected_snapshot().is_some() {
            Panel::top("time_travel")
                .frame(
                    Frame::NONE
                        .fill(p.amber.gamma_multiply(0.16))
                        .inner_margin(Margin::symmetric(14, 5)),
                )
                .show(ui, |ui| self.time_travel_bar(ui));
        }
        let status_resp = Panel::bottom("status")
            .frame(
                Frame::NONE
                    .fill(p.pale)
                    .inner_margin(Margin::symmetric(12, 3)),
            )
            .show(ui, |ui| self.status(ui));
        self.tutorial_anchors.status_bar = Some(status_resp.response.rect);
        if self.has_minimized_panels() {
            Panel::bottom("minimized")
                .frame(
                    Frame::NONE
                        .fill(p.surface)
                        .inner_margin(Margin::symmetric(12, 3)),
                )
                .show(ui, |ui| self.minimized_bar(ui));
        }
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(p.paper))
            .show(ui, |ui| self.panels_ui(ui));
        self.cards_view_ui(ui.ctx());
        self.dialogs(ui.ctx());
        self.new_project_ui(ui.ctx());
        self.command_palette_ui(ui.ctx());
        self.trail_window(ui.ctx());
        self.lesson_window(ui.ctx());
        self.challenge_window(ui.ctx());
        self.plant_zoom_ui(ui.ctx());
        self.tutorial_overlay(ui.ctx());
        self.experience_prompt_ui(ui.ctx());
        self.online_window_ui(ui.ctx());
        self.recipes_window_ui(ui.ctx());
        self.hardware_window_ui(ui.ctx());
        self.alarms_window_ui(ui.ctx());
        self.wiring_window(ui.ctx());
        self.rename_tag_window(ui.ctx());
        self.edited();
        if self.hovered_address != self.next_hovered_address {
            self.hovered_address = self.next_hovered_address;
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn jump_to_address(&mut self, addr: Address) {
        if self.page == Page::Text && !self.commit_text() {
            return;
        }
        if self.compiled != Some(self.editor.revision) {
            self.references = build_references(&self.editor.project);
        }
        let target_rung = self
            .references
            .writers(addr)
            .into_iter()
            .next()
            .or_else(|| self.references.readers(addr).into_iter().next());
        let Some(rung) = target_rung else {
            return;
        };
        if self.page != Page::Ladder {
            self.page = Page::Ladder;
            self.source = formatted_program(&self.editor.project);
        }
        let cursor = grid::find_in_rung(&self.editor.project.program, rung, &self.sim, addr)
            .unwrap_or_else(|| Cursor::root(rung, 0));
        self.editor.selected = cursor;
        self.scroll_to_rung = Some(rung);
    }
}

const THEME_KEY: &str = "clpsim.theme.v1";

impl Workbench {
    fn save_theme_preference(&self, storage: &mut dyn eframe::Storage) {
        if !self.uses_native_settings() {
            storage.set_string(THEME_KEY, platform::theme_tag(self.theme).to_owned());
        }
    }
}

impl eframe::App for Workbench {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.advance(ctx);
    }
    fn raw_input_hook(&mut self, _ctx: &egui::Context, _raw_input: &mut egui::RawInput) {
        #[cfg(target_arch = "wasm32")]
        if let Some(insets) = crate::viewport::current_safe_insets(_raw_input) {
            _raw_input.safe_area_insets = Some(insets);
        }
    }
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let previous = self.theme;
        self.show(ui);
        // A browser reload may precede the next automatic save.
        if previous != self.theme
            && let Some(storage) = frame.storage_mut()
        {
            self.save_theme_preference(storage);
        }
    }
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.save_layout(storage);
        self.save_experience(storage);
        self.save_theme_preference(storage);
    }
    /// Only explicit preferences and the panel layout are stored; the rest of the egui memory keeps its old behaviour.
    fn persist_egui_memory(&self) -> bool {
        false
    }
}

fn build_references(project: &Project) -> clp_ladder::CrossReference {
    clp_ladder::compile_with_udts(
        &project.program,
        &project.profile,
        &project.tags,
        &project.udts,
    )
    .map(|compiled| compiled.references)
    .unwrap_or_default()
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Run => "RUN",
        Mode::Stop => "STOP",
        Mode::Program => "PROGRAM",
    }
}

#[cfg(test)]
mod tests;
