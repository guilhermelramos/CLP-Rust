//! Card presentation screen (Fase 3, U4b).
//!
//! The collection lists every instruction and field-device card with search and category
//! filters. Opening one shows a large collectible-style sheet with the drawn symbol, content,
//! an animated timing diagram, its forms in the five profiles ("Em cada marca") and an
//! "Experimentar" action that loads the example into a new project. The same sheet type is
//! and app button/feature cards (toolbar buttons and menu commands).
use super::*;
use clp_plant::PLANTS;
use clp_scenario::cards::{
    self, Card, CardCategory, CardExample, CardField, CardValue, TimingStep,
};
use clp_scenario::equipment::{self, EquipmentCard, EquipmentCategory};
use clp_scenario::features::{self, FeatureCard};
use eframe::egui::{Align2, CornerRadius, CursorIcon, FontId, Pos2, Rect, Sense, UiBuilder, pos2};
use std::sync::OnceLock;

use super::icons::Icon;

const CARD_HEIGHT: f32 = 166.0;
const CARD_GAP: f32 = 10.0;

const INSTRUCTION_CATEGORIES: [CardCategory; 10] = [
    CardCategory::Bit,
    CardCategory::Timer,
    CardCategory::Counter,
    CardCategory::Compare,
    CardCategory::Math,
    CardCategory::Logic,
    CardCategory::Functions,
    CardCategory::Analog,
    CardCategory::Control,
    CardCategory::Block,
];

const EQUIPMENT_CATEGORIES: [EquipmentCategory; 5] = [
    EquipmentCategory::Comando,
    EquipmentCategory::Sensor,
    EquipmentCategory::Protecao,
    EquipmentCategory::Atuador,
    EquipmentCategory::Sinalizacao,
];

/// Reference to one card, from any of the three families of the library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CardRef {
    Instruction(String),
    Equipment(String),
    Feature(String),
}

/// Filter of the collection: all cards, one content group, or the future feature cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum CardFilter {
    #[default]
    All,
    Instruction(CardCategory),
    Equipment(EquipmentCategory),
    Features,
}

impl CardFilter {
    fn title(self) -> String {
        match self {
            Self::All => "Todas as categorias".into(),
            Self::Instruction(category) => format!("Instrução · {}", category.label()),
            Self::Equipment(category) => format!("Equipamento · {}", category.label()),
            Self::Features => "Botões e recursos do app".into(),
        }
    }

    fn options() -> Vec<Self> {
        let mut options = vec![Self::All];
        options.extend(INSTRUCTION_CATEGORIES.into_iter().map(Self::Instruction));
        options.extend(EQUIPMENT_CATEGORIES.into_iter().map(Self::Equipment));
        options.push(Self::Features);
        options
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DetailTab {
    Sheet,
    Brands,
}

/// Open card sheet state, including the animation clock of the timing diagram.
pub(super) struct CardDetail {
    pub(super) card: CardRef,
    pub(super) tab: DetailTab,
    opened_at: f64,
    paused_elapsed: Option<f64>,
    from_collection: bool,
    notice: Option<String>,
}

impl CardDetail {
    fn elapsed(&self, now: f64) -> f64 {
        self.paused_elapsed
            .unwrap_or_else(|| (now - self.opened_at).max(0.0))
    }

    pub(super) fn is_paused(&self) -> bool {
        self.paused_elapsed.is_some()
    }

    fn toggle_pause(&mut self, now: f64) {
        if let Some(elapsed) = self.paused_elapsed.take() {
            self.opened_at = now - elapsed;
        } else {
            self.paused_elapsed = Some((now - self.opened_at).max(0.0));
        }
    }

    fn reset_animation(&mut self, now: f64) {
        self.opened_at = now;
        self.paused_elapsed = None;
    }
}

/// Short-lived highlight of the real toolbar button or menu after "Mostrar na tela".
#[derive(Clone, Debug)]
pub(super) struct Spotlight {
    pub id: String,
    pub started_at: f64,
}

/// State of the card library and the open sheet.
#[derive(Default)]
pub(super) struct CardsState {
    pub(super) collection_open: bool,
    pub(super) query: String,
    pub(super) filter: CardFilter,
    pub(super) detail: Option<CardDetail>,
    pub(super) spotlight: Option<Spotlight>,
}

impl CardsState {
    fn open_detail(&mut self, card: CardRef, now: f64) {
        let from_collection = self.collection_open;
        self.detail = Some(CardDetail {
            card,
            tab: DetailTab::Sheet,
            opened_at: now,
            paused_elapsed: None,
            from_collection,
            notice: None,
        });
    }

    fn close_detail(&mut self) {
        self.detail = None;
    }
}

/// Bundled cards of app buttons and features, loaded and validated in `clp-scenario`.
pub(super) fn feature_cards() -> &'static [FeatureCard] {
    features::all().unwrap_or(&[])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CardKind {
    Instruction,
    Equipment,
    Feature,
}

impl CardKind {
    fn label(self) -> &'static str {
        match self {
            Self::Instruction => "Carta de instrução",
            Self::Equipment => "Carta de equipamento",
            Self::Feature => "Carta de recurso",
        }
    }

    fn article(self) -> &'static str {
        match self {
            Self::Instruction => "Instrução Ladder",
            Self::Equipment => "Equipamento de campo",
            Self::Feature => "Botão ou recurso do app",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CategoryKey {
    Bit,
    Timer,
    Counter,
    Compare,
    Math,
    Logic,
    Functions,
    Analog,
    Control,
    Block,
    Command,
    Sensor,
    Protection,
    Actuator,
    Signaling,
    Feature,
}

impl CategoryKey {
    fn from_instruction(category: CardCategory) -> Self {
        match category {
            CardCategory::Bit => Self::Bit,
            CardCategory::Timer => Self::Timer,
            CardCategory::Counter => Self::Counter,
            CardCategory::Compare => Self::Compare,
            CardCategory::Math => Self::Math,
            CardCategory::Logic => Self::Logic,
            CardCategory::Functions => Self::Functions,
            CardCategory::Analog => Self::Analog,
            CardCategory::Control => Self::Control,
            CardCategory::Block => Self::Block,
        }
    }

    fn from_equipment(category: EquipmentCategory) -> Self {
        match category {
            EquipmentCategory::Comando => Self::Command,
            EquipmentCategory::Sensor => Self::Sensor,
            EquipmentCategory::Protecao => Self::Protection,
            EquipmentCategory::Atuador => Self::Actuator,
            EquipmentCategory::Sinalizacao => Self::Signaling,
        }
    }
}

/// Accent colour for each category, readable with `accent_ink` on the art panel and as text on
/// the surface in both light and dark themes.
fn category_color(key: CategoryKey, p: Palette, dark: bool) -> Color32 {
    match key {
        CategoryKey::Bit | CategoryKey::Command => p.chart[0],
        CategoryKey::Timer | CategoryKey::Sensor => p.chart[1],
        CategoryKey::Counter | CategoryKey::Actuator => p.chart[2],
        CategoryKey::Compare | CategoryKey::Signaling => p.chart[3],
        CategoryKey::Control | CategoryKey::Protection => p.chart[4],
        CategoryKey::Math => {
            if dark {
                Color32::from_rgb(103, 216, 245)
            } else {
                Color32::from_rgb(12, 110, 138)
            }
        }
        CategoryKey::Logic => {
            if dark {
                Color32::from_rgb(179, 164, 255)
            } else {
                Color32::from_rgb(84, 72, 181)
            }
        }
        CategoryKey::Functions => {
            if dark {
                Color32::from_rgb(255, 154, 194)
            } else {
                Color32::from_rgb(166, 58, 107)
            }
        }
        CategoryKey::Analog => {
            if dark {
                Color32::from_rgb(166, 224, 122)
            } else {
                Color32::from_rgb(63, 125, 32)
            }
        }
        CategoryKey::Block => {
            if dark {
                Color32::from_rgb(184, 196, 212)
            } else {
                Color32::from_rgb(75, 85, 99)
            }
        }
        CategoryKey::Feature => {
            if dark {
                Color32::from_rgb(196, 181, 255)
            } else {
                Color32::from_rgb(86, 72, 150)
            }
        }
    }
}

fn accent_ink(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(12, 19, 27)
    } else {
        WHITE
    }
}

#[derive(Clone, Debug)]
enum SymbolArt {
    Instruction(String),
    Equipment(String),
    Feature(String),
}

#[derive(Clone)]
struct ExampleView {
    program: String,
    tags: Vec<(String, String)>,
    initials: Vec<(String, String)>,
}

impl ExampleView {
    fn from_example(example: &CardExample) -> Self {
        Self {
            program: example.program.clone(),
            tags: example
                .tags
                .iter()
                .map(|(name, address)| (name.clone(), address.clone()))
                .collect(),
            initials: example
                .initials
                .iter()
                .map(|(name, value)| (name.clone(), value.literal_text()))
                .collect(),
        }
    }
}

#[derive(Clone, Debug)]
struct BrandRow {
    title: String,
    name: String,
    form: String,
    available: bool,
    active: bool,
}

/// Owned presentation model shared by instruction, equipment and future feature cards.
struct Sheet {
    kind: CardKind,
    name: String,
    category: String,
    category_key: CategoryKey,
    summary: String,
    description: String,
    symbol: SymbolArt,
    mnemonic: String,
    inputs: Vec<CardField>,
    outputs: Vec<CardField>,
    parameters: Vec<CardField>,
    connection: Vec<CardField>,
    symbol_note: Option<String>,
    industry: Option<String>,
    example: Option<ExampleView>,
    timing: Vec<TimingStep>,
    lanes: Vec<TimingLane>,
    errors: Vec<String>,
    brands: Vec<BrandRow>,
    related_instructions: Vec<(String, String)>,
    related_equipment: Vec<(String, String)>,
    plants: Vec<String>,
}

impl Sheet {
    fn from_instruction(card: &Card, active_id: Option<&str>) -> Self {
        let brands = cards::PROFILE_IDS
            .iter()
            .filter_map(|&id| {
                let form = card.profiles.get(id)?;
                Some(BrandRow {
                    title: profile_title(id),
                    name: form.name.clone(),
                    form: form.form.clone(),
                    available: form.available,
                    active: active_id == Some(id),
                })
            })
            .collect();
        let mnemonic = active_id
            .and_then(|id| card.profiles.get(id))
            .map_or_else(|| card.instruction.clone(), |form| form.name.clone());
        let related_equipment = equipment::for_instruction(&card.instruction)
            .unwrap_or_default()
            .iter()
            .map(|item| (item.id.clone(), item.name.clone()))
            .collect();
        Self {
            kind: CardKind::Instruction,
            name: card.name.clone(),
            category: card.category.label().into(),
            category_key: CategoryKey::from_instruction(card.category),
            summary: card.summary.clone(),
            description: card.description.clone(),
            symbol: SymbolArt::Instruction(card.instruction.clone()),
            mnemonic,
            inputs: card.inputs.clone(),
            outputs: card.outputs.clone(),
            parameters: card.parameters.clone(),
            connection: Vec::new(),
            symbol_note: None,
            industry: None,
            example: Some(ExampleView::from_example(&card.example)),
            timing: card.timing.clone(),
            lanes: timing_lanes(&card.timing),
            errors: card.common_errors.clone(),
            brands,
            related_instructions: Vec::new(),
            related_equipment,
            plants: Vec::new(),
        }
    }

    fn from_equipment(card: &EquipmentCard) -> Self {
        let related_instructions = card
            .instructions
            .iter()
            .map(|instruction| {
                let title = cards::find(instruction)
                    .ok()
                    .flatten()
                    .map_or_else(|| instruction.clone(), |found| found.name.clone());
                (instruction.clone(), title)
            })
            .collect();
        let plants = card
            .plants
            .iter()
            .map(|id| {
                PLANTS
                    .iter()
                    .find(|(plant_id, _)| plant_id == id)
                    .map_or_else(|| id.clone(), |(_, name)| (*name).to_string())
            })
            .collect();
        Self {
            kind: CardKind::Equipment,
            name: card.name.clone(),
            category: card.category.label().into(),
            category_key: CategoryKey::from_equipment(card.category),
            summary: card.summary.clone(),
            description: card.description.clone(),
            symbol: SymbolArt::Equipment(card.id.clone()),
            mnemonic: "Equipamento".into(),
            inputs: Vec::new(),
            outputs: Vec::new(),
            parameters: Vec::new(),
            connection: card.connection.clone(),
            symbol_note: Some(card.symbol.clone()),
            industry: Some(card.industry.clone()),
            example: Some(ExampleView::from_example(&card.example)),
            timing: card.timing.clone(),
            lanes: timing_lanes(&card.timing),
            errors: card.common_errors.clone(),
            brands: Vec::new(),
            related_instructions,
            related_equipment: Vec::new(),
            plants,
        }
    }

    fn from_feature(card: &FeatureCard) -> Self {
        Self {
            kind: CardKind::Feature,
            name: card.name.clone(),
            category: card.category.clone(),
            category_key: CategoryKey::Feature,
            summary: card.summary.clone(),
            description: card.description.clone(),
            symbol: SymbolArt::Feature(card.id.clone()),
            mnemonic: "Recurso".into(),
            inputs: card.inputs.clone(),
            outputs: card.outputs.clone(),
            parameters: card.parameters.clone(),
            connection: Vec::new(),
            symbol_note: None,
            industry: None,
            example: card.example.as_ref().map(ExampleView::from_example),
            timing: card.timing.clone(),
            lanes: timing_lanes(&card.timing),
            errors: card.common_errors.clone(),
            brands: Vec::new(),
            related_instructions: Vec::new(),
            related_equipment: Vec::new(),
            plants: Vec::new(),
        }
    }
}

fn project_from_example(name: &str, example: &CardExample) -> clp_scenario::Result<Project> {
    let iec = Profile::builtin("iec")?;
    let mut project = Project::free(name, "iec")?;
    project.program = Diagram::parse_for_profile(&example.program, &iec)?;
    project.tags = example.tags.clone();
    project.scenarios[0].tags.clone_from(&project.tags);
    project.scenarios[0].scan_ms = 10;
    project.scenarios[0].step_ms = 5;
    for (tag, value) in &example.initials {
        if !project.tags.contains_key(tag) {
            return Err(clp_scenario::Error::Invalid(format!(
                "Valor inicial para tag inexistente '{tag}' no exemplo {name}"
            )));
        }
        project.tag_meta.insert(
            tag.clone(),
            clp_scenario::TagMeta {
                initial: Some(value.literal_text()),
                comment: String::new(),
            },
        );
    }
    clp_ladder::compile_with_udts(
        &project.program,
        &project.profile,
        &project.tags,
        &project.udts,
    )?;
    Ok(project)
}

fn profile_title(id: &str) -> String {
    Profile::builtin(id).map_or_else(|_| id.to_ascii_uppercase(), |profile| profile.name)
}

/// The built-in profile id matching the open project profile name, if any.
fn active_profile_id(profile: &Profile) -> Option<&'static str> {
    BUILTINS.iter().find_map(|&(id, _)| {
        Profile::builtin(id)
            .ok()
            .filter(|candidate| candidate.name == profile.name)
            .map(|_| id)
    })
}

/// Equipment examples start in IEC; load them in the active profile when the conversion fits,
/// keeping the IEC original as fallback.
fn experiment_equipment_example(
    found: &EquipmentCard,
    target: &str,
) -> clp_scenario::Result<Project> {
    let project = found.example_project()?;
    if target == "iec" {
        return Ok(project);
    }
    let Ok(profile) = Profile::builtin(target) else {
        return Ok(project);
    };
    Ok(project.converted(profile).unwrap_or(project))
}

/// How a real toolbar button or menu command looks, for the card art and the 2 s spotlight.
#[derive(Clone, Debug)]
pub(super) enum FeatureVisual {
    Tool {
        icon: Option<Icon>,
        label: &'static str,
        name: &'static str,
        shortcut: &'static str,
    },
    Menu {
        menu: &'static str,
        title: String,
        shortcut: &'static str,
    },
}

fn tool_icon(tool: menubar::Tool) -> Option<Icon> {
    use menubar::Tool;
    match tool {
        Tool::New => Some(Icon::New),
        Tool::Open => Some(Icon::Open),
        Tool::Save => Some(Icon::Save),
        Tool::Undo => Some(Icon::Undo),
        Tool::Redo => Some(Icon::Redo),
        Tool::Pause => Some(Icon::Pause),
        Tool::Resume => Some(Icon::Resume),
        Tool::Step => Some(Icon::Step),
        Tool::Breakpoint => Some(Icon::Breakpoint),
        Tool::Phases => Some(Icon::Phases),
        Tool::Theme => Some(Icon::Theme),
        Tool::PlantZoom => Some(Icon::Plant),
        Tool::Run | Tool::Stop | Tool::Program | Tool::Speed | Tool::Clock => None,
    }
}

fn menu_label(category: &str) -> &'static str {
    match category {
        "Edição" => "Editar",
        "Arquivo" => "Arquivo",
        "Exibir" => "Exibir",
        "Projeto" => "Projeto",
        "Simulação" => "Simulação",
        "Depurar" => "Depurar",
        "Aprender" => "Aprender",
        "Ajuda" => "Ajuda",
        _ => "Ajuda",
    }
}

fn feature_visuals() -> &'static BTreeMap<String, FeatureVisual> {
    static VISUALS: OnceLock<BTreeMap<String, FeatureVisual>> = OnceLock::new();
    VISUALS.get_or_init(|| {
        let mut map = BTreeMap::new();
        for tool in menubar::ALL_TOOLS {
            let id = feature_for_tool(tool);
            let help = tool.help();
            map.insert(
                id.to_owned(),
                FeatureVisual::Tool {
                    icon: tool_icon(tool),
                    label: help.label,
                    name: help.name,
                    shortcut: help.shortcut,
                },
            );
        }
        for item in palette::all_commands() {
            let Some(id) = feature_for_command(&item.action) else {
                continue;
            };
            if map.contains_key(id) {
                continue;
            }
            let menu = features::find(id)
                .ok()
                .flatten()
                .map_or("Exibir", |card| menu_label(&card.category));
            map.insert(
                id.to_owned(),
                FeatureVisual::Menu {
                    menu,
                    title: item.title,
                    shortcut: item.shortcut,
                },
            );
        }
        for (id, menu, title, shortcut) in [
            ("abrir_recente", "Arquivo", "Abrir arquivo recente", ""),
            ("limpar_recentes", "Arquivo", "Limpar recentes", ""),
            ("paleta_comandos", "Ajuda", "Paleta de comandos…", "Ctrl+K"),
        ] {
            map.entry(id.to_owned())
                .or_insert_with(|| FeatureVisual::Menu {
                    menu,
                    title: title.to_owned(),
                    shortcut,
                });
        }
        map
    })
}

pub(super) fn feature_visual(id: &str) -> Option<&'static FeatureVisual> {
    feature_visuals().get(id)
}

fn paint_feature_symbol(painter: &egui::Painter, rect: Rect, id: &str, ink: Color32) {
    let Some(visual) = feature_visual(id) else {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "?",
            FontId::proportional(24.0),
            ink,
        );
        return;
    };
    let compact = rect.width() < 100.0 || rect.height() < 70.0;
    match visual {
        FeatureVisual::Tool {
            icon,
            label,
            shortcut,
            ..
        } => {
            if compact {
                let plate = rect.shrink(4.0);
                painter.rect_filled(plate, CornerRadius::same(6), ink.gamma_multiply(0.16));
                painter.text(
                    plate.center(),
                    Align2::CENTER_CENTER,
                    truncate_chars(label, 5),
                    FontId::new(11.0, egui::FontFamily::Name("heading".into())),
                    ink,
                );
                return;
            }
            let plate = Rect::from_center_size(
                pos2(rect.center().x, rect.center().y - 8.0),
                vec2(
                    (rect.width() - 36.0).clamp(96.0, 196.0),
                    (rect.height() * 0.36).clamp(36.0, 48.0),
                ),
            );
            painter.rect_filled(plate, CornerRadius::same(8), ink.gamma_multiply(0.17));
            painter.rect_stroke(
                plate,
                CornerRadius::same(8),
                Stroke::new(1.6, ink),
                egui::StrokeKind::Inside,
            );
            let font = FontId::new(17.0, egui::FontFamily::Name("heading".into()));
            if let Some(icon) = icon {
                icon.paint(painter, pos2(plate.left() + 25.0, plate.center().y), ink);
                painter.text(
                    pos2(plate.left() + 44.0, plate.center().y),
                    Align2::LEFT_CENTER,
                    truncate_chars(label, 12),
                    font,
                    ink,
                );
            } else {
                painter.text(
                    plate.center(),
                    Align2::CENTER_CENTER,
                    truncate_chars(label, 12),
                    font,
                    ink,
                );
            }
            if !shortcut.is_empty() {
                let key = truncate_chars(shortcut, 15);
                let size = painter
                    .layout_no_wrap(key.clone(), FontId::monospace(11.5), ink)
                    .size();
                let key_rect = Rect::from_center_size(
                    pos2(rect.center().x, plate.bottom() + 19.0),
                    size + vec2(18.0, 8.0),
                );
                painter.rect_filled(key_rect, CornerRadius::same(5), ink.gamma_multiply(0.14));
                painter.rect_stroke(
                    key_rect,
                    CornerRadius::same(5),
                    Stroke::new(1.0, ink.gamma_multiply(0.65)),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    key_rect.center(),
                    Align2::CENTER_CENTER,
                    key,
                    FontId::monospace(11.5),
                    ink,
                );
            }
        }
        FeatureVisual::Menu {
            menu,
            title,
            shortcut,
        } => {
            if compact {
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    menu.chars().take(3).collect::<String>(),
                    FontId::new(11.0, egui::FontFamily::Name("heading".into())),
                    ink,
                );
                return;
            }
            painter.text(
                pos2(rect.center().x, rect.top() + 8.0),
                Align2::CENTER_TOP,
                format!("Menu {menu}"),
                FontId::proportional(11.0),
                ink.gamma_multiply(0.88),
            );
            let row = Rect::from_min_max(
                pos2(rect.left() + 2.0, rect.top() + 26.0),
                pos2(rect.right() - 2.0, rect.bottom() - 6.0),
            );
            painter.rect_filled(row, CornerRadius::same(8), ink.gamma_multiply(0.14));
            painter.rect_stroke(
                row,
                CornerRadius::same(8),
                Stroke::new(1.4, ink.gamma_multiply(0.82)),
                egui::StrokeKind::Inside,
            );
            let title_y = row.top() + 18.0;
            let gx = row.left() + 13.0;
            for dy in [-4.5_f32, 0.0, 4.5] {
                painter.line_segment(
                    [pos2(gx, title_y + dy), pos2(gx + 10.0, title_y + dy)],
                    Stroke::new(1.5, ink),
                );
            }
            let title_room = (row.width() - 48.0).max(40.0);
            let chars = ((title_room / 7.4).max(10.0)) as usize;
            let title_text = truncate_chars(title, chars.min(28));
            painter.text(
                pos2(row.left() + 31.0, title_y),
                Align2::LEFT_CENTER,
                title_text,
                FontId::proportional(14.0),
                ink,
            );
            if !shortcut.is_empty() {
                let key_text = truncate_chars(shortcut, 15);
                let key_size = painter
                    .layout_no_wrap(key_text.clone(), FontId::monospace(10.5), ink)
                    .size();
                let key_rect = Rect::from_center_size(
                    pos2(row.right() - 10.0 - key_size.x * 0.5, row.bottom() - 15.0),
                    key_size + vec2(12.0, 5.0),
                );
                painter.rect_filled(key_rect, CornerRadius::same(4), ink.gamma_multiply(0.16));
                painter.text(
                    key_rect.center(),
                    Align2::CENTER_CENTER,
                    key_text,
                    FontId::monospace(10.5),
                    ink,
                );
            }
        }
    }
}

fn sheet_for(reference: &CardRef, active_id: Option<&str>) -> Option<Sheet> {
    match reference {
        CardRef::Instruction(instruction) => cards::find(instruction)
            .ok()
            .flatten()
            .map(|card| Sheet::from_instruction(card, active_id)),
        CardRef::Equipment(id) => equipment::find(id)
            .ok()
            .flatten()
            .map(Sheet::from_equipment),
        CardRef::Feature(id) => feature_cards()
            .iter()
            .find(|card| card.id == *id)
            .map(Sheet::from_feature),
    }
}

/// Best matching field-device card for a plant drawing part.
fn equipment_id_for_plant_port(plant: &str, port: &str) -> Option<&'static str> {
    let id = match port {
        "start" | "request" | "remote" | "call1" | "call2" | "call3" => "botoeira_na",
        // The plant's stop is a normally open contact (1 while pressed), like the other
        // buttons; only `estop` rests closed (see `clp_scenario::control_rests_closed`).
        "stop" => "botoeira_na",
        "estop" => "botao_emergencia",
        "sel_manual" | "sel_auto" | "automatic" => "chave_seletora",
        "thermal" => "rele_termico",
        "main" | "up" | "pump" | "pump1" | "pump2" | "speed" | "mix" | "compressor" | "belt"
        | "opening" | "closing" | "entry_arm" | "exit_arm" => "motor",
        "running" | "run1" | "run2" => "encoder",
        "star" | "delta" => "contator",
        "valve" | "dose_a" | "dose_b" | "drain" => "valvula_solenoide",
        "reject" | "extend_a" | "extend_b" => "cilindro_pneumatico",
        "heat" | "heater" => "resistencia_aquecimento",
        "temperature" | "temp" | "level" | "setpoint" => "transmissor_analogico",
        "high" | "low" if matches!(plant, "tank" | "pumps" | "mixer") => "boia_nivel",
        "high" | "low" | "a_in" | "a_out" | "b_in" | "b_out" | "floor1" | "floor2" | "floor3"
        | "opened" | "closed" | "door" => "fim_de_curso",
        "entry" | "defective" | "exit" | "filled" | "present" | "car" => "sensor_fotoeletrico",
        "entry_wait" | "exit_wait" | "entry_loop" | "exit_loop" => "sensor_indutivo",
        "green_a" | "green_b" | "walk" | "lamp" | "lamp_run" | "lamp_manual" | "lamp_fault"
        | "alarm" | "warning" | "batch" | "full_sign" => "lampada_sinaleira",
        "horn" => "buzina",
        _ => return None,
    };
    Some(id)
}

fn fold_text(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for c in text.chars() {
        let mapped = match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            other => other.to_lowercase().next().unwrap_or(other),
        };
        result.push(mapped);
    }
    result
}

fn instruction_search_text(card: &Card) -> String {
    let mut text = format!(
        "{} {} {} {} {}",
        card.instruction,
        card.name,
        card.category.label(),
        card.summary,
        card.description
    );
    for (_, form) in card.profiles.iter() {
        text.push(' ');
        text.push_str(&form.name);
        text.push(' ');
        text.push_str(&form.form);
    }
    for error in &card.common_errors {
        text.push(' ');
        text.push_str(error);
    }
    fold_text(&text)
}

fn equipment_search_text(card: &EquipmentCard) -> String {
    let mut text = format!(
        "{} {} {} {} {} {}",
        card.id,
        card.name,
        card.category.label(),
        card.summary,
        card.description,
        card.symbol
    );
    text.push(' ');
    text.push_str(&card.industry);
    for instruction in &card.instructions {
        text.push(' ');
        text.push_str(instruction);
    }
    fold_text(&text)
}

fn matching_cards(query: &str, filter: CardFilter) -> Vec<CardRef> {
    let terms: Vec<String> = query.split_whitespace().map(fold_text).collect();
    let mut result = Vec::new();
    for &category in &INSTRUCTION_CATEGORIES {
        match filter {
            CardFilter::All => {}
            CardFilter::Instruction(selected) if selected == category => {}
            CardFilter::Instruction(_) | CardFilter::Equipment(_) | CardFilter::Features => {
                continue;
            }
        }
        for card in cards::all().unwrap_or(&[]) {
            if card.category != category {
                continue;
            }
            let haystack = instruction_search_text(card);
            if terms.iter().all(|term| haystack.contains(term)) {
                result.push(CardRef::Instruction(card.instruction.clone()));
            }
        }
    }
    for &category in &EQUIPMENT_CATEGORIES {
        match filter {
            CardFilter::All => {}
            CardFilter::Equipment(selected) if selected == category => {}
            CardFilter::Equipment(_) | CardFilter::Instruction(_) | CardFilter::Features => {
                continue;
            }
        }
        for card in equipment::all().unwrap_or(&[]) {
            if card.category != category {
                continue;
            }
            let haystack = equipment_search_text(card);
            if terms.iter().all(|term| haystack.contains(term)) {
                result.push(CardRef::Equipment(card.id.clone()));
            }
        }
    }
    if matches!(filter, CardFilter::All | CardFilter::Features) {
        for card in feature_cards() {
            let haystack = fold_text(&format!(
                "{} {} {} {} {}",
                card.id, card.name, card.category, card.summary, card.description
            ));
            if terms.iter().all(|term| haystack.contains(term)) {
                result.push(CardRef::Feature(card.id.clone()));
            }
        }
    }
    result
}

struct CardListing {
    reference: CardRef,
    name: String,
    summary: String,
    category: String,
    category_key: CategoryKey,
    badge: String,
    symbol: SymbolArt,
}

fn listing_for(reference: &CardRef, active_id: Option<&str>) -> Option<CardListing> {
    match reference {
        CardRef::Instruction(instruction) => {
            let card = cards::find(instruction).ok().flatten()?;
            Some(CardListing {
                reference: reference.clone(),
                name: card.name.clone(),
                summary: card.summary.clone(),
                category: card.category.label().into(),
                category_key: CategoryKey::from_instruction(card.category),
                badge: active_id
                    .and_then(|id| card.profiles.get(id))
                    .map_or_else(|| card.instruction.clone(), |form| form.name.clone()),
                symbol: SymbolArt::Instruction(card.instruction.clone()),
            })
        }
        CardRef::Equipment(id) => {
            let card = equipment::find(id).ok().flatten()?;
            Some(CardListing {
                reference: reference.clone(),
                name: card.name.clone(),
                summary: card.summary.clone(),
                category: card.category.label().into(),
                category_key: CategoryKey::from_equipment(card.category),
                badge: "Equipamento".into(),
                symbol: SymbolArt::Equipment(card.id.clone()),
            })
        }
        CardRef::Feature(id) => {
            let card = feature_cards().iter().find(|card| card.id == *id)?;
            Some(CardListing {
                reference: reference.clone(),
                name: card.name.clone(),
                summary: card.summary.clone(),
                category: card.category.clone(),
                category_key: CategoryKey::Feature,
                badge: "Recurso".into(),
                symbol: SymbolArt::Feature(card.id.clone()),
            })
        }
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut result: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    result.push('…');
    result
}

// ---------------------------------------------------------------------------
// Timing diagram model and drawing
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct TimingLane {
    name: String,
    output: bool,
    values: Vec<CardValue>,
}

impl TimingLane {
    fn is_digital(&self) -> bool {
        self.values
            .iter()
            .all(|value| matches!(value, CardValue::Bool(_)))
    }

    fn numeric(value: &CardValue) -> f64 {
        match value {
            CardValue::Bool(on) => f64::from(u8::from(*on)),
            CardValue::Integer(number) => *number as f64,
            CardValue::Number(number) => *number,
            CardValue::Text(text) => text.parse::<f64>().unwrap_or(0.0),
        }
    }
}

fn timing_lanes(steps: &[TimingStep]) -> Vec<TimingLane> {
    let mut keys: Vec<(String, bool)> = Vec::new();
    for step in steps {
        for key in step.inputs.keys() {
            if !keys.iter().any(|(name, _)| name == key) {
                keys.push((key.clone(), false));
            }
        }
        for key in step.outputs.keys() {
            if !keys.iter().any(|(name, _)| name == key) {
                keys.push((key.clone(), true));
            }
        }
    }
    keys.into_iter()
        .map(|(name, output)| {
            let mut values: Vec<CardValue> = Vec::with_capacity(steps.len());
            for step in steps {
                let source = if output { &step.outputs } else { &step.inputs };
                let value = source
                    .get(&name)
                    .cloned()
                    .or_else(|| values.last().cloned())
                    .unwrap_or(CardValue::Bool(false));
                values.push(value);
            }
            TimingLane {
                name,
                output,
                values,
            }
        })
        .collect()
}

fn format_card_value(value: &CardValue) -> String {
    match value {
        CardValue::Bool(on) => if *on { "1" } else { "0" }.into(),
        CardValue::Integer(number) => number.to_string(),
        CardValue::Number(number) => {
            if (number.fract()).abs() < 1e-6 {
                format!("{number:.0}")
            } else {
                format!("{number:.2}")
            }
        }
        CardValue::Text(text) => text.clone(),
    }
}

#[derive(Clone, Copy, Debug)]
struct TimingFrame {
    step: usize,
    time_ms: f64,
    progress: f32,
}

fn timing_frame(steps: &[TimingStep], elapsed_s: f64) -> TimingFrame {
    let last_ms = steps.iter().map(|step| step.at_ms).max().unwrap_or(0) as f64;
    let hold_ms = 900.0;
    let cycle = (last_ms + hold_ms).max(1400.0);
    let elapsed_ms = (elapsed_s.max(0.0) * 1000.0).rem_euclid(cycle);
    let active_ms = elapsed_ms.min(last_ms);
    let step = steps
        .iter()
        .rposition(|step| step.at_ms as f64 <= active_ms + 1e-6)
        .unwrap_or(0);
    let progress = if last_ms > 0.0 {
        (active_ms / last_ms).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    TimingFrame {
        step,
        time_ms: active_ms,
        progress,
    }
}

fn timing_diagram(
    ui: &mut Ui,
    steps: &[TimingStep],
    lanes: &[TimingLane],
    elapsed_s: f64,
    p: Palette,
) {
    if steps.is_empty() || lanes.is_empty() {
        ui.label(
            RichText::new("Sem diagrama de tempo para este exemplo.")
                .size(12.5)
                .color(p.sub),
        );
        return;
    }
    let width = ui.available_width().max(180.0);
    let lane_h = 30.0;
    let height = 44.0 + lanes.len() as f32 * lane_h;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    response.on_hover_text(
        "A animação segue os mesmos passos do exemplo: entradas primeiro, saídas depois do scan.",
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(10), p.pale);
    let frame = timing_frame(steps, elapsed_s);
    let label_w = (width * 0.32).clamp(76.0, 128.0);
    let plot_left = rect.left() + label_w + 10.0;
    let plot_right = rect.right() - 10.0;
    let plot_w = (plot_right - plot_left).max(50.0);
    let plot_top = rect.top() + 22.0;
    let plot_bottom = rect.bottom() - 8.0;
    let last_ms = steps.iter().map(|step| step.at_ms).max().unwrap_or(0) as f32;
    let x_of = |ms: u64| -> f32 {
        if last_ms <= 0.0 {
            plot_left
        } else {
            plot_left + plot_w * (ms as f32 / last_ms).clamp(0.0, 1.0)
        }
    };
    // Header: legend and step counter.
    painter.text(
        pos2(rect.left() + 10.0, rect.top() + 11.0),
        Align2::LEFT_CENTER,
        format!(
            "passo {}/{} · {} ms",
            frame.step + 1,
            steps.len(),
            frame.time_ms.round() as u64
        ),
        FontId::monospace(11.0),
        p.sub,
    );
    painter.text(
        pos2(rect.right() - 10.0, rect.top() + 11.0),
        Align2::RIGHT_CENTER,
        "entrada azul · saída verde",
        FontId::proportional(10.5),
        p.sub,
    );
    // Step grid lines and active interval band.
    for (index, step) in steps.iter().enumerate() {
        let x = x_of(step.at_ms);
        painter.line_segment(
            [pos2(x, plot_top - 2.0), pos2(x, plot_bottom)],
            Stroke::new(1.0, p.line),
        );
        if index == frame.step {
            let next_x = steps
                .get(index + 1)
                .map_or(plot_right, |next| x_of(next.at_ms));
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(x, plot_top - 2.0),
                    pos2(next_x.max(x + 2.0), plot_bottom),
                ),
                CornerRadius::same(2),
                p.rung_selected,
            );
        }
    }
    // Lanes.
    for (index, lane) in lanes.iter().enumerate() {
        let row_top = plot_top + index as f32 * lane_h;
        let row_center = row_top + lane_h * 0.5;
        let high = row_top + 5.0;
        let low = row_top + lane_h - 7.0;
        let color = if lane.output { p.live } else { p.blue };
        let current = lane
            .values
            .get(frame.step)
            .cloned()
            .unwrap_or(CardValue::Bool(false));
        let name_width = (label_w - 34.0).max(30.0);
        let max_chars = ((name_width / 6.3).floor() as usize).max(4);
        painter.text(
            pos2(rect.left() + 10.0, row_center),
            Align2::LEFT_CENTER,
            truncate_chars(&lane.name, max_chars),
            FontId::monospace(11.0),
            p.ink,
        );
        painter.text(
            pos2(plot_left - 6.0, row_center),
            Align2::RIGHT_CENTER,
            format_card_value(&current),
            bold(11.5),
            color,
        );
        painter.line_segment(
            [pos2(plot_left, row_center), pos2(plot_right, row_center)],
            Stroke::new(1.0, p.line.gamma_multiply(0.6)),
        );
        if lane.is_digital() {
            let mut points: Vec<Pos2> = Vec::new();
            let value_at = |idx: usize| -> bool {
                matches!(lane.values.get(idx), Some(CardValue::Bool(true)))
            };
            let y_of = |on: bool| if on { high } else { low };
            points.push(pos2(plot_left, y_of(value_at(0))));
            for (idx, step) in steps.iter().enumerate().skip(1) {
                let previous = y_of(value_at(idx - 1));
                let next = y_of(value_at(idx));
                let x = x_of(step.at_ms);
                points.push(pos2(x, previous));
                if (next - previous).abs() > 0.1 {
                    points.push(pos2(x, next));
                }
            }
            let last_y = y_of(value_at(steps.len().saturating_sub(1)));
            points.push(pos2(plot_right, last_y));
            // Filled high intervals make the level readable without relying on colour alone.
            for idx in 0..steps.len() {
                if value_at(idx) {
                    let x0 = x_of(steps[idx].at_ms);
                    let x1 = steps
                        .get(idx + 1)
                        .map_or(plot_right, |next| x_of(next.at_ms));
                    painter.rect_filled(
                        Rect::from_min_max(pos2(x0, high), pos2(x1, low)),
                        CornerRadius::ZERO,
                        color.gamma_multiply(0.22),
                    );
                }
            }
            painter.add(egui::Shape::line(points, Stroke::new(2.0, color)));
        } else {
            let values: Vec<f64> = lane.values.iter().map(TimingLane::numeric).collect();
            let min = values.iter().copied().fold(f64::INFINITY, f64::min);
            let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let range = (max - min).abs();
            let y_of = |value: f64| -> f32 {
                if range < 1e-9 {
                    (high + low) * 0.5
                } else {
                    let frac = ((value - min) / range).clamp(0.0, 1.0) as f32;
                    low - frac * (low - high)
                }
            };
            let mut points: Vec<Pos2> = Vec::new();
            points.push(pos2(plot_left, y_of(values[0])));
            for (idx, step) in steps.iter().enumerate().skip(1) {
                let previous = y_of(values[idx - 1]);
                let next = y_of(values[idx]);
                let x = x_of(step.at_ms);
                points.push(pos2(x, previous));
                if (next - previous).abs() > 0.1 {
                    points.push(pos2(x, next));
                }
            }
            let last_y = y_of(*values.last().unwrap_or(&0.0));
            points.push(pos2(plot_right, last_y));
            painter.add(egui::Shape::line(points, Stroke::new(2.0, color)));
            for (idx, value) in values.iter().enumerate() {
                painter.circle_filled(pos2(x_of(steps[idx].at_ms), y_of(*value)), 2.8, color);
            }
        }
    }
    // Moving playhead.
    let play_x = plot_left + plot_w * frame.progress;
    painter.line_segment(
        [pos2(play_x, plot_top - 4.0), pos2(play_x, plot_bottom)],
        Stroke::new(2.0, p.amber),
    );
    painter.circle_filled(pos2(play_x, plot_top - 4.0), 4.0, p.amber);
    painter.text(
        pos2(plot_left, rect.bottom() - 1.0),
        Align2::LEFT_BOTTOM,
        "0 ms",
        FontId::monospace(9.5),
        p.sub,
    );
    painter.text(
        pos2(plot_right, rect.bottom() - 1.0),
        Align2::RIGHT_BOTTOM,
        format!("{last_ms:.0} ms"),
        FontId::monospace(9.5),
        p.sub,
    );
}

// ---------------------------------------------------------------------------
// Symbol drawings (Ladder elements and electrical field-device symbols)
// ---------------------------------------------------------------------------

fn paint_symbol(painter: &egui::Painter, rect: Rect, art: &SymbolArt, ink: Color32) {
    let scale = (rect.width() / 120.0).min(rect.height() / 70.0).max(0.25);
    let center = rect.center();
    let point = |x: f32, y: f32| center + vec2(x * scale, y * scale);
    let stroke = |w: f32| Stroke::new((w * scale).max(1.1), ink);
    match art {
        SymbolArt::Instruction(op) => {
            draw_instruction_symbol(painter, op, point, stroke, ink, scale)
        }
        SymbolArt::Equipment(id) => draw_equipment_symbol(painter, id, point, stroke, ink, scale),
        SymbolArt::Feature(id) => paint_feature_symbol(painter, rect, id, ink),
    }
}

fn draw_instruction_symbol(
    painter: &egui::Painter,
    op: &str,
    point: impl Fn(f32, f32) -> Pos2,
    stroke: impl Fn(f32) -> Stroke,
    ink: Color32,
    scale: f32,
) {
    let upper = op.to_ascii_uppercase();
    match upper.as_str() {
        "NO" | "NC" | "P" | "N" => {
            painter.line_segment([point(-48.0, 0.0), point(-10.0, 0.0)], stroke(2.8));
            painter.line_segment([point(10.0, 0.0), point(48.0, 0.0)], stroke(2.8));
            painter.line_segment([point(-9.0, -20.0), point(-9.0, 20.0)], stroke(3.4));
            painter.line_segment([point(9.0, -20.0), point(9.0, 20.0)], stroke(3.4));
            if upper == "NC" {
                painter.line_segment([point(-6.0, 22.0), point(6.0, -22.0)], stroke(2.8));
            }
            if upper == "P" || upper == "N" {
                painter.text(
                    point(0.0, -34.0),
                    Align2::CENTER_CENTER,
                    if upper == "P" { "P" } else { "N" },
                    FontId::new(
                        (16.0 * scale).max(8.0),
                        egui::FontFamily::Name("heading".into()),
                    ),
                    ink,
                );
            }
        }
        "COIL" | "NOT_COIL" | "SET" | "RESET" => {
            painter.line_segment([point(-48.0, 0.0), point(-24.0, 0.0)], stroke(2.8));
            painter.line_segment([point(24.0, 0.0), point(48.0, 0.0)], stroke(2.8));
            if matches!(upper.as_str(), "SET" | "RESET") {
                let r = Rect::from_min_max(point(-24.0, -20.0), point(24.0, 20.0));
                painter.rect_stroke(
                    r,
                    CornerRadius::same(0),
                    stroke(2.8),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    point(0.0, 0.0),
                    Align2::CENTER_CENTER,
                    if upper == "SET" { "S" } else { "R" },
                    FontId::new(
                        (19.0 * scale).max(8.0),
                        egui::FontFamily::Name("heading".into()),
                    ),
                    ink,
                );
            } else {
                for sign in [-1.0_f32, 1.0] {
                    let points: Vec<Pos2> = (0..=14)
                        .map(|i| {
                            let angle = (i as f32 / 14.0 - 0.5) * 2.35;
                            point(sign * (5.0 + angle.cos() * 11.0), angle.sin() * 20.0)
                        })
                        .collect();
                    painter.add(egui::Shape::line(points, stroke(2.9)));
                }
                if upper == "NOT_COIL" {
                    painter.line_segment([point(-18.0, 22.0), point(18.0, -22.0)], stroke(2.5));
                }
            }
        }
        _ => {
            let block = Rect::from_min_max(point(-44.0, -25.0), point(44.0, 25.0));
            painter.rect_stroke(
                block,
                CornerRadius::same((7.0 * scale).max(2.0) as u8),
                stroke(2.8),
                egui::StrokeKind::Inside,
            );
            painter.line_segment([point(-48.0, -10.0), point(-44.0, -10.0)], stroke(2.5));
            painter.line_segment([point(-48.0, 10.0), point(-44.0, 10.0)], stroke(2.5));
            painter.line_segment([point(44.0, 0.0), point(48.0, 0.0)], stroke(2.5));
            let len = upper.chars().count().max(2) as f32;
            let font = (21.0 * scale).min(78.0 * scale / (len * 0.62)).max(6.5);
            painter.text(
                point(0.0, 0.0),
                Align2::CENTER_CENTER,
                upper,
                FontId::new(font, egui::FontFamily::Name("heading".into())),
                ink,
            );
        }
    }
}

fn draw_equipment_symbol(
    painter: &egui::Painter,
    id: &str,
    point: impl Fn(f32, f32) -> Pos2,
    stroke: impl Fn(f32) -> Stroke,
    ink: Color32,
    scale: f32,
) {
    let font = |size: f32| {
        FontId::new(
            (size * scale).max(8.0),
            egui::FontFamily::Name("heading".into()),
        )
    };
    let rect = |x0, y0, x1, y1| Rect::from_min_max(point(x0, y0), point(x1, y1));
    match id {
        "botoeira_na" | "botoeira_nf" | "botao_emergencia" | "chave_seletora" => {
            painter.line_segment([point(-46.0, 6.0), point(-18.0, 6.0)], stroke(2.8));
            painter.line_segment([point(18.0, 6.0), point(46.0, 6.0)], stroke(2.8));
            if id == "botao_emergencia" {
                painter.circle_stroke(point(0.0, -2.0), 17.0 * scale, stroke(3.6));
                painter.line_segment([point(0.0, 15.0), point(0.0, 6.0)], stroke(3.2));
                painter.line_segment([point(-10.0, 31.0), point(10.0, 31.0)], stroke(3.2));
            } else if id == "chave_seletora" {
                painter.circle_stroke(point(0.0, -4.0), 14.0 * scale, stroke(3.0));
                painter.line_segment([point(0.0, -4.0), point(17.0, -21.0)], stroke(3.6));
                painter.circle_filled(point(0.0, -4.0), 4.2 * scale, ink);
            } else {
                painter.line_segment([point(-11.0, -15.0), point(-11.0, 27.0)], stroke(3.4));
                painter.line_segment([point(11.0, -15.0), point(11.0, 27.0)], stroke(3.4));
                if id == "botoeira_nf" {
                    painter.line_segment([point(-7.0, 29.0), point(7.0, -17.0)], stroke(2.8));
                }
                painter.line_segment([point(0.0, -15.0), point(0.0, -27.0)], stroke(2.8));
                painter.line_segment([point(-13.0, -27.0), point(13.0, -27.0)], stroke(2.8));
            }
        }
        "sensor_indutivo" => {
            let diamond = vec![
                point(0.0, -26.0),
                point(28.0, 0.0),
                point(0.0, 26.0),
                point(-28.0, 0.0),
                point(0.0, -26.0),
            ];
            painter.add(egui::Shape::line(diamond, stroke(3.0)));
            painter.line_segment([point(-44.0, 0.0), point(-28.0, 0.0)], stroke(2.8));
            painter.line_segment([point(28.0, 0.0), point(44.0, 0.0)], stroke(2.8));
            for radius in [36.0, 44.0] {
                painter.add(egui::Shape::line(
                    (0..=10)
                        .map(|i| {
                            let angle = -0.9 + i as f32 / 10.0 * 1.8;
                            point(-4.0 + angle.cos() * radius, angle.sin() * radius * 0.6)
                        })
                        .collect(),
                    stroke(2.0),
                ));
            }
        }
        "sensor_fotoeletrico" => {
            painter.circle_stroke(point(-34.0, 0.0), 12.0 * scale, stroke(2.8));
            painter.rect_stroke(
                rect(24.0, -14.0, 46.0, 14.0),
                CornerRadius::same((3.0 * scale).max(1.0) as u8),
                stroke(2.8),
                egui::StrokeKind::Inside,
            );
            for offset in [-12.0, 0.0, 12.0] {
                painter.line_segment(
                    [point(-18.0, offset * 0.6), point(20.0, offset * 0.6)],
                    stroke(2.0),
                );
            }
        }
        "fim_de_curso" => {
            painter.line_segment([point(-44.0, 8.0), point(-18.0, 8.0)], stroke(2.8));
            painter.line_segment([point(18.0, 8.0), point(44.0, 8.0)], stroke(2.8));
            painter.line_segment([point(-12.0, -12.0), point(-12.0, 25.0)], stroke(3.2));
            painter.line_segment([point(12.0, -12.0), point(12.0, 25.0)], stroke(3.2));
            painter.line_segment([point(-11.0, -10.0), point(24.0, -22.0)], stroke(2.8));
            painter.circle_stroke(point(27.0, -24.0), 7.0 * scale, stroke(2.8));
        }
        "boia_nivel" => {
            painter.line_segment([point(-30.0, -28.0), point(-30.0, 22.0)], stroke(2.8));
            painter.line_segment([point(-30.0, 18.0), point(10.0, 18.0)], stroke(2.8));
            painter.circle_stroke(point(16.0, 18.0), 14.0 * scale, stroke(3.2));
            for y in [4.0, 28.0] {
                painter.add(egui::Shape::line(
                    (0..=12)
                        .map(|i| point(-6.0 + i as f32 * 3.2, y + (i as f32 * 0.9).sin() * 3.0))
                        .collect(),
                    stroke(2.0),
                ));
            }
        }
        "transmissor_analogico" => {
            painter.circle_stroke(point(0.0, 0.0), 28.0 * scale, stroke(3.0));
            painter.text(
                point(0.0, -2.0),
                Align2::CENTER_CENTER,
                "mA",
                font(17.0),
                ink,
            );
            painter.line_segment([point(-44.0, 0.0), point(-28.0, 0.0)], stroke(2.8));
            painter.line_segment([point(28.0, 0.0), point(44.0, 0.0)], stroke(2.8));
        }
        "encoder" => {
            painter.circle_stroke(point(0.0, 0.0), 24.0 * scale, stroke(3.0));
            painter.circle_filled(point(0.0, 0.0), 5.0 * scale, ink);
            for i in 0..8 {
                let angle = i as f32 / 8.0 * std::f32::consts::TAU;
                painter.line_segment(
                    [
                        point(angle.cos() * 10.0, angle.sin() * 10.0),
                        point(angle.cos() * 21.0, angle.sin() * 21.0),
                    ],
                    stroke(2.2),
                );
            }
            painter.line_segment([point(-44.0, -18.0), point(-30.0, -18.0)], stroke(2.6));
            painter.line_segment([point(-44.0, 18.0), point(-30.0, 18.0)], stroke(2.6));
        }
        "rele_termico" => {
            painter.rect_stroke(
                rect(-38.0, -24.0, 38.0, 24.0),
                CornerRadius::same((5.0 * scale).max(1.0) as u8),
                stroke(2.8),
                egui::StrokeKind::Inside,
            );
            let zigzag: Vec<Pos2> = (0..=6)
                .map(|i| {
                    point(
                        -26.0 + i as f32 * 9.0,
                        if i % 2 == 0 { -10.0 } else { 10.0 },
                    )
                })
                .collect();
            painter.add(egui::Shape::line(zigzag, stroke(2.8)));
            painter.line_segment([point(-44.0, 0.0), point(-38.0, 0.0)], stroke(2.6));
            painter.line_segment([point(38.0, 0.0), point(44.0, 0.0)], stroke(2.6));
        }
        "contator" => {
            painter.rect_stroke(
                rect(20.0, -18.0, 42.0, 18.0),
                CornerRadius::same((4.0 * scale).max(1.0) as u8),
                stroke(2.8),
                egui::StrokeKind::Inside,
            );
            painter.line_segment([point(-44.0, 0.0), point(-28.0, 0.0)], stroke(2.6));
            painter.line_segment([point(-28.0, 0.0), point(-28.0, -18.0)], stroke(2.6));
            painter.line_segment([point(-28.0, -18.0), point(20.0, -18.0)], stroke(2.6));
            painter.line_segment([point(-28.0, -18.0), point(2.0, 20.0)], stroke(2.8));
            painter.line_segment([point(-28.0, 18.0), point(12.0, 18.0)], stroke(2.6));
            painter.line_segment([point(12.0, 12.0), point(12.0, 24.0)], stroke(2.8));
        }
        "motor" => {
            painter.circle_stroke(point(0.0, 0.0), 27.0 * scale, stroke(3.0));
            painter.text(point(0.0, 0.0), Align2::CENTER_CENTER, "M", font(24.0), ink);
            painter.line_segment([point(-46.0, -18.0), point(-22.0, -18.0)], stroke(2.6));
            painter.line_segment([point(-46.0, 0.0), point(-27.0, 0.0)], stroke(2.6));
            painter.line_segment([point(-46.0, 18.0), point(-22.0, 18.0)], stroke(2.6));
            painter.line_segment([point(27.0, 0.0), point(46.0, 0.0)], stroke(2.6));
            painter.text(
                point(36.0, -14.0),
                Align2::CENTER_CENTER,
                "3~",
                font(11.0),
                ink,
            );
        }
        "valvula_solenoide" => {
            let bowtie = vec![
                point(-22.0, -20.0),
                point(-22.0, 20.0),
                point(22.0, -20.0),
                point(22.0, 20.0),
                point(-22.0, -20.0),
            ];
            painter.add(egui::Shape::line(bowtie, stroke(2.8)));
            painter.rect_stroke(
                rect(-44.0, -16.0, -22.0, 16.0),
                CornerRadius::same((3.0 * scale).max(1.0) as u8),
                stroke(2.6),
                egui::StrokeKind::Inside,
            );
            painter.line_segment([point(22.0, 0.0), point(44.0, 0.0)], stroke(2.6));
            painter.line_segment([point(0.0, -26.0), point(0.0, -36.0)], stroke(2.6));
            painter.line_segment([point(-8.0, -36.0), point(8.0, -36.0)], stroke(2.6));
        }
        "cilindro_pneumatico" => {
            painter.rect_stroke(
                rect(-38.0, -19.0, 16.0, 19.0),
                CornerRadius::same((4.0 * scale).max(1.0) as u8),
                stroke(2.8),
                egui::StrokeKind::Inside,
            );
            painter.line_segment([point(-24.0, -19.0), point(-24.0, 19.0)], stroke(2.8));
            painter.line_segment([point(-24.0, 0.0), point(44.0, 0.0)], stroke(2.8));
            painter.line_segment([point(32.0, -8.0), point(44.0, 0.0)], stroke(2.4));
            painter.line_segment([point(32.0, 8.0), point(44.0, 0.0)], stroke(2.4));
            painter.line_segment([point(0.0, 0.0), point(32.0, 0.0)], stroke(2.4));
        }
        "resistencia_aquecimento" => {
            let zigzag: Vec<Pos2> = (0..=7)
                .map(|i| {
                    point(
                        -38.0 + i as f32 * 10.5,
                        if i % 2 == 0 { -15.0 } else { 15.0 },
                    )
                })
                .collect();
            painter.add(egui::Shape::line(zigzag, stroke(3.0)));
            painter.line_segment([point(-46.0, 0.0), point(-38.0, 0.0)], stroke(2.4));
            painter.line_segment([point(36.0, 0.0), point(46.0, 0.0)], stroke(2.4));
            for y in [-25.0, 25.0] {
                painter.line_segment([point(-38.0, y), point(38.0, y)], stroke(1.8));
            }
        }
        "lampada_sinaleira" => {
            painter.circle_stroke(point(0.0, 0.0), 23.0 * scale, stroke(3.0));
            painter.line_segment([point(-16.0, -16.0), point(16.0, 16.0)], stroke(2.8));
            painter.line_segment([point(-16.0, 16.0), point(16.0, -16.0)], stroke(2.8));
            for i in 0..8 {
                let angle = i as f32 / 8.0 * std::f32::consts::TAU;
                painter.line_segment(
                    [
                        point(angle.cos() * 29.0, angle.sin() * 29.0),
                        point(angle.cos() * 38.0, angle.sin() * 38.0),
                    ],
                    stroke(2.2),
                );
            }
        }
        "buzina" => {
            let horn = vec![
                point(-34.0, -12.0),
                point(-14.0, -12.0),
                point(10.0, -30.0),
                point(10.0, 30.0),
                point(-14.0, 12.0),
                point(-34.0, 12.0),
                point(-34.0, -12.0),
            ];
            painter.add(egui::Shape::line(horn, stroke(2.8)));
            painter.line_segment([point(-34.0, -12.0), point(-34.0, 12.0)], stroke(2.6));
            for radius in [34.0, 44.0] {
                painter.add(egui::Shape::line(
                    (0..=10)
                        .map(|i| {
                            let angle = -0.8 + i as f32 / 10.0 * 1.6;
                            point(8.0 + angle.cos() * radius, angle.sin() * radius * 0.65)
                        })
                        .collect(),
                    stroke(2.2),
                ));
            }
        }
        _ => {
            painter.circle_stroke(point(0.0, 0.0), 24.0 * scale, stroke(2.8));
            painter.text(point(0.0, 0.0), Align2::CENTER_CENTER, "?", font(22.0), ink);
        }
    }
}

// ---------------------------------------------------------------------------
// Collection window
// ---------------------------------------------------------------------------

enum CardsAction {
    CloseDetail,
    CloseCollection,
    Open(CardRef),
    OpenRelated(CardRef),
    Experiment(CardRef),
    ShowOnScreen(String),
}

fn collection_window(
    ctx: &egui::Context,
    state: &mut CardsState,
    active_id: Option<&str>,
    dark: bool,
) -> Option<CardsAction> {
    let screen = ctx.content_rect();
    let width = (screen.width() - 44.0).clamp(300.0, 1000.0);
    let height = (screen.height() - 44.0).clamp(260.0, 760.0);
    let pos = pos2(
        screen.center().x - width * 0.5,
        screen.center().y - height * 0.5,
    );
    let mut open = true;
    let mut action = None;
    egui::Window::new("Biblioteca de cartas")
        .id(egui::Id::unique("cards-collection"))
        .open(&mut open)
        .fade_in(false)
        .collapsible(false)
        .resizable(true)
        .default_size(vec2(width, height))
        .default_pos(pos)
        .show(ctx, |ui| {
            // Keep the window at the planned width: the list ScrollArea expands to its available
            // width and would otherwise grow the resizable window to the whole screen.
            ui.set_width((width - 24.0).max(240.0));
            let p = palette(ui);
            let all_instructions = cards::all().map_or(0, |list| list.len());
            let all_equipment = equipment::all().map_or(0, |list| list.len());
            let total = all_instructions + all_equipment + feature_cards().len();
            ui.horizontal_wrapped(|ui| {
                ui.label(label(
                    format!("{all_instructions} instruções · {all_equipment} equipamentos"),
                    15.0,
                    p.ink,
                ));
                ui.label(
                    RichText::new(format!("{total} cartas no catálogo"))
                        .size(12.5)
                        .color(p.sub),
                );
            });
            ui.label(
                RichText::new(
                    "Clique numa carta para ver a apresentação completa, o diagrama de tempo animado e as formas em cada marca.",
                )
                .size(12.5)
                .color(p.sub),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let width = (ui.available_width() - 230.0).clamp(150.0, 520.0);
                edit::initial_field(
                    ui,
                    "collection_search",
                    TextEdit::singleline(&mut state.query)
                        .hint_text("Buscar por nome, mnemônico, categoria…")
                        .desired_width(width),
                );
                ComboBox::from_id_salt("cards-category-filter")
                    .width(220.0)
                    .selected_text(state.filter.title())
                    .show_ui(ui, |ui| {
                        for option in CardFilter::options() {
                            ui.selectable_value(&mut state.filter, option, option.title());
                        }
                    });
                if !state.query.is_empty() && ui.small_button("Limpar busca").clicked() {
                    state.query.clear();
                }
            });
            ui.add_space(4.0);
            let references = matching_cards(&state.query, state.filter);
            ui.horizontal_wrapped(|ui| {
                let shown = references.len();
                ui.label(
                    RichText::new(format!("{shown} de {total} cartas"))
                        .size(12.0)
                        .color(if shown == 0 { p.amber } else { p.sub }),
                );
                if state.filter != CardFilter::All && ui.small_button("Ver todas").clicked() {
                    state.filter = CardFilter::All;
                }
            });
            ui.separator();
            if references.is_empty() {
                Frame::NONE
                    .fill(p.pale)
                    .corner_radius(12)
                    .inner_margin(Margin::symmetric(18, 24))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let message = if state.query.trim().is_empty() {
                            "Nenhuma carta nesta categoria."
                        } else {
                            "Nenhuma carta encontrada para essa busca."
                        };
                        ui.label(label(message, 14.0, p.ink));
                    });
                return;
            }
            let listings: Vec<CardListing> = references
                .iter()
                .filter_map(|reference| listing_for(reference, active_id))
                .collect();
            let scroll_h = (ui.available_height() - 4.0).max(80.0);
            ScrollArea::vertical()
                .id_salt("cards-collection-scroll")
                .max_height(scroll_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let gap = CARD_GAP;
                    let available = ui.available_width();
                    let columns = (((available + gap) / (190.0 + gap)).floor() as usize).clamp(1, 4);
                    let card_w = ((available - gap * (columns.saturating_sub(1) as f32))
                        / columns as f32)
                        .max(140.0);
                    for chunk in listings.chunks(columns) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for listing in chunk {
                                let clicked =
                                    collection_card(ui, listing, card_w, p, dark);
                                if clicked {
                                    action = Some(CardsAction::Open(listing.reference.clone()));
                                }
                            }
                        });
                        ui.add_space(gap);
                    }
                });
        });
    if !open {
        return Some(CardsAction::CloseCollection);
    }
    action
}

fn collection_card(ui: &mut Ui, listing: &CardListing, width: f32, p: Palette, dark: bool) -> bool {
    let accent = category_color(listing.category_key, p, dark);
    let allocated = ui.allocate_ui_with_layout(
        vec2(width, CARD_HEIGHT),
        Layout::top_down(Align::Min),
        |ui| {
            ui.set_width(width);
            let hovered = ui.rect_contains_pointer(ui.max_rect());
            let card = Frame::NONE
                .fill(if hovered { p.rung_selected } else { p.surface })
                .stroke(Stroke::new(
                    if hovered { 1.8 } else { 1.0 },
                    if hovered { p.blue } else { p.line },
                ))
                .corner_radius(12)
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width((width - 20.0).max(80.0));
                    ui.set_min_height(CARD_HEIGHT - 20.0);
                    ui.horizontal(|ui| {
                        let (symbol_rect, _) =
                            ui.allocate_exact_size(vec2(56.0, 44.0), Sense::hover());
                        let painter = ui.painter_at(symbol_rect);
                        painter.rect_filled(symbol_rect, CornerRadius::same(9), accent);
                        paint_symbol(
                            &painter,
                            symbol_rect.shrink(5.0),
                            &listing.symbol,
                            accent_ink(dark),
                        );
                        ui.vertical(|ui| {
                            ui.set_width(ui.available_width().max(40.0));
                            ui.add(
                                egui::Label::new(
                                    RichText::new(listing.category.to_uppercase())
                                        .font(bold(9.5))
                                        .color(accent),
                                )
                                .truncate(),
                            );
                            if !listing.badge.is_empty() {
                                ui.label(
                                    RichText::new(truncate_chars(&listing.badge, 20))
                                        .monospace()
                                        .size(11.0)
                                        .color(p.sub),
                                );
                            }
                        });
                    });
                    ui.add_space(5.0);
                    ui.add(
                        egui::Label::new(label(truncate_chars(&listing.name, 44), 13.5, p.ink))
                            .wrap(),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(truncate_chars(&listing.summary, 86))
                                .size(11.5)
                                .color(p.sub),
                        )
                        .wrap(),
                    );
                });
            card.response
        },
    );
    let response = allocated
        .inner
        .interact(Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    response.clicked()
}

// ---------------------------------------------------------------------------
// Detail window
// ---------------------------------------------------------------------------

fn detail_window(
    ctx: &egui::Context,
    state: &mut CardsState,
    active_id: Option<&str>,
    dark: bool,
    now: f64,
) -> Option<CardsAction> {
    let detail = state.detail.as_mut()?;
    let card_ref = detail.card.clone();
    let Some(sheet) = sheet_for(&card_ref, active_id) else {
        return Some(CardsAction::CloseDetail);
    };
    let screen = ctx.content_rect();
    let width = (screen.width() - 36.0).clamp(320.0, 1040.0);
    let height = (screen.height() - 36.0).clamp(260.0, 780.0);
    let pos = pos2(
        screen.center().x - width * 0.5,
        screen.center().y - height * 0.5,
    );
    let mut open = true;
    let mut action = None;
    egui::Window::new(sheet.kind.label())
        .id(egui::Id::unique("cards-detail"))
        .open(&mut open)
        .fade_in(false)
        .collapsible(false)
        .resizable(true)
        .default_size(vec2(width, height))
        .default_pos(pos)
        .show(ctx, |ui| {
            ui.set_width((width - 24.0).max(240.0));
            action = detail_ui(ui, detail, &sheet, dark, now, height);
        });
    if !open {
        return Some(CardsAction::CloseDetail);
    }
    action
}

fn detail_ui(
    ui: &mut Ui,
    detail: &mut CardDetail,
    sheet: &Sheet,
    dark: bool,
    now: f64,
    window_h: f32,
) -> Option<CardsAction> {
    let p = palette(ui);
    let accent = category_color(sheet.category_key, p, dark);
    let mut action = None;
    ui.horizontal_wrapped(|ui| {
        Frame::NONE
            .fill(accent)
            .corner_radius(6)
            .inner_margin(Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.label(label(&sheet.category, 11.0, accent_ink(dark)));
            });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if detail.from_collection && ui.button("← Coleção").clicked() {
                action = Some(CardsAction::CloseDetail);
            }
        });
    });
    ui.add_space(4.0);
    let total_w = ui.available_width();
    let body_h = (window_h - 112.0).max(120.0);
    let wide = total_w >= 720.0;
    let feature_id = match &sheet.symbol {
        SymbolArt::Feature(id) => Some(id.as_str()),
        _ => None,
    };
    let experiment_enabled = sheet.example.is_some();
    if wide {
        let left_w = 242.0;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                vec2(left_w, body_h),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(left_w);
                    let art_h = (body_h - 48.0).clamp(110.0, 400.0);
                    card_art(ui, sheet, left_w, art_h, dark);
                    ui.add_space(8.0);
                    if let Some(id) = feature_id {
                        let show = ui.add(
                            egui::Button::new(label("Mostrar na tela", 13.5, accent_ink(dark)))
                                .fill(accent)
                                .stroke(Stroke::NONE)
                                .min_size(vec2(left_w, 34.0)),
                        );
                        if show
                            .on_hover_text(
                                "Fecha a ficha e destaca o botão ou menu correspondente por dois segundos.",
                            )
                            .clicked()
                        {
                            action = Some(CardsAction::ShowOnScreen(id.to_owned()));
                        }
                    } else if experiment_enabled {
                        let experiment = ui.add(
                            egui::Button::new(label("Experimentar", 13.5, accent_ink(dark)))
                                .fill(accent)
                                .stroke(Stroke::NONE)
                                .min_size(vec2(left_w, 34.0)),
                        );
                        if experiment
                            .on_hover_text(
                                "Abre este exemplo num projeto novo e editável, com o perfil ativo quando disponível.",
                            )
                            .clicked()
                        {
                            action = Some(CardsAction::Experiment(detail.card.clone()));
                        }
                    }
                    if let Some(notice) = &detail.notice {
                        ui.label(RichText::new(notice).size(11.5).color(p.red));
                    }
                },
            );
            ui.add_space(8.0);
            let right_w = (total_w - left_w - 8.0).max(220.0);
            ui.allocate_ui_with_layout(
                vec2(right_w, body_h),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(right_w);
                    ScrollArea::vertical()
                        .id_salt("card-detail-scroll")
                        .max_height(body_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width((right_w - 10.0).max(180.0));
                            detail_content(ui, detail, sheet, now, &mut action);
                        });
                },
            );
        });
    } else {
        ScrollArea::vertical()
            .id_salt("card-detail-scroll")
            .max_height(body_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let art_h = 200.0;
                card_art(ui, sheet, total_w, art_h, dark);
                ui.add_space(8.0);
                if let Some(id) = feature_id {
                    let show = ui.add(
                        egui::Button::new(label("Mostrar na tela", 13.5, accent_ink(dark)))
                            .fill(accent)
                            .stroke(Stroke::NONE)
                            .min_size(vec2(total_w, 34.0)),
                    );
                    if show
                        .on_hover_text(
                            "Fecha a ficha e destaca o botão ou menu correspondente por dois segundos.",
                        )
                        .clicked()
                    {
                        action = Some(CardsAction::ShowOnScreen(id.to_owned()));
                    }
                } else if experiment_enabled {
                    let experiment = ui.add(
                        egui::Button::new(label("Experimentar", 13.5, accent_ink(dark)))
                            .fill(accent)
                            .stroke(Stroke::NONE)
                            .min_size(vec2(total_w, 34.0)),
                    );
                    if experiment
                        .on_hover_text(
                            "Abre este exemplo num projeto novo e editável, com o perfil ativo quando disponível.",
                        )
                        .clicked()
                    {
                        action = Some(CardsAction::Experiment(detail.card.clone()));
                    }
                }
                if let Some(notice) = &detail.notice {
                    ui.label(RichText::new(notice).size(11.5).color(p.red));
                }
                ui.add_space(6.0);
                detail_content(ui, detail, sheet, now, &mut action);
            });
    }
    action
}

fn card_art(ui: &mut Ui, sheet: &Sheet, width: f32, height: f32, dark: bool) {
    let p = palette(ui);
    let accent = category_color(sheet.category_key, p, dark);
    let ink = accent_ink(dark);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    Frame::NONE
        .fill(accent)
        .corner_radius(16)
        .inner_margin(Margin::same(14))
        .show(&mut child, |ui| {
            ui.set_width((width - 28.0).max(80.0));
            ui.set_min_height((height - 28.0).max(80.0));
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(sheet.kind.article().to_uppercase())
                        .font(bold(9.5))
                        .color(ink),
                );
            });
            let symbol_h = (height - 132.0).clamp(70.0, 220.0);
            let (symbol_rect, _) =
                ui.allocate_exact_size(vec2((width - 28.0).max(80.0), symbol_h), Sense::hover());
            let painter = ui.painter_at(symbol_rect);
            paint_symbol(&painter, symbol_rect, &sheet.symbol, ink);
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(&sheet.name).font(bold(16.5)).color(ink)).wrap());
            ui.add_space(4.0);
            let badge = if sheet.mnemonic.is_empty() {
                sheet.kind.article().to_string()
            } else {
                sheet.mnemonic.clone()
            };
            Frame::NONE
                .fill(ink.gamma_multiply(0.16))
                .stroke(Stroke::new(1.0, ink.gamma_multiply(0.45)))
                .corner_radius(6)
                .inner_margin(Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(truncate_chars(&badge, 28))
                            .font(bold(12.0))
                            .color(ink),
                    );
                });
        });
}

fn detail_content(
    ui: &mut Ui,
    detail: &mut CardDetail,
    sheet: &Sheet,
    now: f64,
    action: &mut Option<CardsAction>,
) {
    let p = palette(ui);
    ui.label(label(&sheet.name, 21.0, p.ink));
    ui.add_space(2.0);
    ui.label(RichText::new(&sheet.summary).size(15.0).color(p.ink));
    ui.add_space(6.0);
    if !sheet.brands.is_empty() {
        ui.horizontal(|ui| {
            if tab(ui, detail.tab == DetailTab::Sheet, "A carta") {
                detail.tab = DetailTab::Sheet;
            }
            if tab(ui, detail.tab == DetailTab::Brands, "Em cada marca") {
                detail.tab = DetailTab::Brands;
            }
        });
    }
    if detail.tab == DetailTab::Brands && !sheet.brands.is_empty() {
        brands_tab(ui, sheet, p);
        return;
    }
    ui.add_space(2.0);
    ui.add(egui::Label::new(RichText::new(&sheet.description).size(13.5).color(p.ink)).wrap());

    if let Some(symbol) = &sheet.symbol_note {
        section_heading(ui, "Símbolo", p);
        info_block(ui, symbol, p);
    }
    if let Some(industry) = &sheet.industry {
        section_heading(ui, "Na indústria", p);
        info_block(ui, industry, p);
    }
    let (inputs_title, outputs_title, parameters_title) = if sheet.kind == CardKind::Feature {
        ("Como usar", "O que acontece", "Atalho e onde fica")
    } else {
        ("Entradas", "Saídas", "Parâmetros")
    };
    if !sheet.inputs.is_empty() {
        section_heading(ui, inputs_title, p);
        field_list(ui, &sheet.inputs, p);
    }
    if !sheet.outputs.is_empty() {
        section_heading(ui, outputs_title, p);
        field_list(ui, &sheet.outputs, p);
    }
    if !sheet.parameters.is_empty() {
        section_heading(ui, parameters_title, p);
        field_list(ui, &sheet.parameters, p);
    }
    if !sheet.connection.is_empty() {
        section_heading(ui, "Como liga no CLP", p);
        field_list(ui, &sheet.connection, p);
    }
    if let Some(example) = &sheet.example {
        section_heading(ui, "Exemplo", p);
        Frame::NONE
            .fill(p.pale)
            .stroke(Stroke::new(1.0, p.line))
            .corner_radius(8)
            .inner_margin(Margin::same(9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    egui::Label::new(
                        RichText::new(&example.program)
                            .monospace()
                            .size(13.0)
                            .color(p.ink),
                    )
                    .wrap(),
                );
                if !example.tags.is_empty() {
                    let tags = example
                        .tags
                        .iter()
                        .map(|(name, address)| format!("{name} = {address}"))
                        .collect::<Vec<_>>()
                        .join("  ·  ");
                    ui.add(
                        egui::Label::new(RichText::new(tags).monospace().size(11.5).color(p.sub))
                            .wrap(),
                    );
                }
                if !example.initials.is_empty() {
                    let initials = example
                        .initials
                        .iter()
                        .map(|(name, value)| format!("{name} = {value}"))
                        .collect::<Vec<_>>()
                        .join("  ·  ");
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("Valores iniciais: {initials}"))
                                .monospace()
                                .size(11.5)
                                .color(p.sub),
                        )
                        .wrap(),
                    );
                }
            });
    }
    if !sheet.timing.is_empty() {
        section_heading(ui, "Diagrama de tempo", p);
        ui.horizontal_wrapped(|ui| {
            let elapsed = detail.elapsed(now);
            let frame = timing_frame(&sheet.timing, elapsed);
            ui.label(
                RichText::new(format!(
                    "{} ms · passo {}/{}",
                    frame.time_ms.round() as u64,
                    frame.step + 1,
                    sheet.timing.len()
                ))
                .monospace()
                .size(11.5)
                .color(p.sub),
            );
            let pause_label = if detail.is_paused() {
                "Retomar"
            } else {
                "Pausar"
            };
            if ui.small_button(pause_label).clicked() {
                detail.toggle_pause(now);
            }
            if ui.small_button("Reiniciar").clicked() {
                detail.reset_animation(now);
            }
        });
        ui.add_space(2.0);
        timing_diagram(ui, &sheet.timing, &sheet.lanes, detail.elapsed(now), p);
        if !detail.is_paused() {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
    }
    if !sheet.errors.is_empty() {
        section_heading(ui, "Erros comuns", p);
        for error in &sheet.errors {
            Frame::NONE
                .fill(p.pale)
                .corner_radius(6)
                .inner_margin(Margin::symmetric(8, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(label("!", 12.0, p.amber));
                        ui.add(
                            egui::Label::new(RichText::new(error).size(12.5).color(p.ink)).wrap(),
                        );
                    });
                });
            ui.add_space(4.0);
        }
    }
    if !sheet.related_equipment.is_empty() {
        section_heading(ui, "Equipamentos relacionados", p);
        ui.horizontal_wrapped(|ui| {
            for (id, name) in &sheet.related_equipment {
                if ui
                    .small_button(truncate_chars(name, 38))
                    .on_hover_text("Abrir a carta deste equipamento")
                    .clicked()
                {
                    *action = Some(CardsAction::OpenRelated(CardRef::Equipment(id.clone())));
                }
            }
        });
    }
    if !sheet.related_instructions.is_empty() {
        section_heading(ui, "Instruções relacionadas", p);
        ui.horizontal_wrapped(|ui| {
            for (instruction, name) in &sheet.related_instructions {
                if ui
                    .small_button(format!("{} · {}", instruction, truncate_chars(name, 30)))
                    .on_hover_text("Abrir a carta desta instrução")
                    .clicked()
                {
                    *action = Some(CardsAction::OpenRelated(CardRef::Instruction(
                        instruction.clone(),
                    )));
                }
            }
        });
    }
    if !sheet.plants.is_empty() {
        section_heading(ui, "Plantas onde aparece", p);
        ui.horizontal_wrapped(|ui| {
            for plant in &sheet.plants {
                Frame::NONE
                    .fill(p.pale)
                    .corner_radius(6)
                    .inner_margin(Margin::symmetric(7, 3))
                    .show(ui, |ui| {
                        ui.label(RichText::new(plant).size(11.5).color(p.sub));
                    });
            }
        });
    }
    if !sheet.brands.is_empty() && detail.tab != DetailTab::Brands {
        ui.add_space(8.0);
        if ui.small_button("Ver em cada marca →").clicked() {
            detail.tab = DetailTab::Brands;
        }
    }
}

fn section_heading(ui: &mut Ui, title: &str, p: Palette) {
    ui.add_space(10.0);
    ui.label(label(title, 13.5, p.blue));
    ui.add_space(1.0);
}

fn info_block(ui: &mut Ui, text: &str, p: Palette) {
    Frame::NONE
        .fill(p.pale)
        .corner_radius(8)
        .inner_margin(Margin::symmetric(9, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(text).size(12.5).color(p.ink)).wrap());
        });
}

fn field_list(ui: &mut Ui, fields: &[CardField], p: Palette) {
    for field in fields {
        Frame::NONE
            .fill(p.pale)
            .corner_radius(8)
            .inner_margin(Margin::symmetric(9, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(label(&field.name, 12.5, p.ink));
                    ui.label(
                        RichText::new(&field.kind)
                            .monospace()
                            .size(11.0)
                            .color(p.blue),
                    );
                });
                ui.add(
                    egui::Label::new(RichText::new(&field.description).size(12.5).color(p.sub))
                        .wrap(),
                );
            });
        ui.add_space(4.0);
    }
}

fn brands_tab(ui: &mut Ui, sheet: &Sheet, p: Palette) {
    let dark = ui.visuals().dark_mode;
    ui.add_space(2.0);
    ui.label(
        RichText::new(
            "Como a instrução aparece em cada perfil do clpsim. O perfil ativo do projeto fica destacado; não usamos logotipos nem artes de fabricantes.",
        )
        .size(12.5)
        .color(p.sub),
    );
    ui.add_space(6.0);
    for brand in &sheet.brands {
        let active = brand.active;
        Frame::NONE
            .fill(if active { p.rung_selected } else { p.pale })
            .stroke(Stroke::new(
                if active { 2.0 } else { 1.0 },
                if active { p.blue } else { p.line },
            ))
            .corner_radius(9)
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(label(&brand.title, 14.0, p.ink));
                    if active {
                        Frame::NONE
                            .fill(p.blue)
                            .corner_radius(5)
                            .inner_margin(Margin::symmetric(6, 2))
                            .show(ui, |ui| {
                                ui.label(label("Perfil ativo", 10.5, accent_ink(dark)));
                            });
                    }
                    ui.label(
                        RichText::new(&brand.name)
                            .monospace()
                            .size(13.0)
                            .color(if brand.available { p.blue } else { p.sub }),
                    );
                });
                ui.add_space(3.0);
                if brand.available {
                    Frame::NONE
                        .fill(p.surface)
                        .stroke(Stroke::new(1.0, p.line))
                        .corner_radius(6)
                        .inner_margin(Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&brand.form)
                                        .monospace()
                                        .size(13.0)
                                        .color(p.ink),
                                )
                                .wrap(),
                            );
                        });
                } else {
                    ui.label(
                        RichText::new("Não disponível neste perfil.")
                            .size(12.0)
                            .color(p.amber),
                    );
                }
            });
        ui.add_space(6.0);
    }
}

// ---------------------------------------------------------------------------
// Feature card mapping: every toolbar button and menu command resolves here
// ---------------------------------------------------------------------------

/// Card of each exact toolbar button (buttons that share a topic still get their own card).
pub(super) fn feature_for_tool(tool: menubar::Tool) -> &'static str {
    use menubar::Tool;
    match tool {
        Tool::New => "novo_projeto",
        Tool::Open => "abrir_projeto",
        Tool::Save => "salvar_projeto",
        Tool::Undo => "desfazer",
        Tool::Redo => "refazer",
        Tool::Run => "executar",
        Tool::Stop => "parar",
        Tool::Program => "modo_program",
        Tool::Pause => "pausar",
        Tool::Resume => "retomar",
        Tool::Step => "passo_scan",
        Tool::Breakpoint => "ponto_parada",
        Tool::Phases => "fases_scan",
        Tool::Speed => "velocidade",
        Tool::Clock => "tempo_virtual",
        Tool::Theme => "tema",
        Tool::PlantZoom => "planta_ampliada",
    }
}

/// Card for a generic help topic (the hook used by F1 and feature help links).
#[allow(dead_code)]
pub(super) fn feature_for_topic(topic: &str) -> Option<&'static str> {
    menubar::Tool::from_topic(topic).map(feature_for_tool)
}

#[allow(dead_code)]
pub(super) fn feature_for_pane(pane: Pane) -> Option<&'static str> {
    match pane {
        Pane::Plant => Some("painel_planta"),
        Pane::Io => Some("painel_es"),
        Pane::Faults => Some("painel_falhas"),
        Pane::Tags => Some("painel_tags"),
        Pane::Properties => Some("painel_propriedades"),
        Pane::Xref => Some("painel_referencia_cruzada"),
        Pane::Trend => Some("painel_tendencias"),
        Pane::Bits => Some("painel_bits"),
        Pane::Watch | Pane::Forces => Some("painel_observacao_forca"),
        Pane::Events => Some("painel_eventos"),
        Pane::Alarms => Some("painel_alarmes"),
        Pane::Exercise => Some("painel_exercicio"),
        Pane::Electrical => Some("painel_visao_eletrica"),
        Pane::Terminals => Some("painel_bornes"),
        Pane::Pous => Some("painel_pous"),
        Pane::Diagnostics => Some("diagnosticos"),
        Pane::CpuDiagnostics => Some("painel_cpu_diagnostico"),
        Pane::CallStack => Some("painel_pilha_chamadas"),
        Pane::Instructions => Some("painel_instrucoes"),
        Pane::Editor => None,
    }
}

#[allow(dead_code)]
fn feature_for_edit(cmd: palette::EditCmd) -> &'static str {
    use palette::EditCmd;
    match cmd {
        EditCmd::Insert => "inserir_elemento",
        EditCmd::EditElement => "editar_elemento",
        EditCmd::Properties => "propriedades_elemento",
        EditCmd::RemoveElement => "remover_elemento",
        EditCmd::MoveLeft => "mover_esquerda",
        EditCmd::MoveRight => "mover_direita",
        EditCmd::SelectJunction => "selecionar_juncao",
        EditCmd::BranchUp => "subir_ramo",
        EditCmd::BranchDown => "descer_ramo",
        EditCmd::RemoveBranch => "remover_ramo",
        EditCmd::EditComment => "editar_comentario",
        EditCmd::RungUp => "subir_rede",
        EditCmd::RungDown => "descer_rede",
        EditCmd::RemoveRung => "remover_rede",
        EditCmd::CopyElement
        | EditCmd::PasteElement
        | EditCmd::CopyBranch
        | EditCmd::PasteBranch
        | EditCmd::CopyRung
        | EditCmd::CutRung
        | EditCmd::PasteRung
        | EditCmd::DuplicateRung => "copiar_colar",
    }
}

/// Card of a menu or palette command. Instruction insertion (`InsertOp`) is documented by
/// the instruction cards themselves and has no separate feature card here.
#[allow(dead_code)]
pub(super) fn feature_for_command(action: &palette::CommandAction) -> Option<&'static str> {
    use palette::CommandAction as C;
    match action {
        C::Run => Some("executar"),
        C::Pause => Some("pausar"),
        C::Step => Some("passo_scan"),
        C::StepInto => Some("passo_entrar"),
        C::StepOver => Some("passo_pular"),
        C::StepOut => Some("passo_sair"),
        C::Stop => Some("parar"),
        C::WarmRestart => Some("partida_quente"),
        C::ColdRestart => Some("partida_fria"),
        C::PlayScenario => Some("reproduzir_cenario"),
        C::ToggleExercise => Some("modo_exercicio"),
        C::VerifyExercise => Some("verificar_solucao"),
        C::OpenTrail => Some("trilha_aulas"),
        C::OpenLessonScreen => Some("tela_aulas"),
        C::OpenLearn(tutorial::TrailTab::Lessons) => Some("trilha_aulas"),
        C::OpenLearn(tutorial::TrailTab::Tours) => Some("tours_guiados"),
        C::OpenLearn(tutorial::TrailTab::MiniLessons) => Some("mini_aulas"),
        C::StartTour(_) => Some("tours_guiados"),
        C::StartCurrentMiniLesson => Some("mini_aula_planta"),
        C::OpenFaultHunt => Some("caca_falhas"),
        C::OpenScenarioEditor => Some("painel_exercicio"),
        C::ToggleOnline => Some("modo_online_offline"),
        C::OpenOnline => Some("comparar_online"),
        C::OpenRecipes => Some("receitas_parametros"),
        C::OpenHardware => Some("hardware_rack"),
        C::InsertOp(_) => None,
        C::Branch => Some("ramo_paralelo"),
        C::AddRung => Some("nova_rede"),
        C::Undo => Some("desfazer"),
        C::Redo => Some("refazer"),
        C::Page(Page::Ladder) => Some("editor_ladder"),
        C::Page(Page::Text) => Some("editor_texto"),
        C::Page(Page::St) => Some("editor_texto_estruturado"),
        C::Panel(pane) => feature_for_pane(*pane),
        C::RestoreLayout => Some("restaurar_layout"),
        C::TogglePlant => Some("painel_planta"),
        C::ToggleTheme => Some("tema"),
        C::NewProject => Some("novo_projeto"),
        C::Open => Some("abrir_projeto"),
        C::Save(false) => Some("salvar_projeto"),
        C::Save(true) => Some("salvar_como"),
        C::Shortcuts => Some("atalhos_instrucoes"),
        C::OpenCards => Some("colecao_cartas"),
        C::Lesson(_) => Some("abrir_aula"),
        C::Profile(_) => Some("trocar_perfil"),
        C::Program => Some("modo_program"),
        C::PauseResume => Some("pausar"),
        C::SetSpeed(_) => Some("velocidade"),
        C::ToggleBreakpoint => Some("ponto_parada"),
        C::TogglePhases => Some("fases_scan"),
        C::AdvancePhase => Some("avancar_fase"),
        C::AutoPhases => Some("auto_fases"),
        C::BackToPresent => Some("voltar_presente"),
        C::ReleaseForces => Some("liberar_forcas"),
        C::ClearFaults => Some("retirar_falhas"),
        C::Diagnostics => Some("diagnosticos"),
        C::PlantZoom => Some("planta_ampliada"),
        C::Challenges => Some("desafios"),
        C::Search => Some("buscar"),
        C::ToggleMinimap => Some("minimapa"),
        C::ZoomIn => Some("zoom_ampliar"),
        C::ZoomOut => Some("zoom_reduzir"),
        C::ZoomReset => Some("zoom_100"),
        C::SetTheme(_) => Some("tema"),
        C::SetExperience(_) => Some("modo_interface"),
        C::Validate => Some("validar_compilar"),
        C::Wiring => Some("fiacao_planta"),
        C::NewTag => feature_for_pane(Pane::Tags),
        C::RenameTag => Some("renomear_tag"),
        C::Tutorial => Some("tutorial_interativo"),
        C::ImportLadder => Some("importar_ld"),
        C::ExportLadder => Some("exportar_ld"),
        C::ExportXml => Some("exportar_xml"),
        C::LoadProfile => Some("carregar_perfil_toml"),
        C::ExportTrace => Some("exportar_trace"),
        #[cfg(not(target_arch = "wasm32"))]
        C::ShareGif => Some("exportar_gif"),
        C::Edit(cmd) => Some(feature_for_edit(*cmd)),
    }
}

// ---------------------------------------------------------------------------
// Workbench integration
// ---------------------------------------------------------------------------

impl Workbench {
    pub(super) fn open_cards_library(&mut self) {
        self.cards.collection_open = true;
    }

    pub(super) fn open_instruction_card(&mut self, op: &str, now: f64) -> bool {
        let canonical = clp_ladder::canonical_op(&self.editor.project.profile, op);
        match cards::find(&canonical) {
            Ok(Some(_)) => {
                self.cards.open_detail(CardRef::Instruction(canonical), now);
                true
            }
            Ok(None) => {
                self.log(format!("Sem carta para a instrução {canonical}"), true);
                false
            }
            Err(error) => {
                self.log(error.to_string(), true);
                false
            }
        }
    }

    pub(super) fn open_equipment_card(&mut self, id: &str, now: f64) -> bool {
        match equipment::find(id) {
            Ok(Some(_)) => {
                self.cards
                    .open_detail(CardRef::Equipment(id.to_owned()), now);
                true
            }
            Ok(None) => {
                self.log(format!("Sem carta para o equipamento {id}"), true);
                false
            }
            Err(error) => {
                self.log(error.to_string(), true);
                false
            }
        }
    }

    pub(super) fn open_equipment_at_plant(&mut self, plant: &str, port: &str, now: f64) -> bool {
        let Some(id) = equipment_id_for_plant_port(plant, port) else {
            return false;
        };
        self.open_equipment_card(id, now)
    }

    pub(super) fn open_feature_card(&mut self, id: &str, now: f64) -> bool {
        match features::find(id) {
            Ok(Some(card)) => {
                self.cards
                    .open_detail(CardRef::Feature(card.id.clone()), now);
                true
            }
            Ok(None) => {
                self.log(format!("Sem carta para o recurso {id}"), true);
                false
            }
            Err(error) => {
                self.log(error.to_string(), true);
                false
            }
        }
    }

    pub(super) fn cards_view_ui(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.feature_spotlight_ui(ctx, now);
        if self.cards.detail.is_none() && !self.cards.collection_open {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.cards.detail.take().is_none() {
                self.cards.collection_open = false;
            }
            return;
        }
        let active_id = active_profile_id(&self.editor.project.profile);
        let dark = ctx.theme() == egui::Theme::Dark;
        let action = if self.cards.detail.is_some() {
            detail_window(ctx, &mut self.cards, active_id, dark, now)
        } else if self.cards.collection_open {
            collection_window(ctx, &mut self.cards, active_id, dark)
        } else {
            return;
        };
        if let Some(action) = action {
            self.apply_cards_action(action, now);
        }
    }

    fn apply_cards_action(&mut self, action: CardsAction, now: f64) {
        match action {
            CardsAction::CloseDetail => self.cards.close_detail(),
            CardsAction::CloseCollection => self.cards.collection_open = false,
            CardsAction::Open(card) | CardsAction::OpenRelated(card) => {
                self.cards.open_detail(card, now);
            }
            CardsAction::Experiment(card) => self.experiment_card(&card),
            CardsAction::ShowOnScreen(id) => {
                self.cards.detail = None;
                self.cards.collection_open = false;
                self.cards.spotlight = Some(Spotlight {
                    id,
                    started_at: now,
                });
            }
        }
    }

    /// Draws the 2-second ring and callout over the real toolbar button or top menu.
    fn feature_spotlight_ui(&mut self, ctx: &egui::Context, now: f64) {
        let Some(spot) = self.cards.spotlight.clone() else {
            return;
        };
        if now - spot.started_at >= 2.0 {
            self.cards.spotlight = None;
            return;
        }
        let Some(visual) = feature_visual(&spot.id) else {
            self.cards.spotlight = None;
            return;
        };
        ctx.request_repaint_after(Duration::from_millis(16));
        let target = self.feature_rects.get(&spot.id).copied().or_else(|| {
            let menu = match visual {
                FeatureVisual::Menu { menu, .. } => *menu,
                FeatureVisual::Tool { .. } => return None,
            };
            self.feature_rects.get(menu).copied()
        });
        let Some(target) = target else {
            return;
        };
        let dark = ctx.theme() == egui::Theme::Dark;
        let p = palette_ctx(ctx);
        let accent = category_color(CategoryKey::Feature, p, dark);
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("feature-spotlight"),
        ));
        let ring = target.expand(5.0);
        painter.rect_stroke(
            ring.expand(3.0),
            CornerRadius::same(10),
            Stroke::new(5.0, accent.gamma_multiply(0.25)),
            egui::StrokeKind::Outside,
        );
        painter.rect_stroke(
            ring,
            CornerRadius::same(8),
            Stroke::new(2.6, accent),
            egui::StrokeKind::Outside,
        );
        let label = match visual {
            FeatureVisual::Tool {
                label,
                name,
                shortcut,
                ..
            } => {
                if shortcut.is_empty() {
                    format!("{name} ({label})")
                } else {
                    format!("{label} · {name} · {shortcut}")
                }
            }
            FeatureVisual::Menu {
                menu,
                title,
                shortcut,
            } => {
                if shortcut.is_empty() {
                    format!("Menu {menu} · {title}")
                } else {
                    format!("Menu {menu} · {title} · {shortcut}")
                }
            }
        };
        let galley = painter.layout_no_wrap(label, FontId::proportional(12.5), p.ink);
        let pad = vec2(10.0, 6.0);
        let size = galley.size() + pad * 2.0;
        let screen = ctx.content_rect();
        let x = (target.center().x - size.x * 0.5).clamp(
            screen.left() + 8.0,
            (screen.right() - size.x - 8.0).max(screen.left() + 8.0),
        );
        let y = if target.bottom() + 14.0 + size.y <= screen.bottom() {
            target.bottom() + 12.0
        } else {
            (target.top() - size.y - 12.0).max(screen.top() + 8.0)
        };
        let box_rect = Rect::from_min_size(pos2(x, y), size);
        painter.rect_filled(box_rect, CornerRadius::same(8), p.surface);
        painter.rect_stroke(
            box_rect,
            CornerRadius::same(8),
            Stroke::new(1.6, accent),
            egui::StrokeKind::Inside,
        );
        painter.galley(box_rect.min + pad, galley, p.ink);
    }

    fn experiment_card(&mut self, card: &CardRef) {
        let result = match card {
            CardRef::Instruction(instruction) => match cards::find(instruction) {
                Ok(Some(found)) => {
                    let target = active_profile_id(&self.editor.project.profile).unwrap_or("iec");
                    match found.example_project_for(target) {
                        Ok(project) => Ok(project),
                        Err(primary) if target != "iec" => {
                            found.example_project_for("iec").map_err(|_| primary)
                        }
                        Err(error) => Err(error),
                    }
                }
                Ok(None) => Err(clp_scenario::Error::Invalid(format!(
                    "Sem carta para a instrução {instruction}"
                ))),
                Err(error) => Err(error),
            },
            CardRef::Equipment(id) => match equipment::find(id) {
                Ok(Some(found)) => {
                    let target = active_profile_id(&self.editor.project.profile).unwrap_or("iec");
                    experiment_equipment_example(found, target)
                }
                Ok(None) => Err(clp_scenario::Error::Invalid(format!(
                    "Sem carta para o equipamento {id}"
                ))),
                Err(error) => Err(error),
            },
            CardRef::Feature(id) => feature_cards()
                .iter()
                .find(|feature| feature.id == *id)
                .ok_or_else(|| clp_scenario::Error::Invalid(format!("Sem carta de recurso {id}")))
                .and_then(|feature| {
                    feature.example.as_ref().map_or_else(
                        || {
                            Err(clp_scenario::Error::Invalid(format!(
                                "A carta de recurso {id} ainda não tem exemplo."
                            )))
                        },
                        |example| project_from_example(&feature.name, example),
                    )
                }),
        };
        match result {
            Ok(project) => {
                self.cards.detail = None;
                self.cards.collection_open = false;
                self.request_open(project, None);
            }
            Err(error) => {
                if let Some(detail) = self.cards.detail.as_mut() {
                    detail.notice = Some(error.to_string());
                }
                self.log(error.to_string(), true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collection_filters_and_searches_instructions_and_equipment() {
        let total_features = features::all().map_or(0, |list| list.len());
        assert!(total_features >= 17, "expected feature cards for ALL_TOOLS");
        let all = matching_cards("", CardFilter::All);
        assert_eq!(all.len(), 66 + 18 + total_features);
        let feature_cards = matching_cards("", CardFilter::Features);
        assert_eq!(feature_cards.len(), total_features);
        let feature_search = matching_cards("passo scan", CardFilter::All);
        assert!(
            feature_search
                .iter()
                .any(|card| card == &CardRef::Feature("passo_scan".into()))
        );
        let timers = matching_cards("", CardFilter::Instruction(CardCategory::Timer));
        assert_eq!(timers.len(), 5);
        assert!(timers.iter().all(
            |card| matches!(card, CardRef::Instruction(op) if op == "TON"
                || op == "TOF" || op == "TP" || op == "RTO" || op == "TONR")
        ));
        let sensors = matching_cards("", CardFilter::Equipment(EquipmentCategory::Sensor));
        assert_eq!(sensors.len(), 6);
        let ton = matching_cards("ton", CardFilter::All);
        assert!(
            ton.iter()
                .any(|card| card == &CardRef::Instruction("TON".into()))
        );
        let xic = matching_cards("xic", CardFilter::All);
        assert!(
            xic.iter()
                .any(|card| card == &CardRef::Instruction("NO".into()))
        );
        let botao = matching_cards("botao", CardFilter::Equipment(EquipmentCategory::Comando));
        assert!(
            botao
                .iter()
                .any(|card| card == &CardRef::Equipment("botoeira_na".into()))
        );
        let none = matching_cards("zzzz-nao-existe", CardFilter::All);
        assert!(none.is_empty());
    }

    #[test]
    fn timing_frame_loops_through_steps_and_holds_at_the_end() {
        let steps = cards::find("TON")
            .ok()
            .flatten()
            .map(|card| card.timing.clone())
            .unwrap_or_default();
        assert_eq!(timing_frame(&steps, 0.0).step, 0);
        assert_eq!(timing_frame(&steps, 0.15).step, 1);
        assert_eq!(timing_frame(&steps, 0.45).step, 2);
        assert_eq!(timing_frame(&steps, 0.55).step, 3);
        let last = steps.last().map_or(0, |step| step.at_ms) as f64;
        assert_eq!(timing_frame(&steps, last / 1000.0 + 0.2).step, 3);
        // The cycle restarts after the hold.
        let cycle = last + 900.0;
        assert_eq!(timing_frame(&steps, cycle / 1000.0 + 0.01).step, 0);
    }

    #[test]
    fn every_card_builds_a_sheet_and_equipment_maps_from_plant_ports() {
        for card in cards::all().unwrap_or(&[]) {
            let sheet = Sheet::from_instruction(card, Some("iec"));
            assert_eq!(sheet.brands.len(), 5);
            assert!(sheet.brands.iter().any(|brand| brand.active));
            assert!(sheet.example.is_some());
            assert!(!sheet.lanes.is_empty());
            if card.instruction == "NO" {
                assert!(!sheet.related_equipment.is_empty());
            }
        }
        for card in equipment::all().unwrap_or(&[]) {
            let sheet = Sheet::from_equipment(card);
            assert!(sheet.brands.is_empty());
            assert!(!sheet.connection.is_empty());
            assert!(sheet.symbol_note.is_some());
            assert!(!sheet.lanes.is_empty());
        }
        for (plant, port, id) in [
            ("tank", "valve", "valvula_solenoide"),
            ("tank", "start", "botoeira_na"),
            ("tank", "stop", "botoeira_na"),
            ("motor", "thermal", "rele_termico"),
            ("motor", "main", "motor"),
            ("panel", "estop", "botao_emergencia"),
            ("panel", "horn", "buzina"),
            ("panel", "lamp_run", "lampada_sinaleira"),
            ("conveyor", "reject", "cilindro_pneumatico"),
            ("conveyor", "entry", "sensor_fotoeletrico"),
            ("elevator", "floor2", "fim_de_curso"),
            ("pneumatic", "a_in", "fim_de_curso"),
            ("pumps", "high", "boia_nivel"),
            ("oven", "temperature", "transmissor_analogico"),
            ("oven", "heat", "resistencia_aquecimento"),
            ("gate", "remote", "botoeira_na"),
            ("gate", "lamp", "lampada_sinaleira"),
            ("parking", "entry_loop", "sensor_indutivo"),
        ] {
            assert_eq!(
                equipment_id_for_plant_port(plant, port),
                Some(id),
                "{plant}/{port}"
            );
            assert!(equipment::find(id).ok().flatten().is_some());
        }
        assert_eq!(equipment_id_for_plant_port("coldroom", "ice"), None);
        // A port that rests closed never gets the normally open pushbutton card, and a port
        // wired normally open never gets the NF one.
        for port in ["start", "stop", "estop", "request", "remote", "call1"] {
            let id = equipment_id_for_plant_port("panel", port);
            let rests_closed = clp_scenario::control_rests_closed(port);
            assert!(
                !(rests_closed && id == Some("botoeira_na")),
                "{port}: rests closed but got the NA card"
            );
            assert!(
                !(!rests_closed && id == Some("botoeira_nf")),
                "{port}: normally open but got the NF card"
            );
        }
    }

    #[test]
    fn feature_card_uses_the_same_sheet_model() {
        let feature = FeatureCard {
            id: "observacao".into(),
            name: "Observação e força".into(),
            category: "Botões e recursos".into(),
            summary: "Resumo".into(),
            description: "Descrição em três frases. Segunda frase. Terceira frase.".into(),
            inputs: vec![CardField {
                name: "Variável".into(),
                kind: "BOOL".into(),
                description: "Campo observado.".into(),
            }],
            outputs: vec![],
            parameters: vec![],
            example: Some(CardExample {
                program: "NO(Start) COIL(Lamp)".into(),
                tags: [
                    ("Start".into(), "%IX0.0".into()),
                    ("Lamp".into(), "%QX0.0".into()),
                ]
                .into_iter()
                .collect(),
                initials: Default::default(),
            }),
            timing: vec![],
            common_errors: vec!["Um erro comum.".into()],
        };
        let sheet = Sheet::from_feature(&feature);
        assert_eq!(sheet.kind, CardKind::Feature);
        assert_eq!(sheet.category_key, CategoryKey::Feature);
        assert_eq!(sheet.inputs.len(), 1);
        assert!(sheet.example.is_some());
        assert!(!sheet.brands.iter().any(|brand| brand.active));
        let example = feature
            .example
            .as_ref()
            .map(|example| project_from_example(&feature.name, example));
        assert!(example.is_some_and(|project| project.is_ok()));
    }
}
