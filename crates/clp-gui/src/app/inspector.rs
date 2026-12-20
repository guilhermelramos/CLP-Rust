use super::*;
use clp_profiles::AddressStatus;
use clp_scenario::{TagMeta, parse_initial_value};

#[derive(Default)]
pub(super) struct InspectorState {
    synced_cursor: Cursor,
    synced_initialized: bool,
    synced_element: Option<Element>,
    synced_rung_comment: String,
    op: String,
    args: String,
    primary_operand: String,
    preset: String,
    extra_args: String,
    rung_comment: String,
    selected_tag_name: Option<String>,
    selected_tag_initial: String,
    selected_tag_comment: String,
    synced_tag_meta: TagMeta,
    tag_filter: String,
    tag_name: String,
    focus_tag_name: bool,
    tag_address: String,
    tag_initial: String,
    tag_comment: String,
    tag_editing: Option<String>,
    quick_tag_name: Option<String>,
    quick_tag_address: String,
    quick_tag_initial: String,
    quick_tag_comment: String,
    quick_tag_error: Option<String>,
    tag_form_error: Option<String>,
    rename_open: bool,
    rename_old: String,
    rename_new: String,
    rename_error: Option<String>,
}

fn tag_token(project: &Project, name: &str) -> Option<String> {
    project.tags.get(name).cloned().or_else(|| {
        clp_ladder::resolve_typed(&project.profile, &project.tags, &project.udts, name)
            .ok()
            .map(|a| project.profile.format(a))
    })
}

impl InspectorState {
    fn clear_tag_form(&mut self) {
        self.tag_editing = None;
        self.tag_name.clear();
        self.tag_address.clear();
        self.tag_initial.clear();
        self.tag_comment.clear();
        self.tag_form_error = None;
    }

    fn select_tag(&mut self, name: String, address: String, meta: TagMeta) {
        self.tag_editing = Some(name.clone());
        self.tag_name = name;
        self.tag_address = address;
        self.tag_initial = meta.initial.unwrap_or_default();
        self.tag_comment = meta.comment;
        self.tag_form_error = None;
    }

    fn load_tag_form(&mut self, project: &Project, name: String) {
        if let Some(address) = tag_token(project, &name) {
            let meta = project.tag_meta.get(&name).cloned().unwrap_or_default();
            self.select_tag(name, address, meta);
        } else {
            self.clear_tag_form();
        }
    }

    pub(super) fn restore_tag_form(&mut self, current: &Project, target: &Project) {
        let Some(name) = self.tag_editing.as_deref() else {
            return;
        };
        let base = structured::base(name);
        let restored = if target.tags.contains_key(base) {
            // A history step unrelated to this tag must not overwrite a draft.
            if current.tag_meta.get(name) == target.tag_meta.get(name)
                && tag_token(current, name) == tag_token(target, name)
            {
                return;
            }
            Some(name.to_owned())
        } else if current.tags.contains_key(base) && current.tags.len() == target.tags.len() {
            // A rename replaces exactly one key. Addresses can change in the same edit
            // or be shared by multiple tags, so they cannot identify the restored row.
            let mut added = target
                .tags
                .keys()
                .filter(|key| !current.tags.contains_key(*key));
            match (added.next(), added.next()) {
                (Some(new), None) => renamed_tag_path(name, base, new),
                _ => None,
            }
        } else {
            None
        };
        if let Some(key) = restored {
            self.load_tag_form(target, key);
        } else {
            self.clear_tag_form();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ElementFormKind {
    Single,
    Timer,
    Counter,
    General,
}

fn element_form_kind(op: &str) -> ElementFormKind {
    match op {
        "NO" | "NC" | "P" | "N" | "COIL" | "NOT_COIL" | "SET" | "RESET" => ElementFormKind::Single,
        "TON" | "TOF" | "TP" | "RTO" | "TONR" => ElementFormKind::Timer,
        "CTU" | "CTD" | "CTUD" => ElementFormKind::Counter,
        _ => ElementFormKind::General,
    }
}

pub(super) fn is_valid_tag_name(token: &str) -> bool {
    let mut chars = token.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return false;
    }
    !token.eq_ignore_ascii_case("TRUE") && !token.eq_ignore_ascii_case("FALSE")
}

pub(super) fn unknown_tag_candidate(
    op: &str,
    args_text: &str,
    profile: &Profile,
    tags: &BTreeMap<String, String>,
) -> Option<(usize, String)> {
    let op = clp_ladder::canonical_op(profile, op);
    if matches!(
        op.as_str(),
        "LABEL" | "JMP" | "SUBROUTINE" | "CALL" | "FB" | "USE" | "RET" | "END"
    ) {
        return None;
    }
    let parts: Vec<&str> = args_text.split(',').collect();
    for (idx, raw) in parts.into_iter().enumerate().rev() {
        let tok = raw.trim();
        if tok.is_empty()
            || !is_valid_tag_name(tok)
            || tags.contains_key(tok)
            || clp_ladder::literal(tok).is_some()
            || matches!(profile.check_address(tok), AddressStatus::Valid(_))
        {
            continue;
        }
        return Some((idx, tok.to_owned()));
    }
    None
}

fn preferred_areas(op: &str, arg_index: Option<usize>) -> &'static [Area] {
    match op {
        "COIL" | "NOT_COIL" | "SET" | "RESET" => &[Area::Output, Area::Marker],
        "SR" | "RS" => match arg_index {
            Some(1) => &[Area::Marker, Area::Input, Area::Output],
            _ => &[Area::Marker, Area::Output],
        },
        "NO" | "NC" | "P" | "N" => &[Area::Marker, Area::Input, Area::Output],
        "TON" | "TOF" | "TP" | "RTO" | "TONR" => match arg_index {
            Some(1) => &[Area::Time],
            Some(i) if i >= 2 => &[Area::Marker, Area::Input, Area::Output],
            _ => &[Area::TimerQ],
        },
        "CTU" | "CTD" | "CTUD" => match arg_index {
            Some(1) => &[Area::Word],
            Some(i) if i >= 2 => &[Area::Marker, Area::Input, Area::Output],
            _ => &[Area::CounterQ],
        },
        "PID" => match arg_index {
            Some(5) => &[Area::Marker, Area::Input, Area::Output],
            Some(7) | None => &[Area::Real, Area::AnalogOutput],
            _ => &[Area::Real, Area::AnalogOutput, Area::AnalogInput],
        },
        "NORM_X" => match arg_index {
            Some(3) | None => &[Area::Real, Area::AnalogOutput],
            _ => &[
                Area::Real,
                Area::AnalogOutput,
                Area::AnalogInput,
                Area::Word,
                Area::DWord,
            ],
        },
        "SCALE_X" => match arg_index {
            Some(1) | None => &[Area::Real, Area::AnalogOutput],
            Some(3) => &[Area::Real, Area::AnalogOutput, Area::Word, Area::DWord],
            _ => &[
                Area::Real,
                Area::AnalogOutput,
                Area::AnalogInput,
                Area::Word,
                Area::DWord,
            ],
        },
        "SQRT" | "EXPT" => &[Area::Real, Area::AnalogOutput],
        "ROUND" | "TRUNC" => match arg_index {
            Some(0) => &[Area::Real, Area::AnalogOutput, Area::AnalogInput],
            Some(1) => &[Area::Word, Area::DWord, Area::Real, Area::AnalogOutput],
            _ => &[Area::Real, Area::AnalogOutput],
        },
        "CONV" => match arg_index {
            Some(0) => &[
                Area::Word,
                Area::Real,
                Area::DWord,
                Area::Time,
                Area::AnalogInput,
            ],
            _ => &[
                Area::Word,
                Area::Real,
                Area::DWord,
                Area::Time,
                Area::AnalogOutput,
            ],
        },
        "LIMIT" | "MIN" | "MAX" => &[Area::Word, Area::DWord, Area::Real, Area::Time],
        "SEL" => match arg_index {
            Some(0) => &[Area::Marker, Area::Input, Area::Output],
            _ => &[
                Area::Word,
                Area::DWord,
                Area::Real,
                Area::Time,
                Area::Marker,
                Area::Output,
            ],
        },
        "TEST_BIT" | "SET_BIT" | "RESET_BIT" | "OUT_BIT" => &[Area::Word, Area::DWord],
        "SHL" | "SHR" | "ROL" | "ROR" => match arg_index {
            Some(1) => &[Area::Word],
            _ => &[Area::Word, Area::DWord],
        },
        "MOD" | "AND" | "OR" | "XOR" | "NOT" => &[Area::Word, Area::DWord],
        "ADD" | "SUB" | "MUL" | "DIV" | "NEG" | "ABS" => &[Area::Word, Area::DWord, Area::Real],
        "MOVE" | "EQ" | "NE" => &[
            Area::Word,
            Area::DWord,
            Area::Real,
            Area::Time,
            Area::Marker,
            Area::Output,
        ],
        "GT" | "GE" | "LT" | "LE" => &[Area::Word, Area::DWord, Area::Real, Area::Time],
        _ => &[Area::Marker, Area::Output, Area::Input],
    }
}

fn infer_sibling_kind(
    op: &str,
    args_text: &str,
    arg_index: usize,
    profile: &Profile,
    tags: &BTreeMap<String, String>,
) -> Option<DataType> {
    let sibling_allowed = |idx: usize| -> bool {
        if idx == arg_index {
            return false;
        }
        match op {
            "LIMIT" | "MIN" | "MAX" | "ADD" | "SUB" | "MUL" | "DIV" | "MOD" | "AND" | "OR"
            | "XOR" | "NOT" | "NEG" | "ABS" | "MOVE" | "EQ" | "NE" | "GT" | "GE" | "LT" | "LE" => {
                true
            }
            "SHL" | "SHR" | "ROL" | "ROR" => arg_index != 1 && idx != 1,
            "SEL" => arg_index >= 1 && idx >= 1,
            "NORM_X" => arg_index != 3 && idx != 3,
            "SCALE_X" => arg_index != 1 && idx != 1,
            _ => false,
        }
    };
    for (idx, raw) in args_text.split(',').enumerate() {
        if !sibling_allowed(idx) {
            continue;
        }
        let tok = raw.trim();
        if tok.is_empty() {
            continue;
        }
        if let Some(val) = clp_ladder::literal(tok) {
            return Some(val.kind());
        }
        if let Ok(addr) = resolve(profile, tags, tok) {
            return Some(addr.area.kind());
        }
    }
    None
}

#[cfg(test)]
pub(super) fn suggest_next_free_address_for(
    op: &str,
    args_text: &str,
    arg_index: Option<usize>,
    profile: &Profile,
    tags: &BTreeMap<String, String>,
    used: &BTreeSet<Address>,
) -> String {
    suggest_next_free_address_for_with_capacity(
        op,
        args_text,
        arg_index,
        profile,
        tags,
        used,
        |area| profile.memory.count(area),
    )
}

#[allow(clippy::too_many_arguments)]
fn suggest_next_free_address_for_with_capacity(
    op: &str,
    args_text: &str,
    arg_index: Option<usize>,
    profile: &Profile,
    tags: &BTreeMap<String, String>,
    used: &BTreeSet<Address>,
    capacity: impl Fn(Area) -> usize,
) -> String {
    let op = clp_ladder::canonical_op(profile, op);
    let base = preferred_areas(&op, arg_index);
    let mut candidates: Vec<Area> = Vec::with_capacity(base.len());
    if let Some(idx) = arg_index
        && let Some(kind) = infer_sibling_kind(&op, args_text, idx, profile, tags)
    {
        for &area in base {
            if area.kind() == kind {
                candidates.push(area);
            }
        }
    }
    for &area in base {
        if !candidates.contains(&area) {
            candidates.push(area);
        }
    }

    let mut occupied: BTreeSet<Address> = used.clone();
    for token in tags.values() {
        if let Ok(addr) = profile.address(token) {
            occupied.insert(addr);
        }
    }
    for &area in &candidates {
        let count = capacity(area);
        for idx in 0..count {
            let candidate = Address::new(area, idx);
            if !occupied.contains(&candidate) {
                return profile.format(candidate);
            }
        }
    }
    for &area in &candidates {
        if capacity(area) > 0 {
            return profile.format(Address::new(area, 0));
        }
    }
    for area in [Area::Word, Area::Marker, Area::Output, Area::Input] {
        if capacity(area) > 0 {
            return profile.format(Address::new(area, 0));
        }
    }
    String::new()
}

pub(super) fn suggest_next_free_address_for_project(
    project: &Project,
    op: &str,
    args_text: &str,
    arg_index: Option<usize>,
    used: &BTreeSet<Address>,
) -> String {
    suggest_next_free_address_for_with_capacity(
        op,
        args_text,
        arg_index,
        &project.profile,
        &project.tags,
        used,
        |area| project.hardware_capacity(area),
    )
}

pub(super) fn suggest_next_free_address_project(
    project: &Project,
    op: &str,
    used: &BTreeSet<Address>,
) -> String {
    suggest_next_free_address_for_project(project, op, "", None, used)
}

#[cfg(test)]
pub(super) fn suggest_next_free_address(
    op: &str,
    profile: &Profile,
    tags: &BTreeMap<String, String>,
    used: &BTreeSet<Address>,
) -> String {
    suggest_next_free_address_for(op, "", None, profile, tags, used)
}

pub(super) fn tag_type_label(addr: Address) -> &'static str {
    match addr.area {
        Area::TimerQ => "TIMER",
        Area::CounterQ => "CONT.",
        Area::Input
        | Area::Output
        | Area::Marker
        | Area::TimerIn
        | Area::CounterDown
        | Area::System => "BOOL",
        Area::Word | Area::CounterCv => "INT",
        Area::DWord => "DINT",
        Area::Real | Area::AnalogInput | Area::AnalogOutput => "REAL",
        Area::Time | Area::TimerPt | Area::TimerEt => "TIME",
    }
}

fn format_time_ms(ms: u64) -> String {
    if ms >= 1000 {
        format!("{:.2} s", ms as f64 / 1000.0)
    } else {
        format!("{ms} ms")
    }
}

fn renamed_tag_path(key: &str, old: &str, new: &str) -> Option<String> {
    if key == old {
        Some(new.to_owned())
    } else if let Some(rest) = key.strip_prefix(old)
        && (rest.starts_with('.') || rest.starts_with('['))
    {
        Some(format!("{new}{rest}"))
    } else {
        None
    }
}

fn rename_wiring_tag(wiring: &mut BTreeMap<String, String>, old: &str, new: &str) {
    for token in wiring.values_mut() {
        if let Some(renamed) = renamed_tag_path(token.trim(), old, new) {
            *token = renamed;
        }
    }
}

fn rename_tag_project(
    project: &Project,
    old: &str,
    new: &str,
    fields: Option<(&str, &str, &str)>,
) -> Result<Project, String> {
    if old.is_empty() {
        return Err("Informe a tag atual.".into());
    }
    if new.is_empty() {
        return Err("Informe o novo nome da tag.".into());
    }
    if old == new {
        return Err("O novo nome precisa ser diferente do nome atual.".into());
    }
    let mut next = project.clone();
    next.rename_tag(old, new).map_err(|e| e.to_string())?;
    if let Some((address, initial, comment)) = fields {
        let address = address.trim().to_owned();
        let initial = initial.trim();
        let comment = comment.trim();
        next.tags.insert(new.to_owned(), address);
        let meta = TagMeta {
            initial: (!initial.is_empty()).then(|| initial.to_owned()),
            comment: comment.to_owned(),
        };
        if meta.is_empty() {
            next.tag_meta.remove(new);
        } else {
            next.tag_meta.insert(new.to_owned(), meta);
        }
        if !initial.is_empty() {
            let addr = clp_ladder::resolve_typed(&project.profile, &next.tags, &next.udts, new)
                .map_err(|e| e.to_string())?;
            if addr.area == Area::System {
                return Err("Bits de sistema não aceitam valor inicial.".into());
            }
            parse_initial_value(initial, addr.area.kind()).map_err(|e| e.to_string())?;
        }
        structured::validate_members(&next, &next.tags, &next.udts)?;
    }
    next.validate_hardware().map_err(|e| e.to_string())?;
    Ok(next)
}

impl Workbench {
    fn read_value_for_display(&self, addr: Address) -> Option<Value> {
        if let Some(snap) = self.inspected_snapshot() {
            snap.read(addr).ok()
        } else {
            self.sim.plc.memory.read(addr).ok()
        }
    }

    fn format_live_tag_value(&self, addr: Address, p: Palette) -> (String, Color32) {
        match addr.area {
            Area::TimerQ => {
                let q = matches!(self.read_value_for_display(addr), Some(Value::Bool(true)));
                let et = match self.read_value_for_display(Address::new(Area::TimerEt, addr.index))
                {
                    Some(Value::Time(ms)) => ms,
                    _ => 0,
                };
                let pt = match self.read_value_for_display(Address::new(Area::TimerPt, addr.index))
                {
                    Some(Value::Time(ms)) => ms,
                    _ => 0,
                };
                let color = if q { p.live } else { p.sub };
                let text = if pt > 0 {
                    format!("{} / {}", format_time_ms(et), format_time_ms(pt))
                } else {
                    format_time_ms(et)
                };
                (text, color)
            }
            Area::CounterQ => {
                let q = matches!(self.read_value_for_display(addr), Some(Value::Bool(true)));
                let cv =
                    match self.read_value_for_display(Address::new(Area::CounterCv, addr.index)) {
                        Some(Value::Int(v)) => v,
                        _ => 0,
                    };
                let color = if q { p.live } else { p.ink };
                (format!("{cv}"), color)
            }
            _ => match self.read_value_for_display(addr) {
                Some(Value::Bool(true)) => ("1".into(), p.live),
                Some(Value::Bool(false)) => ("0".into(), p.sub),
                Some(Value::Int(v)) => (v.to_string(), p.ink),
                Some(Value::DInt(v)) => (v.to_string(), p.ink),
                Some(Value::Real(v)) => (format!("{v:.2}"), p.ink),
                Some(Value::Time(ms)) => (format_time_ms(ms), p.ink),
                None => ("—".into(), p.sub),
            },
        }
    }

    pub(super) fn upsert_tag(
        &mut self,
        name: &str,
        address_token: &str,
        initial: &str,
        comment: &str,
    ) -> Result<(), String> {
        let name = name.trim();
        let token = address_token.trim();
        let initial_trimmed = initial.trim();
        let comment_trimmed = comment.trim();
        if name.is_empty() {
            return Err("Informe o nome da tag.".into());
        }
        let project = &self.editor.project;
        let mut tags = project.tags.clone();
        let member = structured::base(name) != name;
        if member {
            let addr = clp_ladder::resolve_typed(&project.profile, &tags, &project.udts, name)
                .map_err(|e| e.to_string())?;
            if !tags.contains_key(structured::base(name)) || project.profile.format(addr) != token {
                return Err("O endereço do membro é definido pela tag.".into());
            }
        } else {
            if !is_valid_tag_name(name) {
                return Err(
                    "Nome de tag inválido (use letras, números e _, começando por letra).".into(),
                );
            }
            tags.insert(name.to_owned(), token.to_owned());
            structured::validate_members(project, &tags, &project.udts)?;
        }
        if !initial_trimmed.is_empty() {
            let addr = clp_ladder::resolve_typed(&project.profile, &tags, &project.udts, name)
                .map_err(|e| e.to_string())?;
            if addr.area == Area::System {
                return Err("Bits de sistema não aceitam valor inicial.".into());
            }
            parse_initial_value(initial_trimmed, addr.area.kind()).map_err(|e| e.to_string())?;
        }
        let mut candidate = project.clone();
        candidate.tags.clone_from(&tags);
        candidate.validate_hardware().map_err(|e| e.to_string())?;
        let meta = TagMeta {
            initial: (!initial_trimmed.is_empty()).then(|| initial_trimmed.to_owned()),
            comment: comment_trimmed.to_owned(),
        };
        let name_owned = name.to_owned();
        self.editor.change(|p, _| {
            p.tags = tags;
            if meta.is_empty() {
                p.tag_meta.remove(&name_owned);
            } else {
                p.tag_meta.insert(name_owned.clone(), meta);
            }
        });
        self.references = build_references(&self.editor.project);
        Ok(())
    }

    pub(super) fn remove_tag(&mut self, name: &str) {
        let key = name.to_owned();
        let removed = BTreeSet::from([key.clone()]);
        self.editor.change(|p, _| {
            p.tags.remove(&key);
            p.tag_meta.retain(|name, _| structured::base(name) != key);
            p.forget_recipe_tags(&removed);
        });
        self.references = build_references(&self.editor.project);
    }

    pub(super) fn rename_dialog_open(&self) -> bool {
        self.inspector.rename_open
    }

    pub(super) fn open_rename_tag_dialog(&mut self) {
        if !self.commit_text() {
            return;
        }
        let tags = &self.editor.project.tags;
        let selected = self
            .inspector
            .tag_editing
            .clone()
            .filter(|name| tags.contains_key(name))
            .or_else(|| {
                self.inspector
                    .selected_tag_name
                    .clone()
                    .filter(|name| tags.contains_key(name))
            })
            .or_else(|| {
                let name = self.inspector.tag_name.trim();
                tags.contains_key(name).then(|| name.to_owned())
            })
            .unwrap_or_default();
        self.inspector.rename_old = selected;
        self.inspector.rename_new.clear();
        self.inspector.rename_error = None;
        self.inspector.rename_open = true;
    }

    /// Rename a tag in the whole program and tag table. This is one undo step.
    pub(super) fn rename_tag(&mut self, old: &str, new: &str) -> Result<(), String> {
        self.apply_tag_rename(old, new, None)
    }

    fn apply_tag_rename(
        &mut self,
        old: &str,
        new: &str,
        fields: Option<(&str, &str, &str)>,
    ) -> Result<(), String> {
        // The form skips the dialog, and the text tab stays editable while it is open.
        if !self.commit_text() {
            return Err("Corrija o erro na aba Texto antes de renomear a tag.".into());
        }
        let old = old.trim();
        let new = new.trim();
        let project = rename_tag_project(&self.editor.project, old, new, fields)?;
        self.editor.change(|p, _| *p = project);
        // Preserve unrelated edits still pending in the wiring window.
        rename_wiring_tag(&mut self.wiring_edit, old, new);
        self.references = build_references(&self.editor.project);
        self.source = formatted_program(&self.editor.project);
        self.sync_properties();
        let selected = self
            .inspector
            .tag_editing
            .as_deref()
            .unwrap_or(self.inspector.tag_name.trim());
        if let Some(name) = renamed_tag_path(selected, old, new) {
            self.inspector.load_tag_form(&self.editor.project, name);
        }
        if self.inspector.rename_old.trim() == old {
            self.inspector.rename_old = new.to_owned();
        }
        self.inspector.rename_open = false;
        self.inspector.rename_new.clear();
        self.inspector.rename_error = None;
        self.log(format!("Tag '{old}' renomeada para '{new}'"), false);
        Ok(())
    }

    pub(super) fn rename_tag_window(&mut self, ctx: &egui::Context) {
        if !self.inspector.rename_open {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.inspector.rename_open = false;
            self.inspector.rename_error = None;
            return;
        }
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        egui::Window::new("Renomear tag")
            .id(egui::Id::NULL.with("rename-tag-window"))
            .collapsible(false)
            .resizable(false)
            .vscroll(true)
            .open(&mut open)
            .show(ctx, |ui| {
                let p = palette(ui);
                self.explain(
                    ui,
                    "Troca o nome da tag no programa inteiro. Endereço, valor inicial, comentário e fiação que usava o nome acompanham a tag.",
                    13.0,
                    p.sub,
                );
                ui.add_space(6.0);
                let tag_names: Vec<String> =
                    self.editor.project.tags.keys().cloned().collect();
                if tag_names.is_empty() {
                    ui.label(label("Nenhuma tag definida no projeto.", 12.5, p.sub));
                } else {
                    ui.horizontal(|ui| {
                        ui.label(label("Tag atual", 12.0, p.sub));
                        let selected = if self.inspector.rename_old.trim().is_empty() {
                            "Escolher…"
                        } else {
                            self.inspector.rename_old.trim()
                        };
                        ComboBox::from_id_salt("rename-tag-old")
                            .selected_text(selected)
                            .show_ui(ui, |ui| {
                                for name in &tag_names {
                                    ui.selectable_value(
                                        &mut self.inspector.rename_old,
                                        name.clone(),
                                        name,
                                    );
                                }
                            });
                    });
                }
                ui.horizontal(|ui| {
                    ui.label(label("Novo nome", 12.0, p.sub));
                    let field = super::edit::initial_field(
                        ui,
                        "rename-tag-new",
                        TextEdit::singleline(&mut self.inspector.rename_new)
                            .desired_width(190.0)
                            .hint_text("Ex.: PARTIDA"),
                    )
                    .response;
                    if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        apply = true;
                    }
                });
                if let Some(err) = &self.inspector.rename_error {
                    ui.label(RichText::new(err).size(12.5).color(p.red));
                }
                ui.add_space(4.0);
                let can_apply = self
                    .editor
                    .project
                    .tags
                    .contains_key(self.inspector.rename_old.trim());
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(can_apply, button("Renomear", BLUE))
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui.button("Cancelar").clicked() {
                        cancel = true;
                    }
                });
            });
        if !open || cancel {
            self.inspector.rename_open = false;
            self.inspector.rename_error = None;
        }
        if apply && self.inspector.rename_open {
            let old = self.inspector.rename_old.trim().to_owned();
            let new = self.inspector.rename_new.trim().to_owned();
            if let Err(err) = self.rename_tag(&old, &new) {
                self.inspector.rename_error = Some(err);
            }
        }
    }

    fn occupied_addresses(&self) -> BTreeSet<Address> {
        let project = &self.editor.project;
        let mut used = self.sim.used.clone();
        if let Ok(symbols) = clp_ladder::symbols(&project.profile, &project.tags, &project.udts) {
            used.extend(symbols.arrays.values().flat_map(|decl| decl.addresses()));
            used.extend(symbols.udts.values().flat_map(|decl| decl.addresses()));
        }
        used
    }

    pub(super) fn inline_tag_creator_ui(
        &mut self,
        ui: &mut Ui,
        op: &str,
        args_text: &str,
        arg_index: usize,
        candidate: &str,
    ) -> Option<String> {
        let p = palette(ui);
        let active = self.inspector.quick_tag_name.as_deref() == Some(candidate);
        if !active {
            if ui
                .small_button(format!("+ Criar tag \"{candidate}\""))
                .on_hover_text("Criar esta tag sem sair do editor")
                .clicked()
            {
                self.inspector.quick_tag_name = Some(candidate.to_owned());
                let occupied = self.occupied_addresses();
                let address = suggest_next_free_address_for_project(
                    &self.editor.project,
                    op,
                    args_text,
                    Some(arg_index),
                    &occupied,
                );
                self.inspector.quick_tag_address = address;
                self.inspector.quick_tag_initial.clear();
                self.inspector.quick_tag_comment.clear();
                self.inspector.quick_tag_error = None;
            }
            return None;
        }

        let mut created = None;
        let mut cancel = false;
        let mut submit = false;
        Frame::NONE
            .fill(p.pale)
            .corner_radius(6.0)
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                let addr_assist = self
                    .editor
                    .project
                    .profile
                    .assist_address(self.inspector.quick_tag_address.trim(), 5);
                let detected_addr = match addr_assist.status {
                    AddressStatus::Valid(a) => Some(a),
                    _ => None,
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(label(format!("Nova tag: {candidate}"), 12.5, p.ink));
                    if let Some(addr) = detected_addr {
                        ui.label(
                            RichText::new(tag_type_label(addr))
                                .monospace()
                                .size(11.5)
                                .color(p.blue),
                        );
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(label("End.", 12.0, p.sub));
                    let mut edit = TextEdit::singleline(&mut self.inspector.quick_tag_address)
                        .desired_width(110.0)
                        .hint_text("Ex.: M0.0");
                    if addr_assist.status == AddressStatus::Invalid {
                        edit = edit.text_color(p.red);
                    }
                    let f = ui.add(edit);
                    if f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        submit = true;
                    }
                    ui.label(label("Inicial", 12.0, p.sub));
                    let f2 = ui.add(
                        TextEdit::singleline(&mut self.inspector.quick_tag_initial)
                            .desired_width(76.0)
                            .hint_text("Opcional"),
                    );
                    if f2.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        submit = true;
                    }
                });
                if !self.inspector.quick_tag_address.trim().is_empty()
                    && !addr_assist.suggestions.is_empty()
                    && detected_addr.is_none()
                {
                    ui.horizontal_wrapped(|ui| {
                        for s in &addr_assist.suggestions {
                            if ui.small_button(s).clicked() {
                                self.inspector.quick_tag_address = s.clone();
                            }
                        }
                    });
                }
                ui.horizontal(|ui| {
                    ui.label(label("Com.", 12.0, p.sub));
                    let f3 = ui.add(
                        TextEdit::singleline(&mut self.inspector.quick_tag_comment)
                            .desired_width(210.0)
                            .hint_text("Comentário (opcional)"),
                    );
                    if f3.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        submit = true;
                    }
                });
                if let Some(err) = &self.inspector.quick_tag_error {
                    ui.label(RichText::new(err).size(12.0).color(p.red));
                }
                ui.horizontal(|ui| {
                    if ui.add(button("Criar tag", p.blue)).clicked() {
                        submit = true;
                    }
                    if ui.button("Cancelar").clicked() {
                        cancel = true;
                    }
                });
            });

        if submit {
            let addr = self.inspector.quick_tag_address.clone();
            let init = self.inspector.quick_tag_initial.clone();
            let comm = self.inspector.quick_tag_comment.clone();
            match self.upsert_tag(candidate, &addr, &init, &comm) {
                Ok(()) => {
                    self.inspector.quick_tag_name = None;
                    self.inspector.quick_tag_error = None;
                    self.log(format!("Tag '{candidate}' criada em {addr}"), false);
                    created = Some(candidate.to_owned());
                }
                Err(err) => {
                    self.inspector.quick_tag_error = Some(err);
                }
            }
        } else if cancel {
            self.inspector.quick_tag_name = None;
            self.inspector.quick_tag_error = None;
        }
        created
    }

    pub(super) fn start_new_tag(&mut self) {
        let occupied = self.occupied_addresses();
        let address = suggest_next_free_address_project(&self.editor.project, "NO", &occupied);
        self.inspector.clear_tag_form();
        self.inspector.tag_address = address;
        self.inspector.focus_tag_name = true;
    }

    pub(super) fn sidebar_tags(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        ui.horizontal_wrapped(|ui| {
            ui.label(label(self.look.term("Tabela de tags"), 15.0, p.ink));
            ui.label(
                RichText::new(format!("({})", self.editor.project.tags.len()))
                    .size(12.5)
                    .color(p.sub),
            );
            if ui
                .small_button(format!("+ {}", self.look.term("Nova tag")))
                .on_hover_text("Limpar formulário e ir ao campo Nome (Ctrl+K → Nova tag)")
                .clicked()
            {
                self.start_new_tag();
            }
            let has_tags = !self.editor.project.tags.is_empty();
            if ui
                .add_enabled(
                    has_tags,
                    egui::Button::new(self.look.term("Renomear tag…")).small(),
                )
                .on_hover_text("Troca o nome de uma tag no programa inteiro")
                .clicked()
            {
                self.open_rename_tag_dialog();
            }
        });
        ui.add(
            TextEdit::singleline(&mut self.inspector.tag_filter)
                .desired_width(ui.available_width())
                .hint_text("Filtrar por nome, endereço ou comentário…"),
        );
        ui.add_space(4.0);

        let project = &self.editor.project;
        let groups = clp_ladder::symbols(&project.profile, &project.tags, &project.udts)
            .map(|s| structured::groups(&s))
            .unwrap_or_default();
        let filter = self.inspector.tag_filter.trim().to_ascii_lowercase();
        let rows: Vec<(String, String, Option<Address>, TagMeta)> = self
            .editor
            .project
            .tags
            .iter()
            .filter_map(|(name, addr_str)| {
                let addr = self.editor.project.profile.address(addr_str).ok();
                let meta = self
                    .editor
                    .project
                    .tag_meta
                    .get(name)
                    .cloned()
                    .unwrap_or_default();
                if !filter.is_empty() {
                    let kind = addr.map_or("inválido", tag_type_label);
                    let hay =
                        format!("{name} {addr_str} {kind} {}", meta.comment).to_ascii_lowercase();
                    if !hay.contains(&filter)
                        && !groups.get(name).is_some_and(|items| {
                            items.iter().any(|(key, a)| {
                                key.to_ascii_lowercase().contains(&filter)
                                    || project
                                        .profile
                                        .format(*a)
                                        .to_ascii_lowercase()
                                        .contains(&filter)
                            })
                        })
                    {
                        return None;
                    }
                }
                Some((name.clone(), addr_str.clone(), addr, meta))
            })
            .collect();

        let mut select_row: Option<(String, String, TagMeta)> = None;
        let mut jump_addr: Option<Address> = None;
        let mut remove_name: Option<String> = None;

        ScrollArea::horizontal()
            .id_salt("sidebar_tags_table")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                egui::Grid::new("sidebar_tags_grid")
                    .striped(true)
                    .spacing(vec2(8.0, 4.0))
                    .show(ui, |ui| {
                        for heading in [
                            "Nome",
                            "Tipo",
                            "Endereço / declaração",
                            "Inicial",
                            "Ao vivo",
                            "Comentário",
                            "",
                        ] {
                            ui.label(label(heading, 12.0, p.sub));
                        }
                        ui.end_row();
                        for (name, addr_str, addr, meta) in &rows {
                            let is_selected = structured::base(&self.inspector.tag_name) == name;
                            let name_resp = ui.selectable_label(is_selected, name);
                            if let Some(a) = *addr {
                                if name_resp.hovered() {
                                    self.next_hovered_address = Some(a);
                                }
                                if name_resp.double_clicked() {
                                    jump_addr = Some(a);
                                }
                            }
                            if name_resp.clicked() {
                                select_row = Some((name.clone(), addr_str.clone(), meta.clone()));
                            }
                            if let Some(a) = *addr {
                                ui.label(
                                    RichText::new(tag_type_label(a))
                                        .monospace()
                                        .size(11.5)
                                        .color(p.blue),
                                );
                            } else if let Some(items) = groups.get(name) {
                                let kind = if self.editor.project.udts.contains_key(addr_str) {
                                    "UDT"
                                } else {
                                    "ARRAY"
                                };
                                ui.label(label(format!("{kind} ({})", items.len()), 11.5, p.blue));
                            } else {
                                ui.label(RichText::new("Inválido").size(11.5).color(p.red));
                            }
                            ui.monospace(addr_str);
                            let init_str = meta.initial.as_deref().unwrap_or("—");
                            ui.label(
                                RichText::new(init_str)
                                    .monospace()
                                    .size(11.5)
                                    .color(if meta.initial.is_some() { p.ink } else { p.sub }),
                            );
                            if let Some(a) = *addr {
                                let (live_text, live_color) = self.format_live_tag_value(a, p);
                                ui.label(
                                    RichText::new(live_text)
                                        .monospace()
                                        .size(12.0)
                                        .color(live_color),
                                );
                            } else {
                                ui.label(RichText::new("—").color(p.sub));
                            }
                            ui.label(
                                RichText::new(if meta.comment.is_empty() {
                                    "—"
                                } else {
                                    meta.comment.as_str()
                                })
                                .size(12.0)
                                .color(
                                    if meta.comment.is_empty() {
                                        p.sub
                                    } else {
                                        p.ink
                                    },
                                ),
                            );
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                if let Some(a) = *addr
                                    && ui
                                        .small_button("↗")
                                        .on_hover_text("Ir para a rede onde é usada")
                                        .clicked()
                                {
                                    jump_addr = Some(a);
                                }
                                if ui.small_button("×").on_hover_text("Remover tag").clicked() {
                                    remove_name = Some(name.clone());
                                }
                            });
                            ui.end_row();
                        }
                    });
            });

        if rows.is_empty() {
            ui.label(
                RichText::new(if self.editor.project.tags.is_empty() {
                    "Nenhuma tag definida no projeto."
                } else {
                    "Nenhuma tag encontrada para esse filtro."
                })
                .size(12.5)
                .color(p.sub),
            );
        }

        if let Some((name, addr_str, meta)) = select_row {
            self.inspector.select_tag(name, addr_str, meta);
        }
        if let Some(addr) = jump_addr {
            self.jump_to_address(addr);
        }
        if let Some(name) = remove_name {
            if structured::base(&self.inspector.tag_name) == name {
                self.inspector.clear_tag_form();
            }
            self.remove_tag(&name);
        }

        if let Some(members) = groups.get(structured::base(&self.inspector.tag_name)) {
            ui.label("Selecione um membro para editar seu valor inicial e comentário.");
            ScrollArea::both()
                .id_salt("tag-members")
                .max_height(145.0)
                .show(ui, |ui| {
                    egui::Grid::new("tag-members-grid")
                        .striped(true)
                        .show(ui, |ui| {
                            for (name, a) in members {
                                let addr = self.editor.project.profile.format(*a);
                                if ui
                                    .selectable_label(self.inspector.tag_name == *name, name)
                                    .clicked()
                                {
                                    let meta = self
                                        .editor
                                        .project
                                        .tag_meta
                                        .get(name)
                                        .cloned()
                                        .unwrap_or_default();
                                    self.inspector.select_tag(name.clone(), addr.clone(), meta);
                                }
                                ui.monospace(addr);
                                ui.label(tag_type_label(*a));
                                if self.compiled == Some(self.editor.revision) {
                                    let (text, color) = self.format_live_tag_value(*a, p);
                                    ui.colored_label(color, text);
                                } else {
                                    ui.label("—");
                                }
                                ui.end_row();
                            }
                        });
                });
        }
        self.tag_form(ui);
    }

    fn tag_form(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        self.udt_editor(ui);
        let name = self.inspector.tag_name.trim().to_owned();
        let member = structured::base(&name) != name;
        let aggregate = structured::declaration(&self.editor.project, &self.inspector.tag_address);
        ui.add_space(6.0);
        ui.separator();
        let original = self
            .inspector
            .tag_editing
            .clone()
            .filter(|old| self.editor.project.tags.contains_key(old));
        let editing_existing =
            member || original.is_some() || self.editor.project.tags.contains_key(&name);
        let renaming = !member
            && original
                .as_deref()
                .is_some_and(|old| !name.is_empty() && old != name);
        ui.label(label(
            if renaming {
                "Editar nome da tag"
            } else if editing_existing {
                self.look.term("Editar tag")
            } else {
                self.look.term("Adicionar tag")
            },
            13.5,
            p.ink,
        ));
        if renaming {
            ui.label(
                RichText::new(format!(
                    "Nome alterado de {} para {name}. Renomeie no programa todo ou crie uma nova tag separada.",
                    original.as_deref().unwrap_or_default()
                ))
                .size(12.0)
                .color(p.sub),
            );
        }
        if !member {
            ui.horizontal_wrapped(|ui| {
                ui.menu_button("Escolher tipo", |ui| {
                    if ui.button("Endereço simples").clicked() {
                        self.inspector.tag_address.clear();
                        ui.close();
                    }
                    for kind in ["BOOL", "INT", "DINT", "REAL", "TIME"] {
                        if ui.button(format!("ARRAY de {kind}")).clicked() {
                            self.inspector.tag_address = format!("ARRAY[0..3] OF {kind}");
                            self.inspector.tag_initial.clear();
                            ui.close();
                        }
                    }
                    for name in self.editor.project.udts.keys() {
                        if ui.button(format!("UDT · {name}")).clicked() {
                            self.inspector.tag_address.clone_from(name);
                            self.inspector.tag_initial.clear();
                            ui.close();
                        }
                    }
                });
                if aggregate
                    && !self
                        .editor
                        .project
                        .udts
                        .contains_key(self.inspector.tag_address.trim())
                {
                    ui.label("Para arrays, edite os limites e use AT para fixar o endereço base.");
                }
            });
        }
        let addr_assist = self
            .editor
            .project
            .profile
            .assist_address(self.inspector.tag_address.trim(), 6);
        let detected_addr = match addr_assist.status {
            AddressStatus::Valid(a) => Some(a),
            _ => None,
        };
        let mut submit = false;
        egui::Grid::new("sidebar_tag_form")
            .num_columns(2)
            .spacing(vec2(8.0, 4.0))
            .show(ui, |ui| {
                ui.label(label("Nome", 12.0, p.sub));
                let f = ui.add(
                    TextEdit::singleline(&mut self.inspector.tag_name)
                        .desired_width(175.0)
                        .hint_text("Ex.: BOMBA_AUX"),
                );
                if !ui.is_sizing_pass() && std::mem::take(&mut self.inspector.focus_tag_name) {
                    f.request_focus();
                    f.scroll_to_me_animation(
                        Some(Align::Center),
                        egui::style::ScrollAnimation::none(),
                    );
                }
                if f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    submit = true;
                }
                ui.end_row();

                ui.label(label(
                    if aggregate { "Tipo" } else { "Endereço" },
                    12.0,
                    p.sub,
                ));
                ui.horizontal(|ui| {
                    let mut edit = TextEdit::singleline(&mut self.inspector.tag_address)
                        .interactive(!member)
                        .desired_width(if aggregate { 180.0 } else { 110.0 })
                        .hint_text("Ex.: M0.0");
                    if !aggregate && addr_assist.status == AddressStatus::Invalid {
                        edit = edit.text_color(p.red);
                    }
                    let mut output = edit.show(ui);
                    let f = output.response;
                    if !editing_existing
                        && f.gained_focus()
                        && ui.input(|i| i.key_pressed(Key::Tab))
                    {
                        // Typing after Tab replaces the suggestion. Enter keeps it.
                        output.state.cursor.set_char_range(Some(
                            egui::text::CCursorRange::select_all(&output.galley),
                        ));
                        output.state.store(ui.ctx(), f.id);
                    }
                    if f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        submit = true;
                    }
                    if let Some(a) = detected_addr {
                        ui.label(
                            RichText::new(tag_type_label(a))
                                .monospace()
                                .size(11.5)
                                .color(p.blue),
                        );
                    }
                });
                ui.end_row();

                ui.label(label("Inicial", 12.0, p.sub));
                let editable = !aggregate || !self.inspector.tag_initial.is_empty();
                let f = ui.add(
                    TextEdit::singleline(&mut self.inspector.tag_initial)
                        .interactive(editable)
                        .desired_width(175.0)
                        .hint_text(if aggregate {
                            "Por membro"
                        } else {
                            "Opcional (ex.: TRUE, 10, T#2s)"
                        }),
                );
                if f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    submit = true;
                }
                ui.end_row();

                ui.label(label("Comentário", 12.0, p.sub));
                let f = ui.add(
                    TextEdit::singleline(&mut self.inspector.tag_comment)
                        .desired_width(175.0)
                        .hint_text("Descrição da variável"),
                );
                if f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    submit = true;
                }
                ui.end_row();
            });

        if !aggregate && addr_assist.status == AddressStatus::Invalid {
            ui.label(
                RichText::new("Endereço inválido para o perfil atual.")
                    .size(12.0)
                    .color(p.red),
            );
        } else if !aggregate
            && !self.inspector.tag_address.trim().is_empty()
            && !addr_assist.suggestions.is_empty()
            && detected_addr.is_none()
        {
            ui.horizontal_wrapped(|ui| {
                for suggestion in &addr_assist.suggestions {
                    if ui.small_button(suggestion).clicked() {
                        self.inspector.tag_address = suggestion.clone();
                    }
                }
            });
        }
        if let Some(err) = &self.inspector.tag_form_error {
            ui.label(RichText::new(err).size(12.0).color(p.red));
        }
        let mut rename = false;
        let mut create_new = false;
        ui.horizontal_wrapped(|ui| {
            let accent = self.look.accent(ui.visuals().dark_mode).unwrap_or(p.blue);
            if renaming {
                if ui.add(button("Renomear tag", accent)).clicked() {
                    rename = true;
                }
                if ui
                    .button("Criar nova tag")
                    .on_hover_text("Mantém a tag atual e cria outra com o nome digitado")
                    .clicked()
                {
                    create_new = true;
                }
            } else {
                let btn_label = if editing_existing {
                    self.look.term("Atualizar tag")
                } else {
                    self.look.term("Adicionar tag")
                };
                if ui.add(button(btn_label, accent)).clicked() {
                    submit = true;
                }
            }
            if ui.button("Limpar").clicked() {
                self.inspector.clear_tag_form();
            }
        });
        if rename || (renaming && submit) {
            let old = original.unwrap_or_default();
            let name = self.inspector.tag_name.trim().to_owned();
            let addr = self.inspector.tag_address.clone();
            let init = self.inspector.tag_initial.clone();
            let comm = self.inspector.tag_comment.clone();
            match self.apply_tag_rename(&old, &name, Some((&addr, &init, &comm))) {
                Ok(()) => self.inspector.tag_form_error = None,
                Err(err) => self.inspector.tag_form_error = Some(err),
            }
        } else if create_new {
            let name = self.inspector.tag_name.trim().to_owned();
            if self.editor.project.tags.contains_key(&name) {
                self.inspector.tag_form_error = Some(format!(
                    "Já existe uma tag com o nome '{name}'; use Renomear tag ou escolha outro nome."
                ));
            } else {
                let addr = self.inspector.tag_address.clone();
                let init = self.inspector.tag_initial.clone();
                let comm = self.inspector.tag_comment.clone();
                match self.upsert_tag(&name, &addr, &init, &comm) {
                    Ok(()) => {
                        self.inspector.clear_tag_form();
                        self.log(format!("Tag '{name}' salva"), false);
                    }
                    Err(err) => self.inspector.tag_form_error = Some(err),
                }
            }
        } else if submit {
            let name = self.inspector.tag_name.trim().to_owned();
            let addr = self.inspector.tag_address.clone();
            let init = self.inspector.tag_initial.clone();
            let comm = self.inspector.tag_comment.clone();
            match self.upsert_tag(&name, &addr, &init, &comm) {
                Ok(()) => {
                    self.inspector.tag_form_error = None;
                    if editing_existing {
                        self.inspector.tag_editing = Some(name.clone());
                    } else {
                        self.inspector.clear_tag_form();
                    }
                    self.log(format!("Tag '{name}' salva"), false);
                }
                Err(err) => self.inspector.tag_form_error = Some(err),
            }
        }
    }

    pub(super) fn sync_properties(&mut self) {
        let cursor_changed = !self.inspector.synced_initialized
            || self.inspector.synced_cursor != self.editor.selected;
        self.inspector.synced_cursor = self.editor.selected.clone();
        self.inspector.synced_initialized = true;
        if cursor_changed {
            self.inspector.quick_tag_name = None;
            self.inspector.quick_tag_error = None;
        }

        let project_comment = self
            .editor
            .project
            .program
            .rungs
            .get(self.editor.selected.rung)
            .map(|r| r.comment.clone())
            .unwrap_or_default();
        if cursor_changed || project_comment != self.inspector.synced_rung_comment {
            self.inspector.rung_comment = project_comment.clone();
        }
        self.inspector.synced_rung_comment = project_comment;

        let project_element = self
            .editor
            .selected
            .element(&self.editor.project.program)
            .cloned();
        let element_changed = cursor_changed || project_element != self.inspector.synced_element;
        if element_changed {
            if let Some(Element::Block { op, args }) = &project_element {
                self.inspector.op = op.clone();
                self.inspector.args = args.join(", ");
                self.inspector.primary_operand = args.first().cloned().unwrap_or_default();
                self.inspector.preset = args.get(1).cloned().unwrap_or_default();
                self.inspector.extra_args = if args.len() > 2 {
                    args[2..].join(", ")
                } else {
                    String::new()
                };
            } else {
                self.inspector.op.clear();
                self.inspector.args.clear();
                self.inspector.primary_operand.clear();
                self.inspector.preset.clear();
                self.inspector.extra_args.clear();
            }
        }
        self.inspector.synced_element = project_element;

        let primary_trimmed = self.inspector.primary_operand.trim().to_owned();
        if self
            .editor
            .project
            .tags
            .contains_key(structured::base(&primary_trimmed))
            && tag_token(&self.editor.project, &primary_trimmed).is_some()
        {
            let meta = self
                .editor
                .project
                .tag_meta
                .get(&primary_trimmed)
                .cloned()
                .unwrap_or_default();
            let tag_changed = cursor_changed
                || element_changed
                || self.inspector.selected_tag_name.as_deref() != Some(primary_trimmed.as_str());
            let meta_changed = meta != self.inspector.synced_tag_meta;
            if tag_changed || meta_changed {
                self.inspector.selected_tag_name = Some(primary_trimmed);
                self.inspector.selected_tag_initial = meta.initial.clone().unwrap_or_default();
                self.inspector.selected_tag_comment = meta.comment.clone();
            }
            self.inspector.synced_tag_meta = meta;
        } else {
            self.inspector.selected_tag_name = None;
            self.inspector.selected_tag_initial.clear();
            self.inspector.selected_tag_comment.clear();
            self.inspector.synced_tag_meta = TagMeta::default();
        }
    }

    fn composed_property_args(&self) -> String {
        let canonical = clp_ladder::canonical_op(&self.editor.project.profile, &self.inspector.op);
        match element_form_kind(&canonical) {
            ElementFormKind::Single => self.inspector.primary_operand.trim().to_owned(),
            ElementFormKind::Timer | ElementFormKind::Counter => {
                let mut parts = Vec::new();
                let first = self.inspector.primary_operand.trim();
                let second = self.inspector.preset.trim();
                let extra = self.inspector.extra_args.trim();
                if !first.is_empty() || !second.is_empty() || !extra.is_empty() {
                    parts.push(first.to_owned());
                }
                if !second.is_empty() || !extra.is_empty() {
                    parts.push(second.to_owned());
                }
                if !extra.is_empty() {
                    for part in extra.split(',') {
                        let t = part.trim();
                        if !t.is_empty() {
                            parts.push(t.to_owned());
                        }
                    }
                }
                parts.join(", ")
            }
            ElementFormKind::General => self.inspector.args.trim().to_owned(),
        }
    }

    pub(super) fn sidebar_properties(&mut self, ui: &mut Ui) {
        self.sync_properties();
        let p = palette(ui);
        let rung_index = self.editor.selected.rung;
        let selected_kind = self
            .editor
            .selected
            .element(&self.editor.project.program)
            .cloned();

        match selected_kind {
            Some(Element::Block { .. }) => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(label(
                        format!(
                            "Rede {:02} · {}",
                            rung_index + 1,
                            clp_ladder::op_mnemonic(
                                &self.editor.project.profile,
                                &self.inspector.op
                            )
                        ),
                        15.0,
                        p.ink,
                    ));
                    ui.label(
                        RichText::new(edit::hint(&self.inspector.op))
                            .size(12.0)
                            .color(p.sub),
                    );
                });

                // Live value preview for the primary operand if it resolves to an address.
                let primary_tok = self.inspector.primary_operand.trim().to_owned();
                if !primary_tok.is_empty()
                    && self.compiled == Some(self.editor.revision)
                    && let Ok(addr) = clp_ladder::resolve_typed_with_index(
                        &self.editor.project.profile,
                        &self.editor.project.tags,
                        &self.editor.project.udts,
                        &primary_tok,
                        &|a| self.sim.plc.memory.read(a),
                    )
                {
                    let (live_text, live_color) = self.format_live_tag_value(addr, p);
                    let formatted = self.editor.project.profile.format(addr);
                    Frame::NONE
                        .fill(p.pale)
                        .corner_radius(6.0)
                        .inner_margin(Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.monospace(&formatted);
                                ui.label(
                                    RichText::new(tag_type_label(addr))
                                        .monospace()
                                        .size(11.5)
                                        .color(p.blue),
                                );
                                ui.label(label("Ao vivo:", 12.0, p.sub));
                                ui.label(
                                    RichText::new(live_text)
                                        .monospace()
                                        .size(12.5)
                                        .color(live_color),
                                );
                            });
                        });
                    ui.add_space(4.0);
                }

                let mut apply_element = false;
                let prev_op = self.inspector.op.clone();
                let mut open_card = None;
                ui.horizontal(|ui| {
                    ui.label(label("Instrução", 12.5, p.sub));
                    let profile = &self.editor.project.profile;
                    let selected = clp_ladder::op_mnemonic(profile, &self.inspector.op);
                    ComboBox::from_id_salt("prop_op")
                        .selected_text(selected)
                        .show_ui(ui, |ui| {
                            for op in &profile.instructions {
                                let label = clp_ladder::op_mnemonic(profile, op);
                                ui.selectable_value(&mut self.inspector.op, op.clone(), label);
                            }
                        });
                    if self.look.help_badges()
                        && ui
                            .small_button("?")
                            .on_hover_text("Abrir a carta desta instrução")
                            .clicked()
                    {
                        open_card = Some(clp_ladder::canonical_op(profile, &self.inspector.op));
                    }
                });
                if let Some(op) = open_card {
                    let now = ui.input(|i| i.time);
                    self.open_instruction_card(&op, now);
                }
                if self.inspector.op != prev_op {
                    // Keep args synchronized when switching between single/timer/counter/general.
                    let prev_canonical =
                        clp_ladder::canonical_op(&self.editor.project.profile, &prev_op);
                    let joined = match element_form_kind(&prev_canonical) {
                        ElementFormKind::Single => self.inspector.primary_operand.clone(),
                        ElementFormKind::Timer | ElementFormKind::Counter => {
                            let mut parts = vec![self.inspector.primary_operand.clone()];
                            if !self.inspector.preset.trim().is_empty() {
                                parts.push(self.inspector.preset.clone());
                            }
                            if !self.inspector.extra_args.trim().is_empty() {
                                parts.push(self.inspector.extra_args.clone());
                            }
                            parts.join(", ")
                        }
                        ElementFormKind::General => self.inspector.args.clone(),
                    };
                    self.inspector.args = joined.clone();
                    let split: Vec<String> = joined
                        .split(',')
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty())
                        .collect();
                    self.inspector.primary_operand = split.first().cloned().unwrap_or_default();
                    self.inspector.preset = split.get(1).cloned().unwrap_or_default();
                    self.inspector.extra_args = if split.len() > 2 {
                        split[2..].join(", ")
                    } else {
                        String::new()
                    };
                }

                let canonical_op =
                    clp_ladder::canonical_op(&self.editor.project.profile, &self.inspector.op);
                let form_kind = element_form_kind(&canonical_op);
                let combined_before = self.composed_property_args();
                let assist = edit::assist_operands(
                    &self.inspector.op,
                    &combined_before,
                    &self.editor.project.profile,
                    &self.editor.project.tags,
                    &self.editor.project.udts,
                );
                let has_invalid = assist.invalid.is_some();

                match form_kind {
                    ElementFormKind::Single => {
                        ui.horizontal(|ui| {
                            ui.label(label("Operando", 12.5, p.sub));
                            let mut edit_box =
                                TextEdit::singleline(&mut self.inspector.primary_operand)
                                    .desired_width(180.0)
                                    .hint_text("Tag ou endereço (ex.: START, I0.0)");
                            if has_invalid {
                                edit_box = edit_box.text_color(p.red);
                            }
                            let field = ui.add(edit_box);
                            if field.has_focus()
                                && !assist.suggestions.is_empty()
                                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Tab))
                            {
                                self.inspector.primary_operand = assist.suggestions[0].0.clone();
                            }
                            if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                apply_element = true;
                            }
                        });
                    }
                    ElementFormKind::Timer | ElementFormKind::Counter => {
                        let is_timer = form_kind == ElementFormKind::Timer;
                        egui::Grid::new("prop_timer_counter")
                            .num_columns(2)
                            .spacing(vec2(8.0, 4.0))
                            .show(ui, |ui| {
                                ui.label(label(
                                    if is_timer { "Temporizador" } else { "Contador" },
                                    12.5,
                                    p.sub,
                                ));
                                let f1 = ui.add(
                                    TextEdit::singleline(&mut self.inspector.primary_operand)
                                        .desired_width(160.0)
                                        .hint_text(if is_timer { "Ex.: T0" } else { "Ex.: C0" }),
                                );
                                if f1.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                    apply_element = true;
                                }
                                ui.end_row();

                                ui.label(label(
                                    if is_timer {
                                        "Preset (PT)"
                                    } else {
                                        "Preset (PV)"
                                    },
                                    12.5,
                                    p.sub,
                                ));
                                let f2 = ui.add(
                                    TextEdit::singleline(&mut self.inspector.preset)
                                        .desired_width(160.0)
                                        .hint_text(if is_timer {
                                            "Ex.: T#3s ou T#500ms"
                                        } else {
                                            "Ex.: 5"
                                        }),
                                );
                                if f2.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                    apply_element = true;
                                }
                                ui.end_row();

                                ui.label(label(
                                    if is_timer {
                                        "Reset (opc.)"
                                    } else {
                                        "Extras (opc.)"
                                    },
                                    12.5,
                                    p.sub,
                                ));
                                let f3 = ui.add(
                                    TextEdit::singleline(&mut self.inspector.extra_args)
                                        .desired_width(160.0)
                                        .hint_text("Opcional"),
                                );
                                if f3.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                    apply_element = true;
                                }
                                ui.end_row();
                            });
                    }
                    ElementFormKind::General => {
                        ui.label(label("Operandos", 12.5, p.sub));
                        let mut edit_box = TextEdit::singleline(&mut self.inspector.args)
                            .desired_width(ui.available_width())
                            .hint_text("Separe os operandos por vírgula");
                        if has_invalid {
                            edit_box = edit_box.text_color(p.red);
                        }
                        let field = ui.add(edit_box);
                        if field.has_focus()
                            && !assist.suggestions.is_empty()
                            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Tab))
                        {
                            self.inspector.args = edit::replace_last_operand(
                                &self.inspector.args,
                                &assist.suggestions[0].0,
                            );
                        }
                        if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            apply_element = true;
                        }
                    }
                }

                let combined = self.composed_property_args();
                let op_now = self.inspector.op.clone();
                let assist_now = edit::assist_operands(
                    &op_now,
                    &combined,
                    &self.editor.project.profile,
                    &self.editor.project.tags,
                    &self.editor.project.udts,
                );
                if let Some(bad) = &assist_now.invalid {
                    ui.label(
                        RichText::new(format!("Operando inválido: {bad}"))
                            .size(12.0)
                            .color(p.red),
                    );
                }
                if let Some((arg_index, candidate)) = unknown_tag_candidate(
                    &op_now,
                    &combined,
                    &self.editor.project.profile,
                    &self.editor.project.tags,
                ) && self
                    .inline_tag_creator_ui(ui, &op_now, &combined, arg_index, &candidate)
                    .is_some()
                {
                    apply_element = true;
                }
                if !assist_now.suggestions.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        for (insert, caption) in assist_now.suggestions.iter().take(6) {
                            if ui
                                .small_button(caption)
                                .on_hover_text("Clique para preencher operando")
                                .clicked()
                            {
                                match form_kind {
                                    ElementFormKind::Single => {
                                        self.inspector.primary_operand = insert.clone();
                                    }
                                    ElementFormKind::Timer | ElementFormKind::Counter => {
                                        if self.inspector.primary_operand.trim().is_empty() {
                                            self.inspector.primary_operand = insert.clone();
                                        } else {
                                            self.inspector.extra_args = edit::replace_last_operand(
                                                &self.inspector.extra_args,
                                                insert,
                                            );
                                        }
                                    }
                                    ElementFormKind::General => {
                                        self.inspector.args = edit::replace_last_operand(
                                            &self.inspector.args,
                                            insert,
                                        );
                                    }
                                }
                            }
                        }
                    });
                }

                ui.add_space(4.0);
                if ui.add(button("Aplicar elemento", p.blue)).clicked() {
                    apply_element = true;
                }
                if apply_element && self.commit_text() {
                    let args_str = self.composed_property_args();
                    let code = format!("{}({})", self.inspector.op, args_str);
                    if let Some(d) = self.record_result(Diagram::parse_for_profile(
                        &code,
                        &self.editor.project.profile,
                    )) && let [r] = d.rungs.as_slice()
                        && let [el] = r.elements.as_slice()
                    {
                        self.editor.insert(el.clone(), true);
                        self.inspector.synced_element = self
                            .editor
                            .selected
                            .element(&self.editor.project.program)
                            .cloned();
                        self.source = formatted_program(&self.editor.project);
                    }
                }
            }
            Some(Element::Parallel(paths)) => {
                ui.label(label(
                    format!(
                        "Rede {:02} · Junção paralela ({} ramos)",
                        rung_index + 1,
                        paths.len()
                    ),
                    15.0,
                    p.ink,
                ));
                ui.horizontal_wrapped(|ui| {
                    if ui.button("+ Adicionar ramo").clicked() && self.commit_text() {
                        self.editor.branch();
                        self.source = formatted_program(&self.editor.project);
                    }
                });
            }
            None => {
                ui.label(label(
                    format!("Rede {:02} · Posição vazia", rung_index + 1),
                    15.0,
                    p.ink,
                ));
                self.explain(
                    ui,
                    "Selecione um elemento na rede para editar suas propriedades.",
                    12.5,
                    p.sub,
                );
                if ui.button("Inserir contato NA").clicked() {
                    self.new_block("NO");
                }
            }
        }

        ui.collapsing("Tags, arrays e tipos personalizados", |ui| {
            self.tag_form(ui)
        });
        // Rung comment editor (always available when a rung exists).
        if rung_index < self.editor.project.program.rungs.len() {
            ui.add_space(6.0);
            ui.separator();
            ui.label(label("Comentário da rede", 13.5, p.ink));
            let mut save_comment = false;
            let field = ui.add(
                TextEdit::singleline(&mut self.inspector.rung_comment)
                    .desired_width(ui.available_width())
                    .hint_text("Descreva a função desta rede…"),
            );
            if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                save_comment = true;
            }
            if ui.button("Salvar comentário").clicked() {
                save_comment = true;
            }
            if save_comment && self.commit_text() {
                let text = self.inspector.rung_comment.trim().to_owned();
                self.editor.change(|proj, _| {
                    if let Some(r) = proj.program.rungs.get_mut(rung_index) {
                        r.comment = text.clone();
                    }
                });
                self.inspector.rung_comment = text.clone();
                self.inspector.synced_rung_comment = text;
                self.source = formatted_program(&self.editor.project);
            }
        }

        // Linked tag metadata editor when the primary operand is a defined tag.
        if let Some(tag_name) = self.inspector.selected_tag_name.clone()
            && let Some(addr_str) = tag_token(&self.editor.project, &tag_name)
        {
            ui.add_space(6.0);
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.label(label(format!("Tag {tag_name}"), 13.5, p.ink));
                ui.monospace(&addr_str);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("Abrir tabela").clicked() {
                        self.inspector.tag_editing = Some(tag_name.clone());
                        self.inspector.tag_name = tag_name.clone();
                        self.inspector.tag_address = addr_str.clone();
                        self.inspector.tag_initial = self.inspector.selected_tag_initial.clone();
                        self.inspector.tag_comment = self.inspector.selected_tag_comment.clone();
                        self.reveal(Pane::Tags);
                    }
                });
            });
            let mut save_tag_meta = false;
            egui::Grid::new("prop_tag_meta")
                .num_columns(2)
                .spacing(vec2(8.0, 4.0))
                .show(ui, |ui| {
                    ui.label(label("Valor inicial", 12.0, p.sub));
                    let f1 = ui.add(
                        TextEdit::singleline(&mut self.inspector.selected_tag_initial)
                            .desired_width(160.0)
                            .hint_text("Opcional"),
                    );
                    if f1.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        save_tag_meta = true;
                    }
                    ui.end_row();

                    ui.label(label("Comentário", 12.0, p.sub));
                    let f2 = ui.add(
                        TextEdit::singleline(&mut self.inspector.selected_tag_comment)
                            .desired_width(160.0)
                            .hint_text("Descrição da tag"),
                    );
                    if f2.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        save_tag_meta = true;
                    }
                    ui.end_row();
                });
            if ui.button("Salvar metadados da tag").clicked() {
                save_tag_meta = true;
            }
            if save_tag_meta {
                let init = self.inspector.selected_tag_initial.clone();
                let comm = self.inspector.selected_tag_comment.clone();
                if let Err(err) = self.upsert_tag(&tag_name, &addr_str, &init, &comm) {
                    self.log(err, true);
                } else {
                    let saved = self
                        .editor
                        .project
                        .tag_meta
                        .get(&tag_name)
                        .cloned()
                        .unwrap_or_default();
                    self.inspector.selected_tag_initial = saved.initial.clone().unwrap_or_default();
                    self.inspector.selected_tag_comment = saved.comment.clone();
                    self.inspector.synced_tag_meta = saved;
                    self.log(format!("Tag '{tag_name}' atualizada"), false);
                }
            }
        }
    }

    #[cfg(test)]
    pub(super) fn inspector_set_preset_and_comment_for_test(
        &mut self,
        preset: &str,
        comment: &str,
    ) {
        self.inspector.preset = preset.to_owned();
        self.inspector.rung_comment = comment.to_owned();
    }

    #[cfg(test)]
    pub(super) fn inspector_set_primary_for_test(&mut self, primary: &str) {
        self.inspector.primary_operand = primary.to_owned();
    }

    #[cfg(test)]
    pub(super) fn inspector_set_selected_tag_meta_for_test(
        &mut self,
        initial: &str,
        comment: &str,
    ) {
        self.inspector.selected_tag_initial = initial.to_owned();
        self.inspector.selected_tag_comment = comment.to_owned();
    }

    #[cfg(test)]
    pub(super) fn inspector_selected_tag_meta_for_test(&self) -> (&str, &str) {
        (
            &self.inspector.selected_tag_initial,
            &self.inspector.selected_tag_comment,
        )
    }

    #[cfg(test)]
    pub(super) fn inspector_set_tag_form_for_test(
        &mut self,
        editing: Option<&str>,
        name: &str,
        address: &str,
        initial: &str,
        comment: &str,
    ) {
        self.inspector.tag_editing = editing.map(str::to_owned);
        self.inspector.tag_name = name.to_owned();
        self.inspector.tag_address = address.to_owned();
        self.inspector.tag_initial = initial.to_owned();
        self.inspector.tag_comment = comment.to_owned();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_history_follows_a_rename_even_with_an_alias_and_new_address()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::free("Histórico", "siemens")?;
        project.tags.insert("START".into(), "I0.0".into());
        project.tags.insert("ALIAS".into(), "I0.0".into());
        project.program = "NO(START) COIL(Q0.0)".parse()?;
        let mut app = Workbench::new(project)?;
        app.inspector_set_tag_form_for_test(Some("START"), "PARTIDA", "I0.1", "TRUE", "Liga");
        app.apply_tag_rename("START", "PARTIDA", Some(("I0.1", "TRUE", "Liga")))?;
        for (undo, name, address, initial, comment) in [
            (true, "START", "I0.0", "", ""),
            (false, "PARTIDA", "I0.1", "TRUE", "Liga"),
        ] {
            app.edit_history(undo);
            let form = &app.inspector;
            assert_eq!(form.tag_editing.as_deref(), Some(name));
            assert_eq!(form.tag_name, name);
            assert_eq!(form.tag_address, address);
            assert_eq!(form.tag_initial, initial);
            assert_eq!(form.tag_comment, comment);
            assert_eq!(form.selected_tag_name.as_deref(), Some(name));
            assert_eq!(form.selected_tag_initial, initial);
            assert_eq!(form.selected_tag_comment, comment);
        }
        Ok(())
    }

    #[test]
    fn rename_tag_form_rejects_address_outside_installed_hardware()
    -> Result<(), Box<dyn std::error::Error>> {
        use clp_scenario::{HardwareConfig, HardwareModule};

        let mut project = Project::free("Rack rename", "siemens")?;
        project.tags.insert("FALHA".into(), "I0.0".into());
        project.set_hardware(HardwareConfig::new().with_module(HardwareModule::new(1, "di8")))?;
        let mut app = Workbench::new(project)?;
        let before = app.editor.project.clone();
        let revision = app.editor.revision;
        let error = app
            .apply_tag_rename("FALHA", "FALHA_2", Some(("I2.0", "", "")))
            .err()
            .ok_or("renomear tag para fora do rack deveria falhar")?;
        assert!(error.contains("configuração de hardware"), "{error}");
        assert_eq!(app.editor.project, before);
        assert_eq!(app.editor.revision, revision);

        app.apply_tag_rename("FALHA", "FALHA_2", Some(("I0.7", "", "")))?;
        assert_eq!(
            app.editor.project.tags.get("FALHA_2").map(String::as_str),
            Some("I0.7")
        );
        Ok(())
    }

    #[test]
    fn tag_history_preserves_unrelated_drafts_and_clears_a_removed_selection()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut app = Workbench::new(Project::free("Histórico", "siemens")?)?;
        app.upsert_tag("AUX", "M0.0", "", "")?;
        app.inspector_set_tag_form_for_test(Some("AUX"), "OUTRO", "M0.1", "TRUE", "Rascunho");
        app.editor.add_rung();
        app.edit_history(true);
        assert_eq!(app.inspector.tag_name, "OUTRO");
        assert_eq!(app.inspector.tag_comment, "Rascunho");
        app.edit_history(true);
        assert!(app.inspector.tag_editing.is_none());
        assert!(app.inspector.tag_name.is_empty());
        assert!(app.inspector.tag_address.is_empty());
        assert!(app.inspector.tag_initial.is_empty());
        assert!(app.inspector.tag_comment.is_empty());
        Ok(())
    }
}
