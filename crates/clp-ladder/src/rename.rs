//! Renaming tags across a Ladder program and its tag table.
use crate::compile::identifier;
use crate::pou::{Pou, PouBody};
use crate::{Diagram, Element, Error, Tags, literal};
use clp_profiles::Profile;
use std::collections::BTreeSet;

/// Rename a global tag inside a user POU's Ladder body, leaving interface
/// variable names (including local FB instances) untouched.
pub fn rename_pou_tag(pou: &mut Pou, old: &str, new: &str, profile: &Profile) {
    let pins: BTreeSet<String> = pou
        .interface
        .iter()
        .map(|(_, var)| var.name.clone())
        .collect();
    if let PouBody::Ladder(diagram) = &mut pou.body {
        for rung in &mut diagram.rungs {
            rewrite_elements(&mut rung.elements, old, new, &pins, profile);
        }
    }
}

/// Rename `old` to `new` in `tags` and in every operand of `diagram`.
///
/// Comments, flow names (`LABEL`, `JMP`, `CALL`, `SUBROUTINE`), FB names and
/// formal FB pins are preserved. Inside an FB body, operands naming one of the
/// block's pins are not renamed, while references to global tags are. The
/// operation is atomic: on error neither `diagram` nor `tags` changes.
pub fn rename_tag(
    diagram: &mut Diagram,
    tags: &mut Tags,
    profile: &Profile,
    old: &str,
    new: &str,
) -> Result<(), Error> {
    if !identifier(new) {
        return Err(Error::Invalid(format!(
            "Nome de tag inválido: '{new}'. Use letras, números e _, começando por letra."
        )));
    }
    if literal(new).is_some() || profile.address(new).is_ok() {
        return Err(Error::Invalid(format!("Nome de tag reservado: '{new}'")));
    }
    if !tags.contains_key(old) {
        return Err(Error::Invalid(format!("Tag '{old}' não existe")));
    }
    if tags.contains_key(new) {
        return Err(Error::Invalid(format!(
            "Já existe uma tag com o nome '{new}'"
        )));
    }
    let mut declarations = Vec::new();
    collect_fb_declarations(&diagram.rungs, &mut declarations);
    if let Some((name, _)) = declarations.iter().find(|(_, pins)| pins.contains(new)) {
        return Err(Error::Invalid(format!(
            "O nome '{new}' colide com um pino do FB {name}"
        )));
    }
    rewrite_diagram(diagram, old, new, profile);
    if let Some(value) = tags.remove(old) {
        tags.insert(new.to_owned(), value);
    }
    Ok(())
}

/// Rename `old` to `new` in one operand written outside a diagram: an assertion term, a retained
/// address or a wiring token. A literal or an address of the profile never changes, and the
/// index of an array element is renamed too (`DATA[IDX]`).
pub fn rename_operand(token: &str, old: &str, new: &str, profile: &Profile) -> String {
    rename_expression(token, old, new, &BTreeSet::new(), profile)
}

fn collect_fb_declarations(rungs: &[crate::Rung], out: &mut Vec<(String, BTreeSet<String>)>) {
    for rung in rungs {
        collect_fb_elements(&rung.elements, out);
    }
}

fn collect_fb_elements(elements: &[Element], out: &mut Vec<(String, BTreeSet<String>)>) {
    for element in elements {
        match element {
            Element::Block { op, args } if op == "FB" => {
                let name = args.first().cloned().unwrap_or_default();
                let pins = args.iter().skip(1).cloned().collect();
                out.push((name, pins));
            }
            Element::Parallel(paths) => {
                for path in paths {
                    collect_fb_elements(path, out);
                }
            }
            Element::Block { .. } => {}
        }
    }
}

fn rewrite_diagram(diagram: &mut Diagram, old: &str, new: &str, profile: &Profile) {
    let mut pins = BTreeSet::new();
    for rung in &mut diagram.rungs {
        if let [Element::Block { op, args }] = rung.elements.as_slice() {
            match op.as_str() {
                "FB" => {
                    pins = args.iter().skip(1).cloned().collect();
                    continue;
                }
                "SUBROUTINE" | "END" => {
                    pins.clear();
                    continue;
                }
                _ => {}
            }
        }
        rewrite_elements(&mut rung.elements, old, new, &pins, profile);
    }
}

fn rewrite_elements(
    elements: &mut [Element],
    old: &str,
    new: &str,
    pins: &BTreeSet<String>,
    profile: &Profile,
) {
    for element in elements {
        match element {
            Element::Parallel(paths) => {
                for path in paths {
                    rewrite_elements(path, old, new, pins, profile);
                }
            }
            Element::Block { op, args } => {
                let start = match op.as_str() {
                    "JMP" | "LABEL" | "CALL" | "SUBROUTINE" | "FB" | "RET" | "END" => continue,
                    "USE" => 2,
                    "FC" => 1,
                    _ => 0,
                };
                for arg in args.iter_mut().skip(start) {
                    *arg = rename_expression(arg, old, new, pins, profile);
                }
            }
        }
    }
}

fn rename_expression(
    token: &str,
    old: &str,
    new: &str,
    pins: &BTreeSet<String>,
    profile: &Profile,
) -> String {
    if literal(token).is_some() || profile.address(token).is_ok() {
        return token.to_owned();
    }
    if let Some(open) = token.find('[') {
        if !token.ends_with(']') {
            return token.to_owned();
        }
        let base = &token[..open];
        let inner = &token[open + 1..token.len() - 1];
        if base.trim().is_empty() || inner.trim().is_empty() || inner.contains(['[', ']']) {
            return token.to_owned();
        }
        let base = rename_path(base.trim(), old, new, pins);
        let inner = rename_expression(inner.trim(), old, new, pins, profile);
        return format!("{base}[{inner}]");
    }
    if token.contains(']') {
        return token.to_owned();
    }
    rename_path(token, old, new, pins)
}

fn rename_path(token: &str, old: &str, new: &str, pins: &BTreeSet<String>) -> String {
    let end = token.find('.').unwrap_or(token.len());
    let (root, suffix) = token.split_at(end);
    if !root.is_empty() && root == old && !pins.contains(root) {
        format!("{new}{suffix}")
    } else {
        token.to_owned()
    }
}
