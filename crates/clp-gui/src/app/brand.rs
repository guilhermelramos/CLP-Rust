//! Brand skin for the Industrial experience (U5b): vocabulary, panel names, network
//! headings, instruction folders and a discreet accent colour per PLC family.
//!
//! There are no logos, fonts or artwork from manufacturers here, only the terms and
//! the organisation each family uses, so the student trains with the vocabulary of
//! the chosen profile. The Educational experience keeps the generic Portuguese terms.

use super::*;
use clp_core::{Address, Area};
use clp_profiles::{Profile, Syntax};

/// PLC family shown by the Industrial experience. Derived from the active profile syntax.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Brand {
    #[default]
    Iec,
    Siemens,
    Slc,
    Mitsubishi,
    Clic,
}

impl Brand {
    pub(super) fn from_syntax(syntax: Syntax) -> Self {
        match syntax {
            Syntax::Iec => Self::Iec,
            Syntax::Siemens => Self::Siemens,
            Syntax::Slc => Self::Slc,
            Syntax::Mitsubishi => Self::Mitsubishi,
            Syntax::Clic => Self::Clic,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Iec => "IEC 61131-3",
            Self::Siemens => "Siemens (TIA)",
            Self::Slc => "Allen-Bradley SLC 500 (RSLogix 500)",
            Self::Mitsubishi => "Mitsubishi (GX Works)",
            Self::Clic => "WEG Clic02",
        }
    }

    /// Discreet accent colour for the Industrial skin (light and dark themes).
    pub(super) fn accent(self, dark: bool) -> Color32 {
        match (self, dark) {
            (Self::Siemens, false) => Color32::from_rgb(14, 124, 134),
            (Self::Siemens, true) => Color32::from_rgb(98, 196, 196),
            (Self::Slc, false) => Color32::from_rgb(170, 70, 58),
            (Self::Slc, true) => Color32::from_rgb(224, 141, 127),
            (Self::Mitsubishi, false) => Color32::from_rgb(176, 90, 42),
            (Self::Mitsubishi, true) => Color32::from_rgb(230, 160, 107),
            (Self::Clic, false) => Color32::from_rgb(47, 95, 163),
            (Self::Clic, true) => Color32::from_rgb(127, 167, 224),
            (Self::Iec, false) => Color32::from_rgb(86, 106, 122),
            (Self::Iec, true) => Color32::from_rgb(159, 180, 196),
        }
    }

    /// Heading of a ladder network in this family.
    pub(super) fn network_label(self, index: usize) -> String {
        match self {
            Self::Siemens | Self::Iec => format!("Network {}", index + 1),
            Self::Slc => format!("Rung {:04}", index),
            Self::Mitsubishi => format!("Ladder block {}", index + 1),
            Self::Clic => format!("Rede {:02}", index + 1),
        }
    }

    /// Word of a concept in this family. Unknown keys fall back to the generic term.
    pub(super) fn term(self, generic: &'static str) -> &'static str {
        use Brand::{Clic, Iec, Mitsubishi, Siemens, Slc};
        match generic {
            "Rede" => match self {
                Siemens | Iec => "Network",
                Slc => "Rung",
                Mitsubishi => "Ladder block",
                Clic => "Rede",
            },
            "Programa" => match self {
                Siemens => "Program block",
                Slc => "Program file",
                Mitsubishi => "Ladder",
                Clic => "Programa",
                Iec => "Program",
            },
            "Texto" => match self {
                Siemens => "Source",
                Slc => "Ladder text",
                Mitsubishi => "Instruction list",
                Clic => "Texto",
                Iec => "Source",
            },
            "Tags" | "Tabela de tags" => match self {
                Siemens => "Tag table",
                Slc => "Data table",
                Mitsubishi => "Device table",
                Clic => "Tabela de variáveis",
                Iec => "Variable table",
            },
            "Nova tag" => match self {
                Siemens => "New tag",
                Slc => "New symbol",
                Mitsubishi => "New device",
                Clic => "Nova variável",
                Iec => "New variable",
            },
            "Adicionar tag" => match self {
                Siemens => "Add tag",
                Slc => "Add symbol",
                Mitsubishi => "Add device",
                Clic => "Adicionar variável",
                Iec => "Add variable",
            },
            "Editar tag" => match self {
                Siemens => "Edit tag",
                Slc => "Edit symbol",
                Mitsubishi => "Edit device",
                Clic => "Editar variável",
                Iec => "Edit variable",
            },
            "Atualizar tag" => match self {
                Siemens => "Update tag",
                Slc => "Update symbol",
                Mitsubishi => "Update device",
                Clic => "Atualizar variável",
                Iec => "Update variable",
            },
            "Tag" => match self {
                Siemens => "Tag",
                Slc => "Symbol",
                Mitsubishi => "Device",
                Clic => "Variável",
                Iec => "Variable",
            },
            "Planta" => match self {
                Siemens => "Plant view",
                Slc => "Process",
                Mitsubishi => "Machine",
                Clic => "Planta",
                Iec => "Plant",
            },
            "E/S" => match self {
                Siemens => "I/O addresses",
                Slc | Iec => "I/O",
                Mitsubishi => "I/O devices",
                Clic => "E/S",
            },
            "Falhas" => match self {
                Clic => "Falhas",
                _ => "Faults",
            },
            "Propriedades" => match self {
                Siemens | Slc | Iec => "Properties",
                Mitsubishi => "Device properties",
                Clic => "Propriedades",
            },
            "Referência cruzada" => match self {
                Siemens => "Cross-references",
                Slc | Mitsubishi | Iec => "Cross reference",
                Clic => "Referência cruzada",
            },
            "Tendências" => match self {
                Clic => "Tendências",
                Mitsubishi => "Device trend",
                _ => "Trends",
            },
            "Diagrama de bits" => match self {
                Siemens | Iec => "Trace",
                Slc => "Bit trace",
                Mitsubishi => "Timing chart",
                Clic => "Diagrama de bits",
            },
            "Observação e força" => match self {
                Siemens => "Watch & force table",
                Slc => "Force table",
                Mitsubishi => "Device monitor",
                Clic => "Observação e força",
                Iec => "Watch table",
            },
            "Eventos" => match self {
                Siemens => "Diagnostics buffer",
                Slc => "Diagnostic log",
                Mitsubishi => "Error log",
                Clic => "Eventos",
                Iec => "Log",
            },
            "Diagnósticos" => match self {
                Clic => "Diagnósticos",
                _ => "Diagnostics",
            },
            "Pilha de chamadas" => match self {
                Clic => "Pilha de chamadas",
                _ => "Call stack",
            },
            "Paleta de instruções" => match self {
                Clic => "Paleta de instruções",
                _ => "Instructions",
            },
            "Exercício" => match self {
                Clic => "Exercício",
                _ => "Exercise",
            },
            // The electrical view is intentionally neutral in Portuguese in every family.
            "Visão elétrica" => "Visão elétrica",
            "Linha" => match self {
                Clic => "Linha",
                _ => "Line",
            },
            "erro" => match self {
                Clic => "erro",
                _ => "error",
            },
            "erros" => match self {
                Clic => "erros",
                _ => "errors",
            },
            "aviso" => match self {
                Clic => "aviso",
                _ => "warning",
            },
            "avisos" => match self {
                Clic => "avisos",
                _ => "warnings",
            },
            "Erro" => match self {
                Clic => "Erro",
                _ => "Error",
            },
            "Aviso" => match self {
                Clic => "Aviso",
                _ => "Warning",
            },
            "Erros" => match self {
                Clic => "Erros",
                _ => "Errors",
            },
            "Avisos" => match self {
                Clic => "Avisos",
                _ => "Warnings",
            },
            "Atualizando…" => match self {
                Clic => "Atualizando…",
                _ => "Updating…",
            },
            "Analisando o programa…" => match self {
                Clic => "Analisando o programa…",
                _ => "Analyzing program…",
            },
            "Nenhum erro ou aviso encontrado." => match self {
                Clic => "Nenhum erro ou aviso encontrado.",
                _ => "No errors or warnings found.",
            },
            "Bloco" => match self {
                Clic => "Bloco",
                _ => "Block",
            },
            "Ramo" => match self {
                Clic => "Ramo",
                _ => "Branch",
            },
            "Voltar ao Ladder" => match self {
                Clic => "Voltar ao Ladder",
                _ => "Back to Ladder",
            },
            "Renomear tag…" => match self {
                Siemens => "Rename tag…",
                Slc => "Rename symbol…",
                Mitsubishi => "Rename device…",
                Clic => "Renomear tag…",
                Iec => "Rename variable…",
            },
            _ => generic,
        }
    }

    /// Instruction folders shown in the Industrial instruction box, in tab order.
    pub(super) fn folders(self) -> &'static [(&'static str, &'static [&'static str])] {
        match self {
            Self::Siemens => SIEMENS_FOLDERS,
            Self::Slc => SLC_FOLDERS,
            Self::Mitsubishi => MITSUBISHI_FOLDERS,
            Self::Clic => CLIC_FOLDERS,
            Self::Iec => IEC_FOLDERS,
        }
    }

    /// Folder of an instruction (canonical op name).
    pub(super) fn folder_for(self, op: &str) -> Option<&'static str> {
        self.folders()
            .iter()
            .find(|(_, ops)| ops.contains(&op))
            .map(|(name, _)| *name)
    }
}

const SIEMENS_FOLDERS: &[(&str, &[&str])] = &[
    (
        "Bit logic",
        &[
            "NO", "NC", "P", "N", "COIL", "NOT_COIL", "SET", "RESET", "SR", "RS",
        ],
    ),
    ("Timer operations", &["TON", "TOF", "TP", "RTO", "TONR"]),
    ("Counter operations", &["CTU", "CTD", "CTUD"]),
    (
        "Comparison operations",
        &["EQ", "NE", "GT", "GE", "LT", "LE"],
    ),
    ("Math", &["ADD", "SUB", "MUL", "DIV", "MOD", "NEG", "ABS"]),
    ("Move", &["MOVE"]),
    ("Conversion", &["CONV", "ROUND", "TRUNC"]),
    ("Logic operations", &["AND", "OR", "XOR", "NOT"]),
    ("Shift and rotate", &["SHL", "SHR", "ROL", "ROR"]),
    ("Analog", &["NORM_X", "SCALE_X", "PID"]),
    ("Date and time", &["RTC", "SET_RTC"]),
    (
        "Control",
        &[
            "LIMIT",
            "MIN",
            "MAX",
            "SEL",
            "SQRT",
            "EXPT",
            "TEST_BIT",
            "SET_BIT",
            "RESET_BIT",
            "OUT_BIT",
        ],
    ),
    (
        "Program control",
        &[
            "LABEL",
            "JMP",
            "SUBROUTINE",
            "CALL",
            "RET",
            "END",
            "FB",
            "USE",
        ],
    ),
];

const SLC_FOLDERS: &[(&str, &[&str])] = &[
    (
        "Bit",
        &[
            "NO", "NC", "P", "N", "COIL", "NOT_COIL", "SET", "RESET", "SR", "RS",
        ],
    ),
    (
        "Timer/Counter",
        &["TON", "TOF", "TP", "RTO", "TONR", "CTU", "CTD", "CTUD"],
    ),
    ("Compare", &["EQ", "NE", "GT", "GE", "LT", "LE"]),
    (
        "Compute/Math",
        &[
            "ADD", "SUB", "MUL", "DIV", "MOD", "NEG", "ABS", "SQRT", "EXPT",
        ],
    ),
    (
        "Move/Logical",
        &[
            "MOVE", "AND", "OR", "XOR", "NOT", "SHL", "SHR", "ROL", "ROR", "LIMIT", "MIN", "MAX",
            "SEL",
        ],
    ),
    (
        "Conversion",
        &[
            "CONV",
            "ROUND",
            "TRUNC",
            "TEST_BIT",
            "SET_BIT",
            "RESET_BIT",
            "OUT_BIT",
        ],
    ),
    ("Analog", &["NORM_X", "SCALE_X", "PID"]),
    ("Date/Time", &["RTC", "SET_RTC"]),
    (
        "Program Control",
        &[
            "LABEL",
            "JMP",
            "SUBROUTINE",
            "CALL",
            "RET",
            "END",
            "FB",
            "USE",
        ],
    ),
];

const MITSUBISHI_FOLDERS: &[(&str, &[&str])] = &[
    (
        "Contatos e bobinas",
        &[
            "NO", "NC", "P", "N", "COIL", "NOT_COIL", "SET", "RESET", "SR", "RS",
        ],
    ),
    ("Temporizadores", &["TON", "TOF", "TP", "RTO", "TONR"]),
    ("Contadores", &["CTU", "CTD", "CTUD"]),
    ("Comparação", &["EQ", "NE", "GT", "GE", "LT", "LE"]),
    (
        "Aritmética",
        &["ADD", "SUB", "MUL", "DIV", "MOD", "NEG", "ABS"],
    ),
    ("Movimento", &["MOVE"]),
    (
        "Lógica",
        &["AND", "OR", "XOR", "NOT", "SHL", "SHR", "ROL", "ROR"],
    ),
    (
        "Conversão",
        &[
            "CONV",
            "ROUND",
            "TRUNC",
            "LIMIT",
            "MIN",
            "MAX",
            "SEL",
            "SQRT",
            "EXPT",
            "TEST_BIT",
            "SET_BIT",
            "RESET_BIT",
            "OUT_BIT",
        ],
    ),
    ("Analógico", &["NORM_X", "SCALE_X", "PID"]),
    ("Data/hora", &["RTC", "SET_RTC"]),
    (
        "Programa",
        &[
            "LABEL",
            "JMP",
            "SUBROUTINE",
            "CALL",
            "RET",
            "END",
            "FB",
            "USE",
        ],
    ),
];

const CLIC_FOLDERS: &[(&str, &[&str])] = &[
    (
        "Contatos e saídas",
        &[
            "NO", "NC", "P", "N", "COIL", "NOT_COIL", "SET", "RESET", "SR", "RS",
        ],
    ),
    ("Temporizadores", &["TON", "TOF", "TP", "RTO", "TONR"]),
    ("Contadores", &["CTU", "CTD", "CTUD"]),
    ("Comparação", &["EQ", "NE", "GT", "GE", "LT", "LE"]),
    (
        "Aritmética",
        &["ADD", "SUB", "MUL", "DIV", "MOD", "NEG", "ABS"],
    ),
    ("Movimento", &["MOVE"]),
    (
        "Lógica e bits",
        &[
            "AND",
            "OR",
            "XOR",
            "NOT",
            "SHL",
            "SHR",
            "ROL",
            "ROR",
            "LIMIT",
            "MIN",
            "MAX",
            "SEL",
            "SQRT",
            "EXPT",
            "TEST_BIT",
            "SET_BIT",
            "RESET_BIT",
            "OUT_BIT",
        ],
    ),
    (
        "Conversão e analógico",
        &["CONV", "ROUND", "TRUNC", "NORM_X", "SCALE_X", "PID"],
    ),
    ("Data/hora", &["RTC", "SET_RTC"]),
    (
        "Programa",
        &[
            "LABEL",
            "JMP",
            "SUBROUTINE",
            "CALL",
            "RET",
            "END",
            "FB",
            "USE",
        ],
    ),
];

const IEC_FOLDERS: &[(&str, &[&str])] = &[
    (
        "Bit logic",
        &[
            "NO", "NC", "P", "N", "COIL", "NOT_COIL", "SET", "RESET", "SR", "RS",
        ],
    ),
    ("Timers", &["TON", "TOF", "TP", "RTO", "TONR"]),
    ("Counters", &["CTU", "CTD", "CTUD"]),
    ("Comparators", &["EQ", "NE", "GT", "GE", "LT", "LE"]),
    (
        "Math",
        &[
            "ADD", "SUB", "MUL", "DIV", "MOD", "NEG", "ABS", "SQRT", "EXPT",
        ],
    ),
    ("MOVE", &["MOVE"]),
    ("Bit shift", &["SHL", "SHR", "ROL", "ROR"]),
    ("Bitwise", &["AND", "OR", "XOR", "NOT"]),
    ("Selection", &["LIMIT", "MIN", "MAX", "SEL"]),
    (
        "Conversion",
        &[
            "CONV",
            "ROUND",
            "TRUNC",
            "TEST_BIT",
            "SET_BIT",
            "RESET_BIT",
            "OUT_BIT",
        ],
    ),
    ("Analog", &["NORM_X", "SCALE_X", "PID"]),
    ("Date and time", &["RTC", "SET_RTC"]),
    (
        "Program control",
        &[
            "LABEL",
            "JMP",
            "SUBROUTINE",
            "CALL",
            "RET",
            "END",
            "FB",
            "USE",
        ],
    ),
];

/// Folders of this family that contain at least one instruction available in `profile`.
pub(super) fn available_folders(
    brand: Brand,
    profile: &Profile,
) -> Vec<(&'static str, Vec<&'static str>)> {
    brand
        .folders()
        .iter()
        .filter_map(|(name, ops)| {
            let available: Vec<&'static str> = ops
                .iter()
                .copied()
                .filter(|op| profile.instructions.iter().any(|item| item == op))
                .collect();
            (!available.is_empty()).then_some((*name, available))
        })
        .collect()
}

/// Address pattern shown in the Industrial instruction box, using the real profile formatter.
pub(super) fn address_hint(profile: &Profile) -> String {
    let input = profile.format(Address::new(Area::Input, 0));
    let output = profile.format(Address::new(Area::Output, 0));
    let marker = profile.format(Address::new(Area::Marker, 0));
    format!("Endereços neste perfil: {input} · {output} · {marker}")
}

/// Every canonical instruction used by the bundled profiles, for coverage tests.
#[cfg(test)]
pub(super) fn all_known_instructions() -> std::collections::BTreeSet<&'static str> {
    let mut all = std::collections::BTreeSet::new();
    for brand in [
        Brand::Iec,
        Brand::Siemens,
        Brand::Slc,
        Brand::Mitsubishi,
        Brand::Clic,
    ] {
        for (_, ops) in brand.folders() {
            all.extend(ops.iter().copied());
        }
    }
    all
}
