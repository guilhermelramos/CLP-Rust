//! Structured Text (IEC 61131-3) editor widget.
//!
//! A monospaced [`TextEdit`] with IEC syntax colours built through a [`LayoutJob`], a line-number
//! gutter, and compiler diagnostics marked by line and character column. Hovering an underlined
//! position or its gutter marker shows the diagnostic message.

use crate::style::{self, Palette};
use eframe::egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use eframe::egui::{
    self, Align2, Color32, FontId, Id, Margin, Painter, Rect, Response, RichText, ScrollArea,
    Sense, Stroke, TextBuffer, TextEdit, Ui, epaint::Shape, pos2, vec2,
};
use std::ops::Range;
use std::sync::Arc;

/// Severity of a Structured Text diagnostic. Errors win over warnings when both hit a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StSeverity {
    Error,
    Warning,
}

/// A compiler diagnostic placed by logical line and character column.
///
/// Both [`Self::line`] and [`Self::column`] are 1-based. The column counts characters, not bytes,
/// so accented identifiers and comments point at the same position the editor cursor sees.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StDiagnostic {
    /// 1-based logical line (lines are separated by `\n`).
    pub line: u32,
    /// 1-based character column inside the line.
    pub column: u32,
    pub message: String,
    pub severity: StSeverity,
}

/// A live value for an identifier or address in the ST editor, read from a snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct StMonitorToken {
    /// 1-based logical line in the editor source.
    pub line: u32,
    /// 1-based character column where the reference starts.
    pub column: u32,
    /// Character length of the reference on the line.
    pub length: u32,
    /// Reference text as written in the source (for example `Q0.1` or `Timer.ET`).
    pub name: String,
    /// PLC address label shown in the tooltip.
    pub address: String,
    /// Effective value text (`TRUE`, `FALSE`, `42`, ...).
    pub value: String,
    /// `Some` for boolean values so the value can be coloured green/red.
    pub boolean: Option<bool>,
    /// Forced value text when the address is currently forced.
    pub forced: Option<String>,
}

/// An inline value shown in the right-hand monitor column of an ST line.
#[derive(Clone, Debug, PartialEq)]
pub struct StMonitorLine {
    /// 1-based logical line in the editor source.
    pub line: u32,
    /// Summary text such as `Q0.1 = TRUE` or `Start = TRUE · Stop = FALSE`.
    pub text: String,
    /// Overall boolean value for colouring the summary, when it has one.
    pub boolean: Option<bool>,
    /// At least one referenced address on the line is forced.
    pub forced: bool,
}

/// Live values passed to [`StEditor`] while the PLC runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StMonitor {
    /// Hoverable references anywhere in the source.
    pub tokens: Vec<StMonitorToken>,
    /// One inline summary per assignment or condition line.
    pub lines: Vec<StMonitorLine>,
}

impl StDiagnostic {
    pub fn error(line: u32, column: u32, message: impl Into<String>) -> Self {
        Self {
            line,
            column,
            message: message.into(),
            severity: StSeverity::Error,
        }
    }

    pub fn warning(line: u32, column: u32, message: impl Into<String>) -> Self {
        Self {
            line,
            column,
            message: message.into(),
            severity: StSeverity::Warning,
        }
    }

    /// 0-based logical line clamped to the source.
    fn resolved_line(&self, line_count: usize) -> usize {
        (self.line.max(1) as usize).min(line_count.max(1)) - 1
    }

    /// 0-based character column clamped to the end of the line.
    fn resolved_column(&self, line_len: usize) -> usize {
        (self.column.saturating_sub(1) as usize).min(line_len)
    }
}

/// Lexical category of a Structured Text token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StTokenKind {
    Keyword,
    Type,
    Number,
    String,
    Comment,
    Operator,
    Identifier,
    Punctuation,
    Whitespace,
}

/// A byte range of the source classified by [`tokenize`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StToken {
    pub kind: StTokenKind,
    pub range: Range<usize>,
}

fn push_token(tokens: &mut Vec<StToken>, kind: StTokenKind, start: usize, end: usize) {
    if start == end {
        return;
    }
    if let Some(last) = tokens.last_mut()
        && last.kind == kind
        && last.range.end == start
    {
        last.range.end = end;
        return;
    }
    tokens.push(StToken {
        kind,
        range: start..end,
    });
}

fn is_identifier_start(ch: char) -> bool {
    ch == '_' || ch.is_alphabetic()
}

fn is_identifier_continue(ch: char) -> bool {
    ch == '_' || ch.is_alphanumeric()
}

fn classify_word(word: &str) -> StTokenKind {
    let upper = word.to_ascii_uppercase();
    if is_type_name(&upper) {
        return StTokenKind::Type;
    }
    if is_keyword(&upper) {
        return StTokenKind::Keyword;
    }
    StTokenKind::Identifier
}

fn is_type_name(word: &str) -> bool {
    matches!(
        word,
        "BOOL"
            | "SINT"
            | "INT"
            | "DINT"
            | "LINT"
            | "USINT"
            | "UINT"
            | "UDINT"
            | "ULINT"
            | "REAL"
            | "LREAL"
            | "BYTE"
            | "WORD"
            | "DWORD"
            | "LWORD"
            | "STRING"
            | "WSTRING"
            | "CHAR"
            | "WCHAR"
            | "TIME"
            | "LTIME"
            | "DATE"
            | "LDATE"
            | "TIME_OF_DAY"
            | "TOD"
            | "LTOD"
            | "DATE_AND_TIME"
            | "DT"
            | "LDT"
            | "ANY"
            | "ANY_DERIVED"
            | "ANY_ELEMENTARY"
            | "ANY_MAGNITUDE"
            | "ANY_NUM"
            | "ANY_REAL"
            | "ANY_INT"
            | "ANY_BIT"
            | "ANY_STRING"
            | "ANY_DATE"
            | "VOID"
    )
}

fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "IF" | "THEN"
            | "ELSIF"
            | "ELSE"
            | "END_IF"
            | "CASE"
            | "OF"
            | "END_CASE"
            | "FOR"
            | "TO"
            | "BY"
            | "DO"
            | "END_FOR"
            | "WHILE"
            | "END_WHILE"
            | "REPEAT"
            | "UNTIL"
            | "END_REPEAT"
            | "EXIT"
            | "CONTINUE"
            | "RETURN"
            | "JMP"
            | "AND"
            | "OR"
            | "XOR"
            | "NOT"
            | "MOD"
            | "AND_THEN"
            | "OR_ELSE"
            | "TRUE"
            | "FALSE"
            | "VAR"
            | "VAR_INPUT"
            | "VAR_OUTPUT"
            | "VAR_IN_OUT"
            | "VAR_TEMP"
            | "VAR_GLOBAL"
            | "VAR_EXTERNAL"
            | "VAR_ACCESS"
            | "VAR_CONFIG"
            | "END_VAR"
            | "CONSTANT"
            | "RETAIN"
            | "NON_RETAIN"
            | "AT"
            | "ARRAY"
            | "POINTER"
            | "REF_TO"
            | "TYPE"
            | "END_TYPE"
            | "STRUCT"
            | "END_STRUCT"
            | "FUNCTION"
            | "END_FUNCTION"
            | "FUNCTION_BLOCK"
            | "END_FUNCTION_BLOCK"
            | "PROGRAM"
            | "END_PROGRAM"
            | "CLASS"
            | "END_CLASS"
            | "INTERFACE"
            | "END_INTERFACE"
            | "METHOD"
            | "END_METHOD"
            | "ACTION"
            | "END_ACTION"
            | "INITIAL_STEP"
            | "STEP"
            | "END_STEP"
            | "TRANSITION"
            | "FROM"
            | "END_TRANSITION"
            | "CONFIGURATION"
            | "END_CONFIGURATION"
            | "RESOURCE"
            | "END_RESOURCE"
            | "TASK"
            | "END_TASK"
            | "READ_ONLY"
            | "READ_WRITE"
            | "SUPER"
            | "THIS"
    )
}

/// Splits IEC Structured Text into classified byte ranges covering the whole source.
///
/// Comments (`//` and nestable `(* ... *)`), single or double quoted strings with `$` escapes,
/// numbers, base literals (`16#FF`), typed literals (`T#5s`, `TOD#12:00:00`, `INT#3`) and
/// case-insensitive reserved words are recognised. Every byte of `source` belongs to a token.
pub fn tokenize(source: &str) -> Vec<StToken> {
    let mut tokens = Vec::new();
    let len = source.len();
    let mut i = 0usize;
    while i < len {
        let start = i;
        let Some(ch) = source[i..].chars().next() else {
            break;
        };
        if ch.is_whitespace() {
            i += ch.len_utf8();
            while let Some(next) = source[i..].chars().next() {
                if next.is_whitespace() {
                    i += next.len_utf8();
                } else {
                    break;
                }
            }
            push_token(&mut tokens, StTokenKind::Whitespace, start, i);
        } else if source[i..].starts_with("//") {
            i += 2;
            while let Some(next) = source[i..].chars().next() {
                if next == '\n' {
                    break;
                }
                i += next.len_utf8();
            }
            push_token(&mut tokens, StTokenKind::Comment, start, i);
        } else if source[i..].starts_with("(*") {
            i += 2;
            let mut depth = 1usize;
            while i < len && depth > 0 {
                if source[i..].starts_with("(*") {
                    depth += 1;
                    i += 2;
                } else if source[i..].starts_with("*)") {
                    depth -= 1;
                    i += 2;
                } else if let Some(next) = source[i..].chars().next() {
                    i += next.len_utf8();
                } else {
                    break;
                }
            }
            push_token(&mut tokens, StTokenKind::Comment, start, i);
        } else if ch == '\'' || ch == '"' {
            i = consume_string(source, i, ch);
            push_token(&mut tokens, StTokenKind::String, start, i);
        } else if ch.is_ascii_digit() {
            i = consume_number(source, i);
            push_token(&mut tokens, StTokenKind::Number, start, i);
        } else if is_identifier_start(ch) {
            let word_start = i;
            i += ch.len_utf8();
            while let Some(next) = source[i..].chars().next() {
                if is_identifier_continue(next) {
                    i += next.len_utf8();
                } else {
                    break;
                }
            }
            let word = &source[word_start..i];
            if source[i..].starts_with('#') {
                i += 1;
                if let Some(quote) = source[i..].chars().next()
                    && (quote == '\'' || quote == '"')
                {
                    i = consume_string(source, i, quote);
                    push_token(&mut tokens, StTokenKind::String, start, i);
                } else {
                    while let Some(next) = source[i..].chars().next() {
                        if next.is_ascii_alphanumeric()
                            || matches!(next, '_' | ':' | '.' | '-' | '+')
                        {
                            i += next.len_utf8();
                        } else {
                            break;
                        }
                    }
                    push_token(&mut tokens, StTokenKind::Number, start, i);
                }
            } else {
                let kind = classify_word(word);
                push_token(&mut tokens, kind, start, i);
            }
        } else if is_two_char_operator(&source[i..]) {
            i += 2;
            push_token(&mut tokens, StTokenKind::Operator, start, i);
        } else if matches!(ch, '+' | '-' | '*' | '/' | '=' | '<' | '>' | '&') {
            i += ch.len_utf8();
            push_token(&mut tokens, StTokenKind::Operator, start, i);
        } else {
            i += ch.len_utf8();
            push_token(&mut tokens, StTokenKind::Punctuation, start, i);
        }
    }
    tokens
}

fn is_two_char_operator(rest: &str) -> bool {
    rest.starts_with(":=")
        || rest.starts_with("=>")
        || rest.starts_with("<=")
        || rest.starts_with(">=")
        || rest.starts_with("<>")
        || rest.starts_with("**")
        || rest.starts_with("..")
}

fn consume_string(source: &str, mut i: usize, quote: char) -> usize {
    i += quote.len_utf8();
    let len = source.len();
    while i < len {
        let Some(ch) = source[i..].chars().next() else {
            break;
        };
        if ch == '$' {
            i += 1;
            if let Some(escaped) = source[i..].chars().next() {
                i += escaped.len_utf8();
            }
        } else if ch == quote {
            i += ch.len_utf8();
            break;
        } else if ch == '\n' {
            break;
        } else {
            i += ch.len_utf8();
        }
    }
    i
}

fn consume_number(source: &str, mut i: usize) -> usize {
    while let Some(ch) = source[i..].chars().next() {
        if ch.is_ascii_digit() || ch == '_' {
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    if source[i..].starts_with('#') {
        i += 1;
        while let Some(ch) = source[i..].chars().next() {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                i += ch.len_utf8();
            } else {
                break;
            }
        }
        return i;
    }
    if source[i..].starts_with('.')
        && matches!(source[i + 1..].chars().next(), Some(ch) if ch.is_ascii_digit())
    {
        i += 1;
        while let Some(ch) = source[i..].chars().next() {
            if ch.is_ascii_digit() || ch == '_' {
                i += ch.len_utf8();
            } else {
                break;
            }
        }
    }
    let mut exponent = i;
    if let Some(ch) = source[exponent..].chars().next()
        && matches!(ch, 'e' | 'E')
    {
        exponent += ch.len_utf8();
        if let Some(sign) = source[exponent..].chars().next()
            && matches!(sign, '+' | '-')
        {
            exponent += sign.len_utf8();
        }
        let digits_start = exponent;
        while let Some(ch) = source[exponent..].chars().next() {
            if ch.is_ascii_digit() || ch == '_' {
                exponent += ch.len_utf8();
            } else {
                break;
            }
        }
        if exponent > digits_start {
            i = exponent;
        }
    }
    i
}

/// Colours used by the Structured Text editor, derived from the app palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StPalette {
    pub text: Color32,
    pub keyword: Color32,
    pub type_name: Color32,
    pub literal: Color32,
    pub string: Color32,
    pub comment: Color32,
    pub error: Color32,
    pub warning: Color32,
    pub gutter: Color32,
    pub divider: Color32,
}

impl StPalette {
    pub fn from_palette(palette: Palette) -> Self {
        Self {
            text: palette.ink,
            keyword: palette.blue,
            type_name: palette.chart[3],
            literal: palette.amber,
            string: palette.live,
            comment: palette.sub,
            error: palette.red,
            warning: palette.amber,
            gutter: palette.sub,
            divider: palette.line,
        }
    }

    pub fn for_ui(ui: &Ui) -> Self {
        Self::from_palette(style::palette(ui))
    }
}

fn format_for(kind: StTokenKind, colors: &StPalette, font: &FontId) -> TextFormat {
    let (color, italics) = match kind {
        StTokenKind::Keyword => (colors.keyword, false),
        StTokenKind::Type => (colors.type_name, false),
        StTokenKind::Number => (colors.literal, false),
        StTokenKind::String => (colors.string, false),
        StTokenKind::Comment => (colors.comment, true),
        StTokenKind::Operator
        | StTokenKind::Identifier
        | StTokenKind::Punctuation
        | StTokenKind::Whitespace => (colors.text, false),
    };
    TextFormat {
        font_id: font.clone(),
        color,
        italics,
        ..Default::default()
    }
}

/// Builds the syntax-highlighted [`LayoutJob`] for `source`.
pub fn syntax_job(source: &str, colors: &StPalette, font: FontId) -> LayoutJob {
    let mut job = LayoutJob::default();
    for token in tokenize(source) {
        if let Some(text) = source.get(token.range.clone()) {
            job.append(text, 0.0, format_for(token.kind, colors, &font));
        }
    }
    job
}

/// Character offsets of the logical lines in a source string.
#[derive(Debug)]
struct LineIndex {
    /// Character offset where each line starts.
    starts: Vec<usize>,
    /// Character length of each line without its line break.
    lengths: Vec<usize>,
}

impl LineIndex {
    fn new(source: &str) -> Self {
        let mut starts = Vec::new();
        let mut lengths = Vec::new();
        let mut offset = 0usize;
        let mut segments = source.split('\n').peekable();
        while let Some(segment) = segments.next() {
            starts.push(offset);
            let visible = segment.strip_suffix('\r').unwrap_or(segment);
            lengths.push(visible.chars().count());
            offset += segment.chars().count();
            if segments.peek().is_some() {
                offset += 1;
            }
        }
        Self { starts, lengths }
    }

    fn lines(&self) -> usize {
        self.starts.len()
    }

    fn char_index(&self, line0: usize, col0: usize) -> usize {
        self.starts
            .get(line0)
            .copied()
            .unwrap_or(0)
            .saturating_add(col0.min(self.lengths.get(line0).copied().unwrap_or(0)))
    }
}

#[derive(Clone, Copy, Debug)]
struct ResolvedDiag {
    diag: usize,
    line0: usize,
    col0: usize,
    line_len: usize,
    char_idx: usize,
}

fn resolve_diagnostics(index: &LineIndex, diagnostics: &[StDiagnostic]) -> Vec<ResolvedDiag> {
    diagnostics
        .iter()
        .enumerate()
        .map(|(diag, diagnostic)| {
            let line0 = diagnostic.resolved_line(index.lines());
            let line_len = index.lengths.get(line0).copied().unwrap_or(0);
            let col0 = diagnostic.resolved_column(line_len);
            ResolvedDiag {
                diag,
                line0,
                col0,
                line_len,
                char_idx: index.char_index(line0, col0),
            }
        })
        .collect()
}

fn measure_numbers(ui: &Ui, line_count: usize, font: &FontId, color: Color32) -> f32 {
    let digits = line_count.max(1).to_string().len().max(2);
    let sample = "0".repeat(digits);
    ui.fonts_mut(|fonts| fonts.layout_no_wrap(sample, font.clone(), color).size().x)
}

fn severity_rank(severity: StSeverity) -> u8 {
    match severity {
        StSeverity::Warning => 1,
        StSeverity::Error => 2,
    }
}

fn severity_color(severity: StSeverity, colors: &StPalette) -> Color32 {
    match severity {
        StSeverity::Error => colors.error,
        StSeverity::Warning => colors.warning,
    }
}

/// A diagnostic underline: a small zigzag below the offending character (or a caret mark at EOL).
fn underline(painter: &Painter, rect: Rect, color: Color32) {
    let left = rect.left();
    let right = rect.left() + rect.width().max(6.0);
    let base_y = rect.bottom() - 1.5;
    let mut points = Vec::new();
    let mut x = left;
    let mut up = true;
    while x < right {
        points.push(pos2(x, base_y + if up { -1.2 } else { 1.2 }));
        up = !up;
        x += 2.5;
    }
    points.push(pos2(right, base_y));
    if points.len() < 2 {
        return;
    }
    painter.add(Shape::line(points, Stroke::new(1.4, color)));
}

fn tooltip_entry(
    ui: &mut Ui,
    diagnostic: &StDiagnostic,
    line0: usize,
    col0: usize,
    colors: &StPalette,
) {
    let (severity, color) = match diagnostic.severity {
        StSeverity::Error => ("Erro", colors.error),
        StSeverity::Warning => ("Aviso", colors.warning),
    };
    ui.label(
        RichText::new(format!(
            "{severity} · linha {}, coluna {}",
            line0 + 1,
            col0 + 1
        ))
        .strong()
        .color(color),
    );
    ui.label(RichText::new(diagnostic.message.as_str()).color(colors.text));
}

fn value_color(boolean: Option<bool>, colors: &StPalette) -> Color32 {
    match boolean {
        Some(true) => colors.string,
        Some(false) => colors.error,
        None => colors.text,
    }
}

fn value_tooltip(ui: &mut Ui, token: &StMonitorToken, colors: &StPalette) {
    ui.set_max_width(320.0);
    ui.label(
        RichText::new(token.name.as_str())
            .strong()
            .monospace()
            .color(colors.text),
    );
    if token.address != token.name {
        ui.label(
            RichText::new(token.address.as_str())
                .monospace()
                .size(11.5)
                .color(colors.gutter),
        );
    }
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Valor efetivo:")
                .size(12.0)
                .color(colors.gutter),
        );
        ui.label(
            RichText::new(token.value.as_str())
                .strong()
                .monospace()
                .color(value_color(token.boolean, colors)),
        );
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("Forçado:").size(12.0).color(colors.gutter));
        match token.forced.as_deref() {
            Some(forced) => {
                ui.label(
                    RichText::new(format!("sim ({forced})"))
                        .strong()
                        .monospace()
                        .color(colors.warning),
                );
            }
            None => {
                ui.label(RichText::new("não").size(12.0).color(colors.gutter));
            }
        }
    });
}

/// Output of [`StEditor::show`].
pub struct StEditorOutput {
    /// The editor interaction response (id, focus, changes).
    pub response: Response,
    /// True when the text changed during this frame.
    pub changed: bool,
    /// Screen rectangle of each diagnostic underline, in the same order as the input slice.
    pub diagnostic_spans: Vec<Rect>,
    /// Screen rectangle of each monitor token, in the same order as `monitor.tokens`.
    pub monitor_spans: Vec<Rect>,
}

/// Structured Text code editor with syntax colours, line numbers and diagnostics.
pub struct StEditor<'a> {
    text: &'a mut String,
    diagnostics: &'a [StDiagnostic],
    monitor: Option<&'a StMonitor>,
    id_salt: &'static str,
    id: Option<Id>,
    desired_rows: usize,
    desired_width: Option<f32>,
    font_size: f32,
    focus: bool,
    jump_line: Option<usize>,
}

impl<'a> StEditor<'a> {
    pub fn new(text: &'a mut String) -> Self {
        Self {
            text,
            diagnostics: &[],
            monitor: None,
            id_salt: "st_editor",
            id: None,
            desired_rows: 24,
            desired_width: None,
            font_size: 13.5,
            focus: false,
            jump_line: None,
        }
    }

    /// Explicit widget id; when absent, `id_salt` plus the parent ui id is used.
    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }

    /// Stable salt for the editor id and its scroll area when several editors coexist.
    pub fn id_salt(mut self, salt: &'static str) -> Self {
        self.id_salt = salt;
        self
    }

    /// Diagnostics marked by 1-based line and character column.
    pub fn diagnostics(mut self, diagnostics: &'a [StDiagnostic]) -> Self {
        self.diagnostics = diagnostics;
        self
    }

    /// Live values from a snapshot: hover tooltips and the optional inline value column.
    pub fn monitor(mut self, monitor: &'a StMonitor) -> Self {
        self.monitor = Some(monitor);
        self
    }

    /// Minimum visible rows (the editor scrolls vertically when the text is longer).
    pub fn desired_rows(mut self, rows: usize) -> Self {
        self.desired_rows = rows.max(1);
        self
    }

    pub fn desired_width(mut self, width: f32) -> Self {
        self.desired_width = Some(width);
        self
    }

    pub fn font_size(mut self, size: f32) -> Self {
        self.font_size = size.max(8.0);
        self
    }

    /// Request keyboard focus after drawing this frame.
    pub fn focus(mut self, focus: bool) -> Self {
        self.focus = focus;
        self
    }

    /// Places the caret at the start of a 1-based line and scrolls it into view.
    pub fn jump_to_line(mut self, line: usize) -> Self {
        self.jump_line = Some(line.max(1));
        self
    }

    pub fn show(self, ui: &mut Ui) -> StEditorOutput {
        let Self {
            text,
            diagnostics,
            monitor,
            id_salt,
            id,
            desired_rows,
            desired_width,
            font_size,
            focus,
            jump_line,
        } = self;
        let colors = StPalette::for_ui(ui);
        let app_palette = style::palette(ui);
        let font = FontId::monospace(font_size);
        let badge_font = FontId::monospace(12.0);
        let index = LineIndex::new(text);
        let resolved = resolve_diagnostics(&index, diagnostics);
        let numbers_width = measure_numbers(ui, index.lines(), &font, colors.gutter);
        let left_margin = (38.0 + numbers_width).clamp(0.0, 120.0) as i8;
        let text_id = id.unwrap_or_else(|| ui.make_persistent_id(("st_editor", id_salt)));
        let mut line_severity = vec![None::<StSeverity>; index.lines()];
        for entry in &resolved {
            let severity = diagnostics[entry.diag].severity;
            let slot = &mut line_severity[entry.line0];
            if slot.is_none_or(|old| severity_rank(severity) > severity_rank(old)) {
                *slot = Some(severity);
            }
        }
        let value_lines = monitor.map_or(&[][..], |monitor| monitor.lines.as_slice());
        let badge_text = |line: &StMonitorLine| -> String {
            if line.forced {
                format!("{} · forçado", line.text)
            } else {
                line.text.clone()
            }
        };
        let max_badge_width = value_lines.iter().fold(0.0_f32, |max, line| {
            let text = badge_text(line);
            let width = ui.fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap(text, badge_font.clone(), colors.text)
                    .size()
                    .x
            });
            max.max(width)
        });
        let available = ui.available_width();
        let total_width = desired_width.map_or(available, |w| w.min(available));
        let mut reserve = 0.0_f32;
        if !value_lines.is_empty() && total_width >= 300.0 {
            let wanted = (max_badge_width + 30.0).min(total_width * 0.45);
            if total_width - wanted >= 120.0 {
                reserve = wanted;
            }
        }
        let text_width = (total_width - reserve).max(1.0);
        let mut line_badges: Vec<Option<&StMonitorLine>> = vec![None; index.lines()];
        if reserve > 0.0 {
            for line in value_lines {
                if let Some(slot) =
                    line_badges.get_mut((line.line.max(1) as usize).saturating_sub(1))
                {
                    *slot = Some(line);
                }
            }
        }

        ScrollArea::vertical()
            .id_salt(("st_editor_scroll", id_salt))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut layouter =
                    |ui: &Ui, buf: &dyn TextBuffer, wrap_width: f32| -> Arc<egui::Galley> {
                        let mut job = syntax_job(buf.as_str(), &colors, font.clone());
                        job.wrap.max_width = wrap_width;
                        ui.fonts_mut(|fonts| fonts.layout_job(job))
                    };
                let mut output = TextEdit::multiline(text)
                    .code_editor()
                    .desired_rows(desired_rows)
                    .desired_width(text_width)
                    .margin(Margin {
                        left: left_margin,
                        right: 10,
                        top: 6,
                        bottom: 6,
                    })
                    .layouter(&mut layouter)
                    .id(text_id)
                    .show(ui);
                if focus {
                    output.response.request_focus();
                }
                if let Some(line) = jump_line {
                    let line0 = line.saturating_sub(1);
                    let char_idx = index.char_index(line0, 0);
                    output
                        .state
                        .cursor
                        .set_char_range(Some(CCursorRange::one(CCursor::new(char_idx))));
                    output.state.store(ui.ctx(), text_id);
                    output.response.request_focus();
                    let cursor = output.galley.pos_from_cursor(CCursor::new(char_idx));
                    let rect = Rect::from_min_max(
                        output.galley_pos + cursor.min.to_vec2(),
                        output.galley_pos + cursor.max.to_vec2(),
                    )
                    .expand2(vec2(0.0, 6.0));
                    ui.scroll_to_rect(rect, Some(egui::Align::Center));
                    ui.ctx().request_repaint();
                }

                let viewport_clip = ui.clip_rect();
                let frame_rect = output.response.rect;
                let origin = output.galley_pos;
                let galley = &output.galley;
                let divider_x = origin.x - 8.0;
                let numbers_right = divider_x - 6.2;
                let numbers_left = numbers_right - numbers_width;
                let marker_x = numbers_left - 12.0;

                let painter = ui.painter().with_clip_rect(viewport_clip);
                let line_top = frame_rect.top() + 4.0;
                let line_bottom = frame_rect.bottom() - 4.0;
                if line_bottom > line_top {
                    painter.line_segment(
                        [pos2(divider_x, line_top), pos2(divider_x, line_bottom)],
                        Stroke::new(1.0, colors.divider),
                    );
                }
                let value_column_left = frame_rect.right() + 8.0;
                if reserve > 0.0 && line_bottom > line_top {
                    painter.line_segment(
                        [
                            pos2(value_column_left - 5.0, line_top),
                            pos2(value_column_left - 5.0, line_bottom),
                        ],
                        Stroke::new(1.0, colors.divider),
                    );
                }

                let mut markers = Vec::new();
                let mut line0 = 0usize;
                for (row_idx, row) in galley.rows.iter().enumerate() {
                    let starts_line = row_idx == 0 || galley.rows[row_idx - 1].ends_with_newline;
                    if row_idx > 0 && starts_line {
                        line0 += 1;
                    }
                    if !starts_line {
                        continue;
                    }
                    if line0 >= index.lines() {
                        break;
                    }
                    let row_rect = row.rect().translate(origin.to_vec2());
                    if row_rect.bottom() < viewport_clip.top()
                        || row_rect.top() > viewport_clip.bottom()
                    {
                        continue;
                    }
                    let y = row_rect.center().y;
                    if reserve > 0.0
                        && let Some(hint) = line_badges.get(line0).copied().flatten()
                    {
                        let text = badge_text(hint);
                        let color = match hint.boolean {
                            Some(true) => colors.string,
                            Some(false) => colors.error,
                            None => colors.text,
                        };
                        let background = match hint.boolean {
                            Some(true) => app_palette.live.gamma_multiply(0.16),
                            Some(false) => app_palette.red.gamma_multiply(0.14),
                            None => app_palette.blue.gamma_multiply(0.10),
                        };
                        let column_right =
                            (frame_rect.right() + reserve - 8.0).min(viewport_clip.right());
                        if column_right > value_column_left + 16.0 {
                            let text_width = ui.fonts_mut(|fonts| {
                                fonts
                                    .layout_no_wrap(text.clone(), badge_font.clone(), color)
                                    .size()
                                    .x
                            });
                            let chip_width =
                                (text_width + 12.0).min(column_right - value_column_left);
                            let chip = Rect::from_min_size(
                                pos2(value_column_left, y - 9.0),
                                vec2(chip_width.max(20.0), 18.0),
                            );
                            let chip_painter =
                                painter.with_clip_rect(chip.intersect(viewport_clip));
                            chip_painter.rect_filled(chip, 4.0, background);
                            if hint.forced {
                                chip_painter.rect_stroke(
                                    chip,
                                    4.0,
                                    Stroke::new(1.2, colors.warning),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            chip_painter.text(
                                pos2(chip.left() + 6.0, y),
                                Align2::LEFT_CENTER,
                                text,
                                badge_font.clone(),
                                color,
                            );
                        }
                    }
                    let severity = line_severity.get(line0).copied().flatten();
                    let number_color =
                        severity.map_or(colors.gutter, |value| severity_color(value, &colors));
                    painter.text(
                        pos2(numbers_right, y),
                        Align2::RIGHT_CENTER,
                        (line0 + 1).to_string(),
                        font.clone(),
                        number_color,
                    );
                    if let Some(severity) = severity {
                        let color = severity_color(severity, &colors);
                        painter.circle_filled(pos2(marker_x, y), 3.2, color);
                        let hit = Rect::from_center_size(
                            pos2(marker_x, y),
                            vec2(16.0, row_rect.height().max(14.0)),
                        );
                        let hit = hit.intersect(viewport_clip);
                        if hit.width() > 0.0 && hit.height() > 0.0 {
                            markers.push((line0, hit));
                        }
                    }
                }

                let mut diagnostic_spans = Vec::with_capacity(resolved.len());
                for entry in &resolved {
                    let start = galley.pos_from_cursor(CCursor::new(entry.char_idx));
                    let next = galley.pos_from_cursor(CCursor::new(entry.char_idx + 1));
                    let same_row = (next.min.y - start.min.y).abs() < 0.5;
                    let width = if entry.col0 >= entry.line_len {
                        6.0
                    } else if same_row && next.min.x > start.min.x {
                        next.min.x - start.min.x
                    } else {
                        font_size * 0.55
                    };
                    let rect = Rect::from_min_size(
                        pos2(origin.x + start.min.x, origin.y + start.min.y),
                        vec2(width.max(6.0), (start.max.y - start.min.y).max(1.0)),
                    );
                    diagnostic_spans.push(rect);
                }

                let mut monitor_spans = Vec::new();
                if let Some(monitor) = monitor {
                    for (idx, token) in monitor.tokens.iter().enumerate() {
                        let line0 = (token.line.max(1) as usize) - 1;
                        let col0 = (token.column.max(1) as usize) - 1;
                        let start_char = index.char_index(line0, col0);
                        let end_char = start_char.saturating_add(token.length.max(1) as usize);
                        let start = galley.pos_from_cursor(CCursor::new(start_char));
                        let end = galley.pos_from_cursor(CCursor::new(end_char));
                        let same_row = (end.min.y - start.min.y).abs() < 0.5;
                        let width = if same_row && end.min.x > start.min.x {
                            end.min.x - start.min.x
                        } else {
                            font_size * 0.6
                        };
                        let rect = Rect::from_min_size(
                            pos2(origin.x + start.min.x, origin.y + start.min.y),
                            vec2(width.max(4.0), (start.max.y - start.min.y).max(1.0)),
                        );
                        monitor_spans.push(rect);
                        let hit = Rect::from_min_max(
                            pos2(rect.left() - 1.0, rect.top()),
                            pos2(rect.right() + 1.0, rect.bottom()),
                        )
                        .intersect(viewport_clip);
                        if hit.width() <= 0.0 || hit.height() <= 0.0 {
                            continue;
                        }
                        let response =
                            ui.interact(hit, text_id.with(("st_value", idx)), Sense::hover());
                        response.on_hover_ui(|ui| value_tooltip(ui, token, &colors));
                    }
                }

                for (entry_idx, entry) in resolved.iter().enumerate() {
                    let rect = diagnostic_spans[entry_idx];
                    let diagnostic = &diagnostics[entry.diag];
                    let color = severity_color(diagnostic.severity, &colors);
                    if rect.bottom() >= viewport_clip.top() && rect.top() <= viewport_clip.bottom()
                    {
                        underline(&painter, rect, color);
                    }
                    let hit = Rect::from_min_max(
                        pos2(rect.left() - 2.0, rect.top()),
                        pos2(rect.right().max(rect.left() + 6.0) + 2.0, rect.bottom()),
                    );
                    let hit = hit.intersect(viewport_clip);
                    if hit.width() <= 0.0 || hit.height() <= 0.0 {
                        continue;
                    }
                    let response =
                        ui.interact(hit, text_id.with(("st_diag", entry_idx)), Sense::hover());
                    response.on_hover_ui(|ui| {
                        ui.set_max_width(380.0);
                        tooltip_entry(ui, diagnostic, entry.line0, entry.col0, &colors);
                    });
                }

                for (line0, hit) in markers {
                    let response =
                        ui.interact(hit, text_id.with(("st_line", line0)), Sense::hover());
                    response.on_hover_ui(|ui| {
                        ui.set_max_width(380.0);
                        let mut first = true;
                        for entry in &resolved {
                            if entry.line0 != line0 {
                                continue;
                            }
                            if !first {
                                ui.separator();
                            }
                            first = false;
                            tooltip_entry(
                                ui,
                                &diagnostics[entry.diag],
                                entry.line0,
                                entry.col0,
                                &colors,
                            );
                        }
                    });
                }

                StEditorOutput {
                    response: output.response.response.clone(),
                    changed: output.response.changed(),
                    diagnostic_spans,
                    monitor_spans,
                }
            })
            .inner
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, Event, RawInput, Rect, pos2, vec2};
    use std::error::Error;

    type TestResult = Result<(), Box<dyn Error>>;

    fn viewport(width: f32, height: f32) -> RawInput {
        RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, height))),
            ..Default::default()
        }
    }

    fn kind_of(source: &str, needle: &str) -> Option<StTokenKind> {
        tokenize(source)
            .into_iter()
            .find(|token| source.get(token.range.clone()) == Some(needle))
            .map(|token| token.kind)
    }

    fn shape_texts(shape: &Shape, out: &mut Vec<String>) {
        match shape {
            Shape::Text(text) => out.push(text.galley.text().to_owned()),
            Shape::Vec(list) => {
                for inner in list {
                    shape_texts(inner, out);
                }
            }
            _ => {}
        }
    }

    fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        let mut out = Vec::new();
        for clipped in shapes {
            shape_texts(&clipped.shape, &mut out);
        }
        out
    }

    fn has_text(shapes: &[egui::epaint::ClippedShape], needle: &str) -> bool {
        texts(shapes).iter().any(|text| text.contains(needle))
    }

    fn circle_shapes(shape: &Shape, out: &mut Vec<(egui::Pos2, Color32)>) {
        match shape {
            Shape::Circle(circle) => out.push((circle.center, circle.fill)),
            Shape::Vec(list) => {
                for inner in list {
                    circle_shapes(inner, out);
                }
            }
            _ => {}
        }
    }

    fn circles(shapes: &[egui::epaint::ClippedShape]) -> Vec<Color32> {
        let mut out = Vec::new();
        for clipped in shapes {
            circle_shapes(&clipped.shape, &mut out);
        }
        out.into_iter().map(|(_, color)| color).collect()
    }

    fn circle_centers(shapes: &[egui::epaint::ClippedShape]) -> Vec<(egui::Pos2, Color32)> {
        let mut out = Vec::new();
        for clipped in shapes {
            circle_shapes(&clipped.shape, &mut out);
        }
        out
    }

    #[test]
    fn tokenizer_classifies_iec_constructs_and_covers_every_byte() {
        let source = "IF BOT_LIGA AND NOT emergencia THEN\n  motor := 16#DEAD_BEEF; (* ação *)\n  espera := T#5s + TOD#12:30:00; // fim\n  texto := 'a $'b' ; INT#3; REAL#1.5e-2\nEND_IF;";
        let tokens = tokenize(source);
        assert_eq!(
            tokens.iter().map(|token| token.range.end).max(),
            Some(source.len())
        );
        let mut cursor = 0usize;
        for token in &tokens {
            assert_eq!(token.range.start, cursor, "tokens must cover the source");
            assert!(token.range.end > token.range.start);
            assert!(source.is_char_boundary(token.range.start));
            assert!(source.is_char_boundary(token.range.end));
            cursor = token.range.end;
        }
        assert_eq!(cursor, source.len());
        assert_eq!(kind_of(source, "IF"), Some(StTokenKind::Keyword));
        assert_eq!(kind_of(source, "NOT"), Some(StTokenKind::Keyword));
        assert_eq!(kind_of(source, "THEN"), Some(StTokenKind::Keyword));
        assert_eq!(kind_of(source, "END_IF"), Some(StTokenKind::Keyword));
        assert_eq!(kind_of(source, "BOT_LIGA"), Some(StTokenKind::Identifier));
        assert_eq!(kind_of(source, "motor"), Some(StTokenKind::Identifier));
        assert_eq!(kind_of(source, ":="), Some(StTokenKind::Operator));
        assert_eq!(kind_of(source, "16#DEAD_BEEF"), Some(StTokenKind::Number));
        assert_eq!(kind_of(source, "T#5s"), Some(StTokenKind::Number));
        assert_eq!(kind_of(source, "TOD#12:30:00"), Some(StTokenKind::Number));
        assert_eq!(kind_of(source, "INT#3"), Some(StTokenKind::Number));
        assert_eq!(kind_of(source, "REAL#1.5e-2"), Some(StTokenKind::Number));
        assert_eq!(kind_of(source, "(* ação *)"), Some(StTokenKind::Comment));
        assert_eq!(kind_of(source, "// fim"), Some(StTokenKind::Comment));
        assert_eq!(kind_of(source, "'a $'b'"), Some(StTokenKind::String));
    }

    #[test]
    fn tokenizer_handles_types_case_booleans_nested_comments_and_unterminated_input() {
        let source =
            "var tempo : TIME; ok : BOOL; real_val : LREAL; END_VAR\nIF ok THEN x := TRUE; END_IF";
        assert_eq!(kind_of(source, "var"), Some(StTokenKind::Keyword));
        assert_eq!(kind_of(source, "TIME"), Some(StTokenKind::Type));
        assert_eq!(kind_of(source, "BOOL"), Some(StTokenKind::Type));
        assert_eq!(kind_of(source, "LREAL"), Some(StTokenKind::Type));
        assert_eq!(kind_of(source, "TRUE"), Some(StTokenKind::Keyword));
        // Nested IEC block comments stay one comment.
        let nested = "(* fora (* dentro *) ainda *) x";
        assert_eq!(
            kind_of(nested, "(* fora (* dentro *) ainda *)"),
            Some(StTokenKind::Comment)
        );
        assert_eq!(kind_of(nested, "x"), Some(StTokenKind::Identifier));
        // Unterminated block comment and string must not panic or lose bytes.
        for broken in [
            "(* sem fim\nlinha",
            "'sem fim\nIF x",
            "\"wstring sem fim",
            "16#",
            "1.2e",
        ] {
            let tokens = tokenize(broken);
            let end = tokens.last().map_or(0, |token| token.range.end);
            assert_eq!(end, broken.len(), "{broken:?}");
        }
        // A number stops before a range operator.
        let range = "FOR i := 1 TO 10 BY 2 DO x := x + 1.5; END_FOR";
        assert_eq!(kind_of(range, "10"), Some(StTokenKind::Number));
        assert_eq!(kind_of(range, "1.5"), Some(StTokenKind::Number));
        assert_eq!(kind_of(range, "FOR"), Some(StTokenKind::Keyword));
        assert_eq!(kind_of(range, "END_FOR"), Some(StTokenKind::Keyword));
    }

    #[test]
    fn syntax_job_paints_iec_colours_in_light_and_dark_palettes() -> TestResult {
        let light = StPalette::from_palette(style::LIGHT);
        let dark = StPalette::from_palette(style::DARK);
        assert_ne!(light.keyword, light.text);
        assert_ne!(light.comment, light.text);
        assert_ne!(light.literal, light.text);
        assert_ne!(dark.keyword, dark.text);
        let source = "IF count > 2 THEN msg := 'ok'; (* nota *) END_IF";
        for colors in [light, dark] {
            let job = syntax_job(source, &colors, FontId::monospace(13.5));
            assert_eq!(job.text, source);
            assert_eq!(job.sections.first().map(|s| s.byte_range.start.0), Some(0));
            assert_eq!(
                job.sections.last().map(|s| s.byte_range.end.0),
                Some(source.len())
            );
            let mut cursor = 0usize;
            for section in &job.sections {
                assert_eq!(section.byte_range.start.0, cursor);
                cursor = section.byte_range.end.0;
            }
            assert_eq!(cursor, source.len());
            let color_at = |needle: &str| -> Option<Color32> {
                let start = source.find(needle)?;
                job.sections
                    .iter()
                    .find(|section| {
                        section.byte_range.start.0 <= start && start < section.byte_range.end.0
                    })
                    .map(|section| section.format.color)
            };
            assert_eq!(color_at("IF"), Some(colors.keyword));
            assert_eq!(color_at("END_IF"), Some(colors.keyword));
            assert_eq!(color_at("2"), Some(colors.literal));
            assert_eq!(color_at("'ok'"), Some(colors.string));
            assert_eq!(color_at("(* nota *)"), Some(colors.comment));
            assert_eq!(color_at("count"), Some(colors.text));
            let comment = job
                .sections
                .iter()
                .find(|section| {
                    section.byte_range.start.0 <= source.find("(* nota *)").unwrap_or(0)
                        && source.find("(* nota *)").unwrap_or(0) < section.byte_range.end.0
                })
                .ok_or("comment section")?;
            assert!(comment.format.italics);
        }
        Ok(())
    }

    #[test]
    fn line_index_counts_characters_and_clamps_diagnostic_positions() {
        let index = LineIndex::new("aç\nIF x\n");
        assert_eq!(index.lines(), 3);
        // "aç" has two chars and two bytes for 'ç'; second line starts after 3 chars ("aç\n").
        assert_eq!(index.starts, vec![0, 3, 8]);
        assert_eq!(index.lengths, vec![2, 4, 0]);
        assert_eq!(index.char_index(1, 3), 6);
        let diagnostics = vec![
            StDiagnostic::error(2, 4, "x"),
            StDiagnostic::warning(0, 0, "início"),
            StDiagnostic::error(99, 99, "fim"),
            StDiagnostic::warning(1, 2, "ç"),
        ];
        let resolved = resolve_diagnostics(&index, &diagnostics);
        assert_eq!(resolved[0].line0, 1);
        assert_eq!(resolved[0].col0, 3);
        assert_eq!(resolved[0].char_idx, 6);
        assert_eq!(resolved[1].line0, 0);
        assert_eq!(resolved[1].col0, 0);
        assert_eq!(resolved[1].char_idx, 0);
        assert_eq!(resolved[2].line0, 2);
        assert_eq!(resolved[2].col0, 0);
        assert_eq!(resolved[2].char_idx, 8);
        assert_eq!(resolved[3].line0, 0);
        assert_eq!(resolved[3].col0, 1);
        assert_eq!(resolved[3].char_idx, 1);
        // Skewed input clamps instead of pointing outside the buffer.
        let empty = LineIndex::new("");
        assert_eq!(empty.lines(), 1);
        let resolved = resolve_diagnostics(&empty, &[StDiagnostic::error(5, 5, "vazio")]);
        assert_eq!(resolved[0].char_idx, 0);
        let crlf = LineIndex::new("IF x\r\nEND_IF");
        assert_eq!(crlf.lengths, vec![4, 6]);
        assert_eq!(crlf.starts, vec![0, 6]);
    }

    #[test]
    fn widget_renders_line_numbers_syntax_colours_and_edit_events() -> TestResult {
        let ctx = Context::default();
        style::configure(&ctx);
        let mut source = "IF BOT THEN\n  MOTOR := TRUE;\nEND_IF;".to_owned();
        let diagnostics = vec![
            StDiagnostic::error(2, 3, "esperado ';'"),
            StDiagnostic::warning(3, 1, "bloco vazio"),
        ];
        let draw = |ctx: &Context, source: &mut String, events: Vec<Event>| {
            let mut raw = viewport(900.0, 500.0);
            raw.events = events;
            let mut result = None;
            let mut output = ctx.run_ui(raw, |ui| {
                result = Some(
                    StEditor::new(source)
                        .id_salt("unit_test")
                        .desired_rows(8)
                        .diagnostics(&diagnostics)
                        .show(ui),
                );
            });
            output.textures_delta.clear();
            (output.shapes, result, output.platform_output)
        };

        let (shapes, result, _) = draw(&ctx, &mut source, vec![]);
        let edition = result.ok_or("editor output")?;
        assert!(has_text(&shapes, "1"));
        assert!(has_text(&shapes, "2"));
        assert!(has_text(&shapes, "3"));
        assert!(has_text(&shapes, "IF BOT THEN"));
        assert!(edition.response.rect.width() > 0.0);
        assert_eq!(edition.diagnostic_spans.len(), 2);
        let error_span = edition.diagnostic_spans[0];
        let warning_span = edition.diagnostic_spans[1];
        assert!(edition.response.rect.contains(error_span.center()));
        assert!(edition.response.rect.contains(warning_span.center()));
        // Line 2 ("MOTOR" at column 3) sits above and to the right of line 3 ("END_IF" at column 1).
        assert!(error_span.center().x > warning_span.center().x);
        assert!(error_span.center().y < warning_span.center().y);
        let palette = StPalette::from_palette(style::LIGHT);
        let drawn = circles(&shapes);
        assert!(drawn.contains(&palette.error), "error marker expected");
        assert!(drawn.contains(&palette.warning), "warning marker expected");

        // Focused typing reaches the buffer and reports a change.
        ctx.memory_mut(|memory| memory.request_focus(edition.response.id));
        let (_, typing, _) = draw(
            &ctx,
            &mut source,
            vec![Event::Key {
                key: egui::Key::End,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            }],
        );
        let typing = typing.ok_or("typing output")?;
        let _ = typing.changed;
        let (_, typed, _) = draw(&ctx, &mut source, vec![Event::Text(" // ok".into())]);
        let typed = typed.ok_or("typed output")?;
        assert!(source.contains("// ok"), "typed text: {source:?}");
        assert!(typed.changed);
        Ok(())
    }

    #[test]
    fn widget_handles_empty_source_and_tooltips_on_error_and_marker() -> TestResult {
        let ctx = Context::default();
        style::configure(&ctx);
        ctx.all_styles_mut(|style| style.interaction.tooltip_delay = 0.0);
        let mut source = "IF x THEN\n  y := 1;\nEND_IF".to_owned();
        let diagnostics = vec![StDiagnostic::error(2, 8, "falta ';' no fim")];
        let render = |ctx: &Context,
                      source: &mut String,
                      events: Vec<Event>,
                      diagnostics: &[StDiagnostic]| {
            let mut raw = viewport(800.0, 400.0);
            raw.events = events;
            let mut result = None;
            let mut output = ctx.run_ui(raw, |ui| {
                result = Some(
                    StEditor::new(source)
                        .id_salt("tooltip_test")
                        .desired_rows(6)
                        .diagnostics(diagnostics)
                        .show(ui),
                );
            });
            output.textures_delta.clear();
            (output.shapes, result)
        };

        let (shapes, result) = render(&ctx, &mut source, vec![], &diagnostics);
        let edition = result.ok_or("editor output")?;
        let span = edition
            .diagnostic_spans
            .first()
            .copied()
            .ok_or("error span")?;
        let mut texts_now = texts(&shapes);
        assert!(texts_now.iter().any(|text| text.contains("END_IF")));
        assert!(
            !texts_now
                .iter()
                .any(|text| text.contains("falta ';' no fim"))
        );
        // Hover the underlined position: the message becomes visible.
        let _ = render(
            &ctx,
            &mut source,
            vec![Event::PointerMoved(span.center())],
            &diagnostics,
        );
        let _ = render(
            &ctx,
            &mut source,
            vec![Event::PointerMoved(span.center())],
            &diagnostics,
        );
        let (shapes, _) = render(&ctx, &mut source, vec![], &diagnostics);
        texts_now = texts(&shapes);
        assert!(
            texts_now
                .iter()
                .any(|text| text.contains("falta ';' no fim")),
            "tooltip text missing: {texts_now:?}"
        );
        assert!(
            texts_now
                .iter()
                .any(|text| text.contains("linha 2, coluna 8"))
        );

        // Moving away hides it; hovering the gutter marker shows the same message again.
        let _ = render(
            &ctx,
            &mut source,
            vec![Event::PointerMoved(pos2(4.0, 4.0))],
            &diagnostics,
        );
        let (shapes, _) = render(&ctx, &mut source, vec![], &diagnostics);
        assert!(
            !texts(&shapes)
                .iter()
                .any(|text| text.contains("falta ';' no fim"))
        );
        let palette = StPalette::from_palette(style::LIGHT);
        let marker = circle_centers(&shapes)
            .into_iter()
            .find(|(_, color)| *color == palette.error)
            .map(|(center, _)| center)
            .ok_or("error gutter marker")?;
        assert!(marker.x < span.left(), "marker sits left of the code");
        let _ = render(
            &ctx,
            &mut source,
            vec![Event::PointerMoved(marker)],
            &diagnostics,
        );
        let (shapes, _) = render(
            &ctx,
            &mut source,
            vec![Event::PointerMoved(marker)],
            &diagnostics,
        );
        assert!(
            texts(&shapes)
                .iter()
                .any(|text| text.contains("falta ';' no fim")),
            "marker tooltip missing"
        );

        // Empty source still shows line 1 and works with no diagnostics.
        let mut empty = String::new();
        let (shapes, result) = render(&ctx, &mut empty, vec![], &[]);
        let edition = result.ok_or("empty editor output")?;
        assert!(texts(&shapes).iter().any(|text| text == "1"));
        assert!(edition.diagnostic_spans.is_empty());
        assert!(circles(&shapes).is_empty());
        Ok(())
    }

    fn text_color(shape: &Shape, needle: &str) -> Option<Color32> {
        match shape {
            Shape::Text(text) if text.galley.text() == needle => text
                .galley
                .job
                .sections
                .first()
                .map(|section| section.format.color),
            Shape::Vec(list) => list.iter().find_map(|inner| text_color(inner, needle)),
            _ => None,
        }
    }

    fn color_of(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Option<Color32> {
        shapes
            .iter()
            .find_map(|clipped| text_color(&clipped.shape, needle))
    }

    #[test]
    fn monitor_shows_inline_values_with_colours_and_hover_tooltip() -> TestResult {
        let ctx = Context::default();
        style::configure(&ctx);
        ctx.all_styles_mut(|style| style.interaction.tooltip_delay = 0.0);
        let mut source = "IF Start THEN\n  Lamp := Stop;\nEND_IF;".to_owned();
        let monitor = StMonitor {
            tokens: vec![
                StMonitorToken {
                    line: 1,
                    column: 4,
                    length: 5,
                    name: "Start".into(),
                    address: "I0.0".into(),
                    value: "FALSE".into(),
                    boolean: Some(false),
                    forced: None,
                },
                StMonitorToken {
                    line: 2,
                    column: 3,
                    length: 4,
                    name: "Lamp".into(),
                    address: "Q0.1".into(),
                    value: "TRUE".into(),
                    boolean: Some(true),
                    forced: Some("TRUE".into()),
                },
            ],
            lines: vec![
                StMonitorLine {
                    line: 1,
                    text: "IF = FALSE".into(),
                    boolean: Some(false),
                    forced: false,
                },
                StMonitorLine {
                    line: 2,
                    text: "Lamp = TRUE".into(),
                    boolean: Some(true),
                    forced: true,
                },
            ],
        };
        let render =
            |ctx: &Context, source: &mut String, events: Vec<Event>, monitor: &StMonitor| {
                let mut raw = viewport(900.0, 400.0);
                raw.events = events;
                let mut result = None;
                let mut output = ctx.run_ui(raw, |ui| {
                    result = Some(
                        StEditor::new(source)
                            .id_salt("monitor_test")
                            .desired_rows(6)
                            .desired_width(820.0)
                            .monitor(monitor)
                            .show(ui),
                    );
                });
                output.textures_delta.clear();
                (output.shapes, result)
            };
        let (shapes, result) = render(&ctx, &mut source, vec![], &monitor);
        let edition = result.ok_or("editor output")?;
        assert_eq!(edition.monitor_spans.len(), 2);
        assert!(has_text(&shapes, "IF = FALSE"));
        assert!(has_text(&shapes, "Lamp = TRUE · forçado"));
        let palette = StPalette::from_palette(style::LIGHT);
        assert_eq!(color_of(&shapes, "IF = FALSE"), Some(palette.error));
        assert_eq!(
            color_of(&shapes, "Lamp = TRUE · forçado"),
            Some(palette.string)
        );

        // Hovering Start shows the effective FALSE value and that it is not forced.
        let start = edition.monitor_spans[0].center();
        let _ = render(
            &ctx,
            &mut source,
            vec![Event::PointerMoved(start)],
            &monitor,
        );
        let _ = render(
            &ctx,
            &mut source,
            vec![Event::PointerMoved(start)],
            &monitor,
        );
        let (shapes, _) = render(&ctx, &mut source, vec![], &monitor);
        let shown = texts(&shapes);
        assert!(shown.iter().any(|text| text.contains("Valor efetivo:")));
        assert!(shown.iter().any(|text| text.contains("FALSE")));
        assert!(shown.iter().any(|text| text.contains("Forçado:")));
        assert!(shown.iter().any(|text| text == "não"), "shown: {shown:?}");

        // Hovering the forced Lamp shows the effective value and the forced value.
        let lamp = edition.monitor_spans[1].center();
        let _ = render(&ctx, &mut source, vec![Event::PointerMoved(lamp)], &monitor);
        let _ = render(&ctx, &mut source, vec![Event::PointerMoved(lamp)], &monitor);
        let (shapes, _) = render(&ctx, &mut source, vec![], &monitor);
        let shown = texts(&shapes);
        assert!(
            shown.iter().any(|text| text == "sim (TRUE)"),
            "shown: {shown:?}"
        );
        assert!(shown.iter().any(|text| text == "Q0.1"), "shown: {shown:?}");
        Ok(())
    }

    #[test]
    fn overlapping_errors_on_one_line_keep_each_span_and_order() -> TestResult {
        let ctx = Context::default();
        style::configure(&ctx);
        let mut source = "x := 1 + ;".to_owned();
        let diagnostics = vec![
            StDiagnostic::error(1, 10, "operando ausente"),
            StDiagnostic::error(1, 1, "variável não declarada"),
            StDiagnostic::warning(1, 10, "expressão vazia"),
        ];
        let raw = viewport(700.0, 300.0);
        let mut result = None;
        let mut output = ctx.run_ui(raw, |ui| {
            result = Some(
                StEditor::new(&mut source)
                    .id_salt("overlap_test")
                    .desired_rows(4)
                    .diagnostics(&diagnostics)
                    .show(ui),
            );
        });
        output.textures_delta.clear();
        let edition = result.ok_or("editor output")?;
        assert_eq!(edition.diagnostic_spans.len(), 3);
        let first = edition.diagnostic_spans[0];
        let second = edition.diagnostic_spans[1];
        let third = edition.diagnostic_spans[2];
        assert!(second.left() < first.left());
        assert!((first.left() - third.left()).abs() < 0.1);
        assert!((first.top() - third.top()).abs() < 0.1);
        // Same line: error marker wins over the warning colour.
        let palette = StPalette::from_palette(style::LIGHT);
        let drawn = circles(&output.shapes);
        assert!(drawn.contains(&palette.error));
        assert!(!drawn.contains(&palette.warning));
        Ok(())
    }
}
