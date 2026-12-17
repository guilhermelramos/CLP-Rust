//! Educational and industrial experience: how much the interface explains.
//!
//! Both modes reach the same commands, panels and shortcuts. The educational mode (the default)
//! adds the aids for people who never touched a PLC: labelled buttons, long tool tips, the "?"
//! badge on instructions, explanatory lines in the panels and the first-run tutorial. The
//! industrial mode removes those aids and looks closer to real engineering software. Everything
//! that is hidden stays one step away through the menus, `Ctrl+K` and `F1`.

use super::brand::Brand;
use super::*;

/// Key of the preference in the eframe storage (the same place as the panel layout).
const EXPERIENCE_KEY: &str = "clpsim.experience.v1";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Experience {
    #[default]
    Educational,
    Industrial,
}

impl Experience {
    pub(super) const ALL: [Self; 2] = [Self::Educational, Self::Industrial];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Educational => "Educativo",
            Self::Industrial => "Industrial",
        }
    }

    pub(super) fn summary(self) -> &'static str {
        match self {
            Self::Educational => {
                "Botões com nome, dicas completas, o ? nas instruções e o tutorial. Para quem está começando."
            }
            Self::Industrial => {
                "Barra só com ícones, dicas curtas e painéis sem textos explicativos, como nos programas de engenharia."
            }
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Educational => "educational",
            Self::Industrial => "industrial",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.key() == key.trim())
    }
}

/// What the interface asks before it draws an aid. The experience is one input; the brand look
/// and terms of U5b plug in here as more fields and `term` lookups, without touching call sites.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Look {
    pub(super) experience: Experience,
    pub(super) brand: Brand,
}

impl Look {
    fn educational(self) -> bool {
        self.experience == Experience::Educational
    }

    pub(super) fn industrial(self) -> bool {
        self.experience == Experience::Industrial
    }

    pub(super) fn brand(self) -> Brand {
        self.brand
    }

    /// Discreet brand accent in the Industrial experience; `None` keeps the generic palette.
    pub(super) fn accent(self, dark: bool) -> Option<Color32> {
        self.industrial().then(|| self.brand.accent(dark))
    }

    /// Name of a panel in the active experience (brand vocabulary only in Industrial).
    pub(super) fn pane_title(self, pane: Pane) -> &'static str {
        self.term(pane.title())
    }

    /// Heading of a ladder network: generic 01, 02... in Educational, brand name in Industrial.
    pub(super) fn network_label(self, index: usize) -> String {
        if self.industrial() {
            self.brand.network_label(index)
        } else {
            format!("{:02}", index + 1)
        }
    }

    /// Toolbar buttons carry their name next to the icon (when the bar is wide enough).
    pub(super) fn toolbar_labels(self) -> bool {
        self.educational()
    }

    /// Tool tips explain what the control does, not only its name and shortcut.
    pub(super) fn long_tips(self) -> bool {
        self.educational()
    }

    /// The "?" badge on instructions and the buttons that open their cards.
    pub(super) fn help_badges(self) -> bool {
        self.educational()
    }

    /// Explanatory lines inside panels and dialogs.
    pub(super) fn explanations(self) -> bool {
        self.educational()
    }

    /// The tutorial that opens by itself on the first run.
    pub(super) fn first_run_tutorial(self) -> bool {
        self.educational()
    }

    /// Name of a control or concept in the active look. Educational keeps the generic
    /// Portuguese term; Industrial answers with the active profile family's vocabulary.
    pub(super) fn term(self, generic: &'static str) -> &'static str {
        if self.industrial() {
            self.brand.term(generic)
        } else {
            generic
        }
    }
}

impl Workbench {
    /// Keeps the brand skin aligned with the syntax of the open project profile.
    pub(super) fn sync_brand(&mut self) {
        self.look.brand = Brand::from_syntax(self.editor.project.profile.syntax);
    }

    pub(super) fn set_experience(&mut self, experience: Experience) {
        self.look.experience = experience;
        self.experience_prompt = false;
    }

    /// Reads the saved preference. With a storage but no saved key this is the first run, so the
    /// app asks once which experience the person wants.
    pub(super) fn restore_experience(&mut self, storage: Option<&dyn eframe::Storage>) {
        let Some(storage) = storage else {
            return;
        };
        match storage
            .get_string(EXPERIENCE_KEY)
            .and_then(|text| Experience::from_key(&text))
        {
            Some(saved) => self.look.experience = saved,
            None => self.experience_prompt = true,
        }
    }

    pub(super) fn save_experience(&self, storage: &mut dyn eframe::Storage) {
        if !self.experience_prompt {
            storage.set_string(EXPERIENCE_KEY, self.look.experience.key().to_owned());
        }
    }

    /// An explanatory line: drawn in the educational mode only.
    pub(super) fn explain(&self, ui: &mut Ui, text: &str, size: f32, color: Color32) {
        if self.look.explanations() {
            ui.label(RichText::new(text).size(size).color(color));
        }
    }

    /// First-run chooser. It never blocks the app: the window can be ignored, and the choice
    /// stays in Exibir → Modo da interface.
    pub(super) fn experience_prompt_ui(&mut self, ctx: &egui::Context) {
        if !self.experience_prompt {
            return;
        }
        let mut chosen = None;
        let max_width = (ctx.content_rect().width() - 24.0).clamp(220.0, 420.0);
        egui::Window::new("Como você quer começar?")
            .id(egui::Id::NULL.with("experience-prompt"))
            .collapsible(false)
            .resizable(false)
            .vscroll(true)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .default_width(max_width)
            .show(ctx, |ui| {
                ui.set_max_width(max_width);
                for mode in Experience::ALL {
                    ui.add_space(4.0);
                    if ui
                        .button(RichText::new(mode.name()).size(15.0).strong())
                        .clicked()
                    {
                        chosen = Some(mode);
                    }
                    ui.label(RichText::new(mode.summary()).size(12.5));
                }
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Dá para trocar a qualquer hora em Exibir → Modo da interface.")
                        .size(12.0)
                        .weak(),
                );
            });
        if let Some(mode) = chosen {
            self.set_experience(mode);
            self.start_tutorial_if_first_run();
        }
    }
}
