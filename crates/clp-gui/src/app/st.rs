//! Structured Text tab: live compilation, diagnostics and the shared project source.
use super::*;
use crate::st_editor::{
    StDiagnostic, StEditor, StMonitor, StMonitorLine, StMonitorToken, StSeverity,
};
use clp_scenario::{PouBody, PouOrigin};

/// Which ST source buffer the editor tab shows: the Main ST source
/// (`Project.st`, shown as `Main`/`Main_ST` in the POU tree) or a user POU's
/// Structured Text body (`PouBody::St`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum StTarget {
    #[default]
    Main,
    Pou(String),
}

impl StTarget {
    fn origin(&self) -> PouOrigin {
        match self {
            Self::Main => PouOrigin::Main,
            Self::Pou(name) => PouOrigin::Pou(name.clone()),
        }
    }
}

#[derive(Clone)]
struct StMonitorRef {
    name: String,
    line: u32,
    column: u32,
    length: u32,
    address: Address,
}

/// Resolved ST references reused across frames; values themselves are always read fresh from the
/// snapshot, so monitoring never compiles or scans the PLC during rendering.
pub(super) struct StMonitorCache {
    revision: u64,
    source_hash: u64,
    tokens: Vec<clp_st::Token>,
    refs: Vec<StMonitorRef>,
}

#[derive(Clone, Copy)]
enum EvalValue {
    Bool(bool),
    Int(i64),
    Real(f64),
    Time(u64),
}

impl EvalValue {
    fn from_value(value: Value) -> Self {
        match value {
            Value::Bool(flag) => Self::Bool(flag),
            Value::Int(value) => Self::Int(i64::from(value)),
            Value::DInt(value) => Self::Int(i64::from(value)),
            Value::Real(value) => Self::Real(f64::from(value)),
            Value::Time(value) => Self::Time(value),
        }
    }

    fn as_number(self) -> Option<f64> {
        match self {
            Self::Int(value) => Some(value as f64),
            Self::Real(value) => Some(value),
            _ => None,
        }
    }
}

fn numeric_binary(left: EvalValue, right: EvalValue, operator: &str) -> Option<EvalValue> {
    match (left, right) {
        (EvalValue::Int(a), EvalValue::Int(b)) => match operator {
            "+" => a.checked_add(b).map(EvalValue::Int),
            "-" => a.checked_sub(b).map(EvalValue::Int),
            "*" => a.checked_mul(b).map(EvalValue::Int),
            "/" if b != 0 => Some(EvalValue::Int(a / b)),
            "MOD" if b != 0 => Some(EvalValue::Int(a % b)),
            _ => None,
        },
        _ => {
            let a = left.as_number()?;
            let b = right.as_number()?;
            match operator {
                "+" => Some(EvalValue::Real(a + b)),
                "-" => Some(EvalValue::Real(a - b)),
                "*" => Some(EvalValue::Real(a * b)),
                "/" if b != 0.0 => Some(EvalValue::Real(a / b)),
                _ => None,
            }
        }
    }
}

fn compare_values(left: EvalValue, right: EvalValue, operator: &str) -> Option<bool> {
    let ordering = match (left, right) {
        (EvalValue::Bool(a), EvalValue::Bool(b)) => match operator {
            "=" => return Some(a == b),
            "<>" => return Some(a != b),
            _ => return None,
        },
        (EvalValue::Int(a), EvalValue::Int(b)) => a.partial_cmp(&b)?,
        (EvalValue::Time(a), EvalValue::Time(b)) => a.partial_cmp(&b)?,
        (a, b) => a.as_number()?.partial_cmp(&b.as_number()?)?,
    };
    Some(match operator {
        "=" => ordering.is_eq(),
        "<>" => ordering.is_ne(),
        "<" => ordering.is_lt(),
        "<=" => ordering.is_le(),
        ">" => ordering.is_gt(),
        ">=" => ordering.is_ge(),
        _ => return None,
    })
}

impl Workbench {
    fn st_target_source(project: &Project, target: &StTarget) -> Option<String> {
        match target {
            StTarget::Main => Some(project.st.clone().unwrap_or_default()),
            StTarget::Pou(name) => project.pous.iter().find_map(|pou| {
                if pou.name != *name {
                    return None;
                }
                match &pou.body {
                    PouBody::St(source) => Some(source.clone()),
                    PouBody::Ladder(_) => None,
                }
            }),
        }
    }

    fn st_source_key(&self) -> (u64, u64) {
        (
            self.editor.revision,
            super::diagnostics::source_hash(&self.st_source),
        )
    }

    /// Reloads the active ST buffer (Main or the selected POU body) from the
    /// project after undo/redo, open or target change, so the tab never shows
    /// a stale draft. Falls back to Main when the target POU no longer exists
    /// or its body is not ST.
    pub(super) fn sync_st_from_project(&mut self) {
        if let Some(source) = Self::st_target_source(&self.editor.project, &self.st_target) {
            self.st_source = source;
        } else {
            self.st_target = StTarget::Main;
            self.st_source = self.editor.project.st.clone().unwrap_or_default();
        }
        self.st_monitor_cache = None;
        self.refresh_st_diagnostics();
    }

    /// Recomputes POU, interface and ST diagnostics with their origins and
    /// keeps only the active buffer's entries for the inline editor and tab
    /// list. The same project compile feeds the global diagnostics panel.
    pub(super) fn refresh_st_diagnostics(&mut self) {
        let origin = self.st_target.origin();
        self.st_diagnostics = self
            .editor
            .project
            .diagnose_pous_and_st()
            .into_iter()
            .filter(|diagnostic| diagnostic.origin == origin)
            .map(|diagnostic| match diagnostic.severity {
                clp_ladder::Severity::Error => {
                    StDiagnostic::error(diagnostic.line, diagnostic.col, diagnostic.msg)
                }
                clp_ladder::Severity::Warning => {
                    StDiagnostic::warning(diagnostic.line, diagnostic.col, diagnostic.msg)
                }
            })
            .collect();
        self.st_diag_key = Some(self.st_source_key());
    }

    /// Applies the edited ST buffer to the project (one undo step) and refreshes
    /// diagnostics and simulation staleness. Writes `Project.st` for Main or
    /// the selected POU's `PouBody::St` body.
    pub(super) fn apply_st_edit(&mut self) {
        let source = self.st_source.clone();
        let target = self.st_target.clone();
        self.editor.change(move |project, _| match target {
            StTarget::Main => {
                project.st = if source.trim().is_empty() {
                    None
                } else {
                    Some(source)
                };
            }
            StTarget::Pou(name) => {
                if let Some(pou) = project.pous.iter_mut().find(|pou| pou.name == name)
                    && matches!(pou.body, PouBody::St(_))
                {
                    pou.body = PouBody::St(source);
                }
            }
        });
        self.refresh_st_diagnostics();
        self.refresh_diagnostics_now();
        self.edited();
    }

    fn select_st_target(&mut self, target: StTarget) -> bool {
        if !self.commit_text() {
            return false;
        }
        self.st_target = target;
        self.page = Page::St;
        self.st_diag_key = None;
        self.sync_st_from_project();
        true
    }

    /// Opens the Main ST source (`Project.st`) in the Structured Text tab.
    pub(super) fn open_st_main(&mut self) {
        if self.select_st_target(StTarget::Main) {
            self.refresh_diagnostics_now();
        }
    }

    /// Opens a user POU's Structured Text body in the Structured Text tab.
    /// Returns false when the POU does not exist or its body is Ladder.
    pub(super) fn open_st_pou(&mut self, name: &str) -> bool {
        let has_st_body = self
            .editor
            .project
            .pous
            .iter()
            .any(|pou| pou.name == name && matches!(pou.body, PouBody::St(_)));
        if !has_st_body || !self.select_st_target(StTarget::Pou(name.to_owned())) {
            return false;
        }
        self.refresh_diagnostics_now();
        true
    }

    /// Switches the central editor tab, committing a pending Ladder text draft.
    /// Entering the ST tab from another page always shows the Main ST source;
    /// POU bodies are opened explicitly with [`Self::open_st_pou`].
    pub(super) fn switch_page(&mut self, page: Page) -> bool {
        if self.page == page || !self.commit_text() {
            return false;
        }
        self.page = page;
        if page == Page::St {
            self.st_target = StTarget::Main;
            self.st_diag_key = None;
            self.sync_st_from_project();
            self.refresh_diagnostics_now();
        } else {
            self.source = formatted_program(&self.editor.project);
        }
        true
    }

    fn st_monitor_snapshot(&self) -> Option<&Snapshot> {
        self.inspected_snapshot()
            .or_else(|| self.timeline.back().map(|entry| &entry.snapshot))
    }

    fn st_field_address(base: Address, field: &str) -> Option<Address> {
        let field = field.to_ascii_uppercase();
        match base.area {
            Area::TimerQ => match field.as_str() {
                "Q" | "QU" | "DN" => Some(Address::new(Area::TimerQ, base.index)),
                "ET" | "ACC" => Some(Address::new(Area::TimerEt, base.index)),
                "PT" | "PRE" => Some(Address::new(Area::TimerPt, base.index)),
                "IN" | "EN" => Some(Address::new(Area::TimerIn, base.index)),
                _ => None,
            },
            Area::CounterQ => match field.as_str() {
                "Q" | "QU" => Some(Address::new(Area::CounterQ, base.index)),
                "CV" => Some(Address::new(Area::CounterCv, base.index)),
                "QD" => Some(Address::new(Area::CounterDown, base.index)),
                _ => None,
            },
            Area::Marker | Area::Output if field == "Q" => Some(base),
            _ => None,
        }
    }

    fn resolve_st_monitor_address(&self, token: &str, snapshot: &Snapshot) -> Option<Address> {
        if let Some(&address) = self.sim.st_bindings.get(token) {
            return Some(address);
        }
        if let Some((base, field)) = token.split_once('.')
            && let Some(&address) = self.sim.st_bindings.get(base)
            && let Some(mapped) = Self::st_field_address(address, field)
        {
            return Some(mapped);
        }
        if let Ok(address) = self.sim.profile.address(token) {
            return Some(address);
        }
        if let Some((instance, bit)) = self.sim.profile.timer_bit(token) {
            return match bit {
                clp_profiles::TimerBit::Enable => Some(Address::new(Area::TimerIn, instance.index)),
                clp_profiles::TimerBit::Done => Some(Address::new(Area::TimerQ, instance.index)),
                clp_profiles::TimerBit::Timing => None,
            };
        }
        clp_ladder::resolve_typed_with_index(
            &self.sim.profile,
            &self.sim.tags,
            &self.sim.udts,
            token,
            &|address| snapshot.read(address),
        )
        .ok()
    }

    fn ensure_st_monitor_cache(&mut self) {
        let source_hash = super::diagnostics::source_hash(&self.st_source);
        if self.st_monitor_cache.as_ref().is_some_and(|cache| {
            cache.revision == self.editor.revision && cache.source_hash == source_hash
        }) {
            return;
        }
        let (tokens, refs) = {
            let snapshot = self.st_monitor_snapshot();
            let tokens: Vec<clp_st::Token> = clp_st::tokenize(&self.st_source)
                .into_iter()
                .filter(|token| token.kind != clp_st::TokenKind::Comment)
                .collect();
            let mut refs = Vec::new();
            if let Some(snapshot) = snapshot {
                let mut resolved: BTreeMap<String, Option<Address>> = BTreeMap::new();
                for (index, token) in tokens.iter().enumerate() {
                    if token.kind != clp_st::TokenKind::Identifier {
                        continue;
                    }
                    let Some(text) = self.st_source.get(token.start..token.end) else {
                        continue;
                    };
                    let next = tokens.get(index + 1);
                    let prev = index.checked_sub(1).and_then(|i| tokens.get(i));
                    let names_argument = next.is_some_and(|next| {
                        next.kind == clp_st::TokenKind::Operator
                            && self
                                .st_source
                                .get(next.start..next.end)
                                .is_some_and(|op| op == ":=" || op == "=>")
                    }) && prev.is_some_and(|prev| {
                        prev.kind == clp_st::TokenKind::Punctuation
                            && self
                                .st_source
                                .get(prev.start..prev.end)
                                .is_some_and(|text| text == "(" || text == ",")
                    });
                    if names_argument {
                        continue;
                    }
                    let address = *resolved
                        .entry(text.to_owned())
                        .or_insert_with(|| self.resolve_st_monitor_address(text, snapshot));
                    let Some(address) = address else {
                        continue;
                    };
                    if snapshot.read(address).is_err() {
                        continue;
                    }
                    refs.push(StMonitorRef {
                        name: text.to_owned(),
                        line: token.line,
                        column: token.col,
                        length: text.chars().count() as u32,
                        address,
                    });
                }
            }
            (tokens, refs)
        };
        self.st_monitor_cache = Some(StMonitorCache {
            revision: self.editor.revision,
            source_hash,
            tokens,
            refs,
        });
    }

    fn st_value_text(value: Value) -> String {
        match value {
            Value::Bool(true) => "TRUE".into(),
            Value::Bool(false) => "FALSE".into(),
            _ => crate::style::display(value),
        }
    }

    fn eval_condition(
        tokens: &[clp_st::Token],
        source: &str,
        values: &BTreeMap<(u32, u32), Value>,
    ) -> Option<bool> {
        struct Eval<'a> {
            tokens: &'a [clp_st::Token],
            source: &'a str,
            values: &'a BTreeMap<(u32, u32), Value>,
            pos: usize,
        }
        impl Eval<'_> {
            fn text(&self, token: &clp_st::Token) -> &str {
                self.source.get(token.start..token.end).unwrap_or("")
            }
            fn peek(&self) -> Option<&clp_st::Token> {
                self.tokens.get(self.pos)
            }
            fn eat_word(&mut self, word: &str) -> bool {
                if self.peek().is_some_and(|token| {
                    token.kind == clp_st::TokenKind::Keyword
                        && self.text(token).eq_ignore_ascii_case(word)
                }) {
                    self.pos += 1;
                    true
                } else {
                    false
                }
            }
            fn eat_operator(&mut self, operator: &str) -> bool {
                if self.peek().is_some_and(|token| {
                    token.kind == clp_st::TokenKind::Operator && self.text(token) == operator
                }) {
                    self.pos += 1;
                    true
                } else {
                    false
                }
            }
            fn eat_punct(&mut self, punct: &str) -> bool {
                if self.peek().is_some_and(|token| {
                    token.kind == clp_st::TokenKind::Punctuation && self.text(token) == punct
                }) {
                    self.pos += 1;
                    true
                } else {
                    false
                }
            }
            fn or(&mut self) -> Option<EvalValue> {
                let mut value = self.xor()?;
                while self.eat_word("OR") {
                    let right = self.xor()?;
                    match (value, right) {
                        (EvalValue::Bool(a), EvalValue::Bool(b)) => value = EvalValue::Bool(a || b),
                        _ => return None,
                    }
                }
                Some(value)
            }
            fn xor(&mut self) -> Option<EvalValue> {
                let mut value = self.and()?;
                while self.eat_word("XOR") {
                    let right = self.and()?;
                    match (value, right) {
                        (EvalValue::Bool(a), EvalValue::Bool(b)) => value = EvalValue::Bool(a ^ b),
                        _ => return None,
                    }
                }
                Some(value)
            }
            fn and(&mut self) -> Option<EvalValue> {
                let mut value = self.compare()?;
                while self.eat_word("AND") {
                    let right = self.compare()?;
                    match (value, right) {
                        (EvalValue::Bool(a), EvalValue::Bool(b)) => value = EvalValue::Bool(a && b),
                        _ => return None,
                    }
                }
                Some(value)
            }
            fn compare(&mut self) -> Option<EvalValue> {
                let left = self.additive()?;
                for operator in ["=", "<>", "<=", ">=", "<", ">"] {
                    if self.eat_operator(operator) {
                        let right = self.additive()?;
                        return compare_values(left, right, operator).map(EvalValue::Bool);
                    }
                }
                Some(left)
            }
            fn additive(&mut self) -> Option<EvalValue> {
                let mut value = self.multiplicative()?;
                loop {
                    let operator = if self.eat_operator("+") {
                        "+"
                    } else if self.eat_operator("-") {
                        "-"
                    } else {
                        break;
                    };
                    let right = self.multiplicative()?;
                    value = numeric_binary(value, right, operator)?;
                }
                Some(value)
            }
            fn multiplicative(&mut self) -> Option<EvalValue> {
                let mut value = self.unary()?;
                loop {
                    let operator = if self.eat_operator("*") {
                        "*"
                    } else if self.eat_operator("/") {
                        "/"
                    } else if self.eat_word("MOD") {
                        "MOD"
                    } else {
                        break;
                    };
                    let right = self.unary()?;
                    value = numeric_binary(value, right, operator)?;
                }
                Some(value)
            }
            fn unary(&mut self) -> Option<EvalValue> {
                if self.eat_word("NOT") {
                    return match self.unary()? {
                        EvalValue::Bool(value) => Some(EvalValue::Bool(!value)),
                        _ => None,
                    };
                }
                if self.eat_operator("-") {
                    return match self.unary()? {
                        EvalValue::Int(value) => Some(EvalValue::Int(value.checked_neg()?)),
                        EvalValue::Real(value) => Some(EvalValue::Real(-value)),
                        _ => None,
                    };
                }
                if self.eat_operator("+") {
                    return match self.unary()? {
                        value @ (EvalValue::Int(_) | EvalValue::Real(_)) => Some(value),
                        _ => None,
                    };
                }
                self.primary()
            }
            fn primary(&mut self) -> Option<EvalValue> {
                if self.eat_punct("(") {
                    let value = self.or()?;
                    if !self.eat_punct(")") {
                        return None;
                    }
                    return Some(value);
                }
                let token = *self.peek()?;
                let text = self.text(&token).to_owned();
                let value = match token.kind {
                    clp_st::TokenKind::Boolean | clp_st::TokenKind::Keyword => {
                        if text.eq_ignore_ascii_case("TRUE") {
                            EvalValue::Bool(true)
                        } else if text.eq_ignore_ascii_case("FALSE") {
                            EvalValue::Bool(false)
                        } else {
                            return None;
                        }
                    }
                    clp_st::TokenKind::Number => {
                        let clean = text.replace('_', "");
                        if let Ok(value) = clean.parse::<i64>() {
                            EvalValue::Int(value)
                        } else {
                            EvalValue::Real(clean.parse::<f64>().ok()?)
                        }
                    }
                    clp_st::TokenKind::Real => {
                        EvalValue::Real(text.replace('_', "").parse::<f64>().ok()?)
                    }
                    clp_st::TokenKind::TypedLiteral => {
                        EvalValue::from_value(clp_ladder::literal(&text)?)
                    }
                    clp_st::TokenKind::Identifier => {
                        EvalValue::from_value(*self.values.get(&(token.line, token.col))?)
                    }
                    _ => return None,
                };
                self.pos += 1;
                Some(value)
            }
        }
        let mut eval = Eval {
            tokens,
            source,
            values,
            pos: 0,
        };
        let value = eval.or()?;
        if eval.pos != tokens.len() {
            return None;
        }
        match value {
            EvalValue::Bool(flag) => Some(flag),
            _ => None,
        }
    }

    fn st_monitor_lines(
        &self,
        token_values: &[StMonitorToken],
        by_pos: &BTreeMap<(u32, u32), usize>,
        raw_values: &BTreeMap<(u32, u32), Value>,
    ) -> Vec<StMonitorLine> {
        let Some(cache) = &self.st_monitor_cache else {
            return Vec::new();
        };
        let tokens = &cache.tokens;
        let source = self.st_source.as_str();
        let text_of = |token: &clp_st::Token| source.get(token.start..token.end).unwrap_or("");
        let mut lines: BTreeMap<u32, StMonitorLine> = BTreeMap::new();
        let mut push_line = |line: u32, text: String, boolean: Option<bool>, forced: bool| {
            lines
                .entry(line)
                .and_modify(|existing| {
                    if !existing.text.is_empty() {
                        existing.text.push_str(" · ");
                    }
                    existing.text.push_str(&text);
                    if existing.boolean != boolean {
                        existing.boolean = None;
                    }
                    existing.forced |= forced;
                })
                .or_insert(StMonitorLine {
                    line,
                    text,
                    boolean,
                    forced,
                });
        };
        let forced_in = |range: &[clp_st::Token]| {
            range.iter().any(|token| {
                by_pos
                    .get(&(token.line, token.col))
                    .is_some_and(|&index| token_values[index].forced.is_some())
            })
        };
        for (index, token) in tokens.iter().enumerate() {
            if token.kind != clp_st::TokenKind::Identifier {
                continue;
            }
            let Some(next) = tokens.get(index + 1) else {
                continue;
            };
            if next.kind != clp_st::TokenKind::Operator || text_of(next) != ":=" {
                continue;
            }
            let prev = index.checked_sub(1).and_then(|i| tokens.get(i));
            if prev.is_some_and(|prev| {
                prev.kind == clp_st::TokenKind::Punctuation && matches!(text_of(prev), "(" | ",")
            }) {
                continue;
            }
            let Some(&value_index) = by_pos.get(&(token.line, token.col)) else {
                continue;
            };
            let value = &token_values[value_index];
            let text = format!("{} = {}", text_of(token), value.value);
            push_line(token.line, text, value.boolean, value.forced.is_some());
        }
        let mut index = 0usize;
        while index < tokens.len() {
            let token = tokens[index];
            if token.kind != clp_st::TokenKind::Keyword {
                index += 1;
                continue;
            }
            let keyword = text_of(&token).to_ascii_uppercase();
            if !matches!(keyword.as_str(), "IF" | "ELSIF" | "CASE") {
                index += 1;
                continue;
            }
            let end_keyword = if keyword == "CASE" { "OF" } else { "THEN" };
            let mut depth = 0i32;
            let mut end = None;
            let mut cursor = index + 1;
            while cursor < tokens.len() {
                let current = &tokens[cursor];
                let current_text = text_of(current);
                if current.kind == clp_st::TokenKind::Punctuation {
                    match current_text {
                        "(" => depth += 1,
                        ")" => depth -= 1,
                        _ => {}
                    }
                }
                if depth <= 0
                    && current.kind == clp_st::TokenKind::Keyword
                    && current_text.eq_ignore_ascii_case(end_keyword)
                {
                    end = Some(cursor);
                    break;
                }
                cursor += 1;
            }
            let Some(end) = end else {
                index += 1;
                continue;
            };
            let cond = &tokens[index + 1..end];
            let evaluated = if keyword == "CASE" {
                None
            } else {
                Self::eval_condition(cond, source, raw_values)
            };
            if let Some(flag) = evaluated {
                push_line(
                    token.line,
                    format!("{keyword} = {}", if flag { "TRUE" } else { "FALSE" }),
                    Some(flag),
                    forced_in(cond),
                );
            } else {
                let mut parts: Vec<String> = Vec::new();
                let mut forced = false;
                let mut boolean = None;
                let mut mixed = false;
                for part in cond {
                    if part.kind != clp_st::TokenKind::Identifier {
                        continue;
                    }
                    let Some(&value_index) = by_pos.get(&(part.line, part.col)) else {
                        continue;
                    };
                    let value = &token_values[value_index];
                    let piece = format!("{} = {}", text_of(part), value.value);
                    if !parts.contains(&piece) {
                        parts.push(piece);
                    }
                    forced |= value.forced.is_some();
                    match value.boolean {
                        Some(flag) => match boolean {
                            None => boolean = Some(flag),
                            Some(old) if old != flag => mixed = true,
                            _ => {}
                        },
                        None => mixed = true,
                    }
                }
                if !parts.is_empty() {
                    let prefix = if keyword == "CASE" { "CASE " } else { "" };
                    push_line(
                        token.line,
                        format!("{prefix}{}", parts.join(" · ")),
                        if mixed { None } else { boolean },
                        forced,
                    );
                }
            }
            index = end + 1;
        }
        lines.into_values().collect()
    }

    fn build_st_monitor(&self, snapshot: &Snapshot) -> StMonitor {
        let mut tokens = Vec::new();
        let mut by_pos: BTreeMap<(u32, u32), usize> = BTreeMap::new();
        let mut raw_values: BTreeMap<(u32, u32), Value> = BTreeMap::new();
        if let Some(cache) = &self.st_monitor_cache {
            for entry in &cache.refs {
                let Ok(value) = snapshot.read(entry.address) else {
                    continue;
                };
                let forced = snapshot.forced(entry.address).map(Self::st_value_text);
                let index = tokens.len();
                tokens.push(StMonitorToken {
                    line: entry.line,
                    column: entry.column,
                    length: entry.length,
                    name: entry.name.clone(),
                    address: self.sim.label(entry.address),
                    value: Self::st_value_text(value),
                    boolean: match value {
                        Value::Bool(flag) => Some(flag),
                        _ => None,
                    },
                    forced,
                });
                by_pos.insert((entry.line, entry.column), index);
                raw_values.insert((entry.line, entry.column), value);
            }
        }
        let lines = if self.st_show_values && !tokens.is_empty() {
            self.st_monitor_lines(&tokens, &by_pos, &raw_values)
        } else {
            Vec::new()
        };
        StMonitor { tokens, lines }
    }

    fn st_monitor_view(&mut self) -> Option<StMonitor> {
        // Live monitoring resolves names against the Main ST bindings; POU
        // bodies keep diagnostics only for now.
        if self.st_target != StTarget::Main {
            return None;
        }
        if self.sim.plc.mode() != Mode::Run || self.compiled != Some(self.editor.revision) {
            return None;
        }
        let active = self
            .st_monitor_snapshot()
            .is_some_and(|snapshot| snapshot.mode() == Mode::Run);
        if !active {
            return None;
        }
        self.ensure_st_monitor_cache();
        let snapshot = self.st_monitor_snapshot()?;
        Some(self.build_st_monitor(snapshot))
    }

    pub(super) fn st_page(&mut self, ui: &mut Ui) {
        let key = self.st_source_key();
        if self.st_diag_key != Some(key) {
            self.refresh_st_diagnostics();
        }
        let p = palette(ui);
        let target = self.st_target.clone();
        let mut back_to_main = false;
        let errors = self
            .st_diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity == StSeverity::Error)
            .count();
        let warnings = self.st_diagnostics.len().saturating_sub(errors);
        Frame::NONE
            .fill(p.surface)
            .inner_margin(Margin::symmetric(14, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (text, color) = if errors > 0 {
                        (format!("{errors} erro(s) de compilação"), p.red)
                    } else if warnings > 0 {
                        (format!("Compila com {warnings} aviso(s)"), p.amber)
                    } else {
                        ("Compila ao editar · sem erros".to_owned(), p.live)
                    };
                    ui.label(label(text, 13.0, color));
                    match &target {
                        StTarget::Main => {
                            ui.label(
                                RichText::new(
                                    "O programa roda no mesmo scan do Ladder (Ladder e depois ST).",
                                )
                                .size(12.0)
                                .color(p.sub),
                            );
                        }
                        StTarget::Pou(name) => {
                            ui.label(
                                RichText::new(format!(
                                    "POU {name} · corpo em Texto Estruturado"
                                ))
                                .size(12.0)
                                .color(p.amber),
                            );
                            if ui
                                .small_button("Voltar ao Main ST")
                                .on_hover_text("Abrir o fonte ST do programa principal")
                                .clicked()
                            {
                                back_to_main = true;
                            }
                        }
                    }
                    let running = self.sim.plc.mode() == Mode::Run
                        && self.compiled == Some(self.editor.revision);
                    let toggle = ui
                        .add_enabled_ui(running && target == StTarget::Main, |ui| {
                            ui.selectable_label(self.st_show_values, "Valores")
                                .on_hover_text(
                                    "Mostrar o valor efetivo ao lado de cada atribuição e condição em RUN",
                                )
                        })
                        .inner;
                    if toggle.clicked() {
                        self.st_show_values = !self.st_show_values;
                    }
                });
            });
        if back_to_main {
            self.open_st_main();
            return;
        }
        if !self.st_diagnostics.is_empty() {
            Frame::NONE
                .fill(p.pale)
                .inner_margin(Margin::symmetric(10, 4))
                .show(ui, |ui| {
                    ScrollArea::vertical()
                        .id_salt("st_diagnostics")
                        .max_height(104.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for diagnostic in &self.st_diagnostics {
                                let (tag, color) = match diagnostic.severity {
                                    StSeverity::Error => ("Erro", p.red),
                                    StSeverity::Warning => ("Aviso", p.amber),
                                };
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    ui.label(label(tag, 12.0, color));
                                    ui.label(
                                        RichText::new(format!(
                                            "Linha {}, coluna {}",
                                            diagnostic.line, diagnostic.column
                                        ))
                                        .monospace()
                                        .size(11.5)
                                        .color(p.sub),
                                    );
                                    ui.label(
                                        RichText::new(&diagnostic.message).size(12.5).color(p.ink),
                                    );
                                });
                            }
                        });
                });
        }
        let monitor = self.st_monitor_view();
        let diagnostics = self.st_diagnostics.clone();
        let mut source = std::mem::take(&mut self.st_source);
        let mut editor = StEditor::new(&mut source)
            .id_salt("project_st")
            .desired_rows(24)
            .diagnostics(&diagnostics);
        if let Some(monitor) = monitor.as_ref() {
            editor = editor.monitor(monitor);
        }
        if let Some(line) = self.st_jump_line.take() {
            editor = editor.jump_to_line(line);
        }
        let output = editor.show(ui);
        self.st_source = source;
        if output.changed {
            self.apply_st_edit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clp_core::{Address, Area, Value};
    use clp_scenario::Project;
    use eframe::egui::{Context, RawInput, Rect, pos2, vec2};
    use std::error::Error;

    type TestResult = Result<(), Box<dyn Error>>;

    fn render(app: &mut Workbench, ctx: &Context) -> Vec<eframe::egui::epaint::ClippedShape> {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 880.0))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| app.show(ui));
        output.textures_delta.clear();
        output.shapes
    }

    fn has_text(shapes: &[eframe::egui::epaint::ClippedShape], needle: &str) -> bool {
        shapes
            .iter()
            .any(|item| matches!(&item.shape, eframe::egui::Shape::Text(t) if t.galley.text().contains(needle)))
    }

    fn project_with_st(st: Option<&str>) -> Result<Project, Box<dyn Error>> {
        let mut project = Project::free("ST na GUI", "siemens")?;
        project.program = "NO(I0.0) COIL(Q0.0)".parse()?;
        project.st = st.map(str::to_owned);
        Ok(project)
    }

    #[test]
    fn st_tab_compiles_on_edit_shows_line_column_and_runs_like_ladder() -> TestResult {
        let project = project_with_st(None)?;
        let mut app = Workbench::new(project)?;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        for _ in 0..2 {
            render(&mut app, &ctx);
        }
        assert!(app.switch_page(Page::St));
        let shapes = render(&mut app, &ctx);
        assert!(has_text(&shapes, "Texto Estruturado"));
        assert!(has_text(&shapes, "sem erros"));

        // Editing compiles immediately and reports line/column both in the tab
        // and in the global diagnostics panel.
        app.st_source = "VAR X : INT; END_VAR\nX := ;".into();
        app.apply_st_edit();
        assert_eq!(
            app.editor.project.st.as_deref(),
            Some(app.st_source.as_str())
        );
        assert_eq!(app.st_diagnostics.len(), 1);
        assert_eq!(app.st_diagnostics[0].line, 2);
        assert!(app.st_diagnostics[0].column > 1);
        let shapes = render(&mut app, &ctx);
        assert!(has_text(&shapes, "Linha 2, coluna"));
        assert!(has_text(&shapes, "erro(s) de compilação"));
        let (errors, _) = app.diagnostic_counts();
        assert!(errors >= 1, "diagnostics panel must count the ST error");
        assert!(app.diagnostics.has_st_issue_at(2));
        // Online edit: an invalid ST draft never stops a running PLC; it stays on
        // the last valid program and logs the rejection once.
        let running_revision = app.editor.revision;
        assert_eq!(app.sim.plc.mode(), Mode::Run);
        assert!(app.playing);
        assert_ne!(app.compiled, Some(running_revision));
        assert_eq!(app.edit_rejected, Some(running_revision));
        assert!(
            app.logs.iter().any(|entry| entry
                .text
                .contains("o CLP continua com o último programa válido")),
            "expected invalid draft log"
        );
        app.sim
            .input(Address::new(Area::Input, 0), Value::Bool(true))?;
        app.sim
            .input(Address::new(Area::Input, 1), Value::Bool(false))?;
        app.scan(false);
        assert_eq!(
            app.sim.plc.memory.read(Address::new(Area::Output, 0))?,
            Value::Bool(true)
        );
        assert_eq!(
            app.sim.plc.memory.read(Address::new(Area::Output, 1))?,
            Value::Bool(false),
            "the old valid program keeps running"
        );
        let scans = app.sim.plc.clock.scans;

        // Fixing the text clears diagnostics and swaps Ladder + ST online,
        // between two scans, without resetting the clock or stopping the run.
        app.st_source = "VAR X : BOOL; END_VAR\nX := I0.1;\nQ0.1 := Q0.0;".into();
        app.apply_st_edit();
        assert!(app.st_diagnostics.is_empty());
        assert_eq!(app.compiled, Some(app.editor.revision));
        assert_eq!(app.sim.plc.mode(), Mode::Run);
        assert!(app.playing, "valid ST edit stays in RUN via online edit");
        assert_eq!(app.sim.plc.clock.scans, scans, "hot-swap keeps the clock");
        assert!(
            app.logs
                .iter()
                .any(|entry| entry.text.contains("Programa atualizado em RUN"))
        );
        let shapes = render(&mut app, &ctx);
        assert!(has_text(&shapes, "sem erros"));
        app.scan(false);
        assert_eq!(app.sim.plc.clock.scans, scans + 1);
        assert_eq!(
            app.sim.plc.memory.read(Address::new(Area::Output, 0))?,
            Value::Bool(true)
        );
        assert_eq!(
            app.sim.plc.memory.read(Address::new(Area::Output, 1))?,
            Value::Bool(true),
            "the swapped ST program runs in the same scan as Ladder"
        );

        // STOP and RUN behave like Ladder.
        app.mode(Mode::Stop);
        assert_eq!(app.sim.plc.mode(), Mode::Stop);
        app.mode(Mode::Run);
        assert_eq!(app.sim.plc.mode(), Mode::Run);
        Ok(())
    }

    #[test]
    fn undo_redo_outside_st_tab_resyncs_source_diagnostics_and_run() -> TestResult {
        let project = project_with_st(Some("Q0.1 := Q0.0;"))?;
        let mut app = Workbench::new(project)?;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        for _ in 0..2 {
            render(&mut app, &ctx);
        }
        let initial = app.editor.revision;
        assert_eq!(app.sim.plc.mode(), Mode::Run);
        app.sim
            .input(Address::new(Area::Input, 0), Value::Bool(true))?;
        app.sim
            .input(Address::new(Area::Input, 1), Value::Bool(false))?;
        assert!(app.switch_page(Page::St));
        render(&mut app, &ctx);

        // History: A (valid, initial) -> B (invalid draft, rejected) -> C (valid, online swap).
        app.st_source = "Q0.2 := ;".into();
        app.apply_st_edit();
        let broken = app.editor.revision;
        assert_eq!(app.st_diagnostics.len(), 1);
        assert_eq!(app.sim.plc.mode(), Mode::Run);
        app.st_source = "Q0.1 := Q0.0;\nQ0.2 := Q0.1;".into();
        app.apply_st_edit();
        let good = app.editor.revision;
        assert!(app.st_diagnostics.is_empty());
        assert_eq!(app.compiled, Some(good));
        assert_eq!(app.sim.plc.mode(), Mode::Run);
        app.scan(false);
        assert_eq!(
            app.sim.plc.memory.read(Address::new(Area::Output, 1))?,
            Value::Bool(true)
        );

        // Undo from the Ladder tab restores the invalid draft in project.st:
        // the ST buffer, diagnostics and compiler verdict must follow it, and
        // the running PLC must keep the last valid program instead of dropping.
        assert!(app.switch_page(Page::Ladder));
        app.execute_command(&ctx, palette::CommandAction::Undo);
        assert!(app.page == Page::Ladder);
        assert_eq!(app.editor.revision, broken);
        assert_eq!(app.editor.project.st.as_deref(), Some("Q0.2 := ;"));
        assert_eq!(app.st_source, "Q0.2 := ;");
        assert_eq!(app.st_diagnostics.len(), 1);
        assert_eq!(app.st_diagnostics[0].line, 1);
        assert!(!app.program_compiles());
        assert!(app.diagnostics.has_st_issue_at(1));
        render(&mut app, &ctx);
        assert_eq!(app.sim.plc.mode(), Mode::Run);
        assert_eq!(app.compiled, Some(good));
        app.scan(false);
        assert_eq!(
            app.sim.plc.memory.read(Address::new(Area::Output, 1))?,
            Value::Bool(true),
            "the last valid ST program keeps running after undo to an invalid draft"
        );

        // Redo restores C and clears the ST diagnostics everywhere.
        app.execute_command(&ctx, palette::CommandAction::Redo);
        assert_eq!(app.editor.revision, good);
        assert_eq!(
            app.editor.project.st.as_deref(),
            Some("Q0.1 := Q0.0;\nQ0.2 := Q0.1;")
        );
        assert_eq!(app.st_source, "Q0.1 := Q0.0;\nQ0.2 := Q0.1;");
        assert!(app.st_diagnostics.is_empty());
        assert!(app.program_compiles());
        assert!(!app.diagnostics.has_st_issue_at(1));

        // Undo through the invalid draft back to A: a valid restored draft
        // swaps online in RUN again and the diagnostics panel stays clean.
        app.execute_command(&ctx, palette::CommandAction::Undo);
        assert_eq!(app.editor.revision, broken);
        assert_eq!(app.st_source, "Q0.2 := ;");
        app.execute_command(&ctx, palette::CommandAction::Undo);
        assert_eq!(app.editor.revision, initial);
        assert_eq!(app.editor.project.st.as_deref(), Some("Q0.1 := Q0.0;"));
        assert_eq!(app.st_source, "Q0.1 := Q0.0;");
        assert!(app.st_diagnostics.is_empty());
        assert!(app.program_compiles());
        let (errors, _) = app.diagnostic_counts();
        assert_eq!(errors, 0);
        render(&mut app, &ctx);
        assert_eq!(app.compiled, Some(initial));
        assert_eq!(app.sim.plc.mode(), Mode::Run);
        Ok(())
    }

    #[test]
    fn st_online_values_follow_scan_and_show_forced_values() -> TestResult {
        let project = project_with_st(Some(
            "VAR Lamp : BOOL; END_VAR\nLamp := I0.0;\nIF Lamp THEN\n  Q0.1 := TRUE;\nELSE\n  Q0.1 := FALSE;\nEND_IF;\nQ0.2 := Lamp;",
        ))?;
        let mut app = Workbench::new(project)?;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        for _ in 0..2 {
            render(&mut app, &ctx);
        }
        assert!(app.switch_page(Page::St));
        let input = Address::new(Area::Input, 0);
        app.sim.input(input, Value::Bool(true))?;
        app.scan(false);
        let shapes = render(&mut app, &ctx);
        assert!(has_text(&shapes, "Valores"));
        assert!(has_text(&shapes, "Lamp = TRUE"));
        assert!(has_text(&shapes, "IF = TRUE"));
        assert!(has_text(&shapes, "Q0.2 = TRUE"));
        let monitor = app.st_monitor_view().ok_or("monitor in RUN")?;
        let token = |name: &str, line: u32| {
            monitor
                .tokens
                .iter()
                .find(|token| token.name == name && token.line == line)
                .cloned()
                .ok_or("monitor token")
        };
        let lamp = token("Lamp", 2)?;
        assert_eq!(lamp.value, "TRUE");
        assert_eq!(lamp.boolean, Some(true));
        assert!(lamp.forced.is_none());
        let q02 = token("Q0.2", 8)?;
        assert_eq!(q02.value, "TRUE");
        let input_token = token("I0.0", 2)?;
        assert_eq!(input_token.value, "TRUE");
        assert_eq!(input_token.boolean, Some(true));

        // The value follows the next scan: input falls, Lamp and Q0.2 go FALSE.
        app.sim.input(input, Value::Bool(false))?;
        app.scan(false);
        let shapes = render(&mut app, &ctx);
        assert!(has_text(&shapes, "Lamp = FALSE"));
        assert!(has_text(&shapes, "IF = FALSE"));
        assert!(has_text(&shapes, "Q0.2 = FALSE"));
        let monitor = app.st_monitor_view().ok_or("monitor in RUN")?;
        let q02 = monitor
            .tokens
            .iter()
            .find(|token| token.name == "Q0.2")
            .ok_or("Q0.2 token")?;
        assert_eq!(q02.value, "FALSE");
        assert_eq!(q02.boolean, Some(false));
        assert!(q02.forced.is_none());
        let input_token = monitor
            .tokens
            .iter()
            .find(|token| token.name == "I0.0")
            .ok_or("I0.0 token")?;
        assert_eq!(input_token.value, "FALSE");
        assert_eq!(input_token.boolean, Some(false));

        // Forcing Q0.2 wins over the program in the snapshot and marks the line.
        app.sim
            .force(Address::new(Area::Output, 2), Some(Value::Bool(true)))?;
        app.scan(false);
        let shapes = render(&mut app, &ctx);
        assert!(has_text(&shapes, "Q0.2 = TRUE · forçado"));
        assert!(has_text(&shapes, "Lamp = FALSE"));
        let monitor = app.st_monitor_view().ok_or("monitor in RUN")?;
        let q02 = monitor
            .tokens
            .iter()
            .find(|token| token.name == "Q0.2")
            .ok_or("Q0.2 token")?;
        assert_eq!(q02.value, "TRUE");
        assert_eq!(q02.boolean, Some(true));
        assert_eq!(q02.forced.as_deref(), Some("TRUE"));

        // Turning the inline mode off keeps hover data but hides the value column.
        app.st_show_values = false;
        let shapes = render(&mut app, &ctx);
        assert!(!has_text(&shapes, "Q0.2 = TRUE · forçado"));
        let monitor = app.st_monitor_view().ok_or("monitor in RUN")?;
        assert!(monitor.lines.is_empty());
        assert!(!monitor.tokens.is_empty());
        app.st_show_values = true;

        // An invalid ST draft hides monitoring for the uncompiled text while RUN continues.
        app.st_source = "Q0.2 := ;".into();
        app.apply_st_edit();
        let shapes = render(&mut app, &ctx);
        assert!(!has_text(&shapes, "Q0.2 = TRUE · forçado"));
        assert!(app.st_monitor_view().is_none());
        assert_eq!(app.sim.plc.mode(), Mode::Run);

        // Outside RUN there are no live values.
        app.st_source = "VAR Lamp : BOOL; END_VAR\nLamp := I0.0;\nQ0.2 := Lamp;".into();
        app.apply_st_edit();
        assert!(app.st_monitor_view().is_some());
        app.mode(Mode::Stop);
        let shapes = render(&mut app, &ctx);
        assert!(!has_text(&shapes, "Q0.2 = "));
        assert!(app.st_monitor_view().is_none());
        Ok(())
    }

    #[test]
    fn st_condition_with_comparison_shows_boolean_value() -> TestResult {
        let project = project_with_st(Some(
            "VAR Count : INT; END_VAR\nCount := 7;\nIF Count > 5 THEN\n  Q0.1 := TRUE;\nEND_IF;",
        ))?;
        let mut app = Workbench::new(project)?;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        for _ in 0..2 {
            render(&mut app, &ctx);
        }
        assert!(app.switch_page(Page::St));
        app.scan(false);
        let shapes = render(&mut app, &ctx);
        assert!(has_text(&shapes, "Count = 7"));
        assert!(has_text(&shapes, "IF = TRUE"));
        Ok(())
    }

    #[test]
    fn st_project_roundtrips_in_clpsim_and_invalid_saved_st_opens_for_fixing() -> TestResult {
        let project = project_with_st(Some("Q0.1 := Q0.0;"))?;
        let saved = project.to_clpsim()?;
        let loaded = Project::parse_clpsim(&saved)?;
        assert_eq!(loaded.st.as_deref(), Some("Q0.1 := Q0.0;"));
        let mut app = Workbench::new(loaded)?;
        assert_eq!(app.st_source, "Q0.1 := Q0.0;");
        app.mode(Mode::Run);
        app.sim
            .input(Address::new(Area::Input, 0), Value::Bool(true))?;
        app.scan(false);
        assert_eq!(
            app.sim.plc.memory.read(Address::new(Area::Output, 1))?,
            Value::Bool(true)
        );

        // A saved project with broken ST still opens in the editor with errors
        // visible instead of failing the whole load.
        let broken = project_with_st(Some("Q0.1 := ;"))?;
        let loaded = Project::parse_clpsim(&broken.to_clpsim()?)?;
        let app = Workbench::new(loaded)?;
        assert_eq!(app.st_source, "Q0.1 := ;");
        assert!(!app.st_diagnostics.is_empty());
        assert_eq!(app.sim.plc.mode(), Mode::Program);
        assert!(
            app.last_notice
                .as_deref()
                .is_some_and(|notice| notice.contains("Erro de ST")
                    || notice.contains("Texto Estruturado")
                    || notice.contains("Linha 1"))
        );
        Ok(())
    }

    fn project_with_st_pou() -> Result<Project, Box<dyn Error>> {
        let mut project = Project::free("POU na GUI", "siemens")?;
        project.program = Diagram::default();
        project.st = Some("VAR Inst : Latch; END_VAR\nInst(In := I0.0, Out => Q0.0);".into());
        let interface = clp_scenario::PouInterface {
            inputs: vec![clp_scenario::PouVar::new("In", clp_scenario::PouType::Bool)],
            outputs: vec![clp_scenario::PouVar::new(
                "Out",
                clp_scenario::PouType::Bool,
            )],
            locals: vec![
                clp_scenario::PouVar::new("Count", clp_scenario::PouType::Int).with_initial("1"),
            ],
            ..clp_scenario::PouInterface::default()
        };
        project.pous = vec![clp_scenario::Pou::function_block(
            "Latch",
            interface,
            PouBody::St("Out := In OR (Count > 0);".into()),
        )];
        Ok(project)
    }

    #[test]
    fn st_tab_compiles_user_pous_and_edits_pou_body_with_origin_diagnostics() -> TestResult {
        let project = project_with_st_pou()?;
        let mut app = Workbench::new(project)?;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        for _ in 0..2 {
            render(&mut app, &ctx);
        }
        assert!(app.switch_page(Page::St));
        assert!(
            app.st_diagnostics.is_empty(),
            "Main ST calls a user FB through the POU host: {:?}",
            app.st_diagnostics
        );
        assert!(app.program_compiles());
        let shapes = render(&mut app, &ctx);
        assert!(has_text(&shapes, "sem erros"));

        // Opening the user POU switches the ST tab to its ST body.
        assert!(app.open_st_pou("Latch"));
        assert_eq!(app.st_target, StTarget::Pou("Latch".into()));
        assert_eq!(app.st_source, "Out := In OR (Count > 0);");
        assert!(app.st_diagnostics.is_empty());
        let shapes = render(&mut app, &ctx);
        assert!(has_text(&shapes, "POU Latch · corpo em Texto Estruturado"));
        assert!(has_text(&shapes, "Voltar ao Main ST"));

        // Editing writes project.pous[0].body, keeps Main ST intact, and
        // reports line/column in the active buffer and diagnostics panel.
        app.st_source = "Out := ;".into();
        app.apply_st_edit();
        assert_eq!(
            app.editor.project.pous[0].body,
            PouBody::St("Out := ;".into())
        );
        assert_eq!(
            app.editor.project.st.as_deref(),
            Some("VAR Inst : Latch; END_VAR\nInst(In := I0.0, Out => Q0.0);")
        );
        assert_eq!(app.st_diagnostics.len(), 1);
        assert_eq!(app.st_diagnostics[0].line, 1);
        assert!(app.st_diagnostics[0].column > 1);
        assert_eq!(app.diagnostic_counts().0, 1);
        assert!(app.diagnostics.has_st_issue_from("Latch", 1));
        let shapes = render(&mut app, &ctx);
        assert!(has_text(&shapes, "Linha 1, coluna"));
        assert!(has_text(&shapes, "erro(s) de compilação"));
        // Online edit: an invalid POU draft never stops the running PLC.
        assert_eq!(app.sim.plc.mode(), Mode::Run);
        assert!(app.playing);
        assert_ne!(app.compiled, Some(app.editor.revision));
        assert_eq!(app.edit_rejected, Some(app.editor.revision));

        // Fixing the body clears diagnostics and hot-swaps the project online.
        app.st_source = "Out := In;".into();
        app.apply_st_edit();
        assert!(app.st_diagnostics.is_empty());
        assert_eq!(app.compiled, Some(app.editor.revision));
        assert_eq!(app.sim.plc.mode(), Mode::Run);
        assert!(
            app.logs
                .iter()
                .any(|entry| entry.text.contains("Programa atualizado em RUN"))
        );

        // Back to Main ST and invalid POU targets.
        app.open_st_main();
        assert_eq!(app.st_target, StTarget::Main);
        assert_eq!(
            app.st_source,
            app.editor.project.st.clone().unwrap_or_default()
        );
        assert!(!app.open_st_pou("Missing"));
        assert!(!app.open_st_pou("Inst"));
        Ok(())
    }

    #[test]
    fn invalid_pou_project_opens_for_fixing_and_lists_interface_errors() -> TestResult {
        let mut project = project_with_st_pou()?;
        project.pous[0]
            .interface
            .inputs
            .push(clp_scenario::PouVar::new("In", clp_scenario::PouType::Bool));
        project.pous[0]
            .interface
            .locals
            .push(clp_scenario::PouVar::new("Bad", clp_scenario::PouType::Int).with_initial("abc"));
        let mut app = Workbench::new(project)?;
        let ctx = Context::default();
        Workbench::configure(&ctx);
        for _ in 0..2 {
            render(&mut app, &ctx);
        }
        // The draft simulation degrades to no POUs so the editor still opens
        // in PROGRAM with the interface errors visible.
        assert_eq!(app.sim.plc.mode(), Mode::Program);
        assert!(
            app.last_notice.as_deref().is_some_and(|notice| {
                notice.contains("duplicada") || notice.contains("Valor inicial")
            }),
            "{:?}",
            app.last_notice
        );
        assert!(app.switch_page(Page::St));
        assert!(app.st_diagnostics.is_empty(), "Main buffer has no errors");
        let (errors, _) = app.diagnostic_counts();
        assert!(errors >= 2, "expected interface errors, got {errors}");

        // Opening the POU shows both field issues in the active buffer list.
        assert!(app.open_st_pou("Latch"));
        assert_eq!(app.st_diagnostics.len(), 2, "{:?}", app.st_diagnostics);
        assert!(app.st_diagnostics.iter().all(|d| d.line == 1));
        let shapes = render(&mut app, &ctx);
        assert!(has_text(&shapes, "erro(s) de compilação"));
        assert!(has_text(&shapes, "Variável duplicada"));
        assert!(has_text(&shapes, "Valor inicial"));
        // The editable project keeps the original interface, not the degraded draft.
        assert_eq!(app.editor.project.pous[0].interface.inputs.len(), 2);
        Ok(())
    }
}
