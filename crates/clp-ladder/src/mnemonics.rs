//! Dialect mnemonics for internal Ladder operations.
//!
//! The diagram always stores canonical internal operation names. Parsing a
//! profile's text maps vendor mnemonics to that canonical form; formatting
//! maps it back. Canonical names stay accepted everywhere so earlier `.ld`
//! files and RON projects keep working under every profile.
use clp_profiles::{Profile, Syntax};

// (canonical internal op, mnemonic shown and accepted in the profile)
const SLC: &[(&str, &str)] = &[
    ("NO", "XIC"),
    ("NC", "XIO"),
    ("COIL", "OTE"),
    ("SET", "OTL"),
    ("RESET", "OTU"),
    ("P", "ONS"),
    ("N", "OSF"),
    ("MOVE", "MOV"),
    ("EQ", "EQU"),
    ("NE", "NEQ"),
    ("GT", "GRT"),
    ("GE", "GEQ"),
    ("LT", "LES"),
    ("LE", "LEQ"),
    ("LABEL", "LBL"),
    ("SUBROUTINE", "SBR"),
    ("CALL", "JSR"),
];

const MITSUBISHI: &[(&str, &str)] = &[
    ("NO", "LD"),
    ("NC", "LDI"),
    ("COIL", "OUT"),
    ("RESET", "RST"),
    ("P", "LDP"),
    ("N", "LDF"),
    ("MOVE", "MOV"),
];

fn table(syntax: Syntax) -> &'static [(&'static str, &'static str)] {
    match syntax {
        Syntax::Slc => SLC,
        Syntax::Mitsubishi => MITSUBISHI,
        Syntax::Iec | Syntax::Siemens | Syntax::Clic => &[],
    }
}

/// Map a written mnemonic to the canonical internal operation for `profile`.
/// Canonical names and the legacy `NA`/`NF` aliases are always accepted.
/// Unrecognised words pass through uppercase so compilation can reject them
/// with the profile's normal "instruction not available" message.
pub fn canonical_op(profile: &Profile, mnemonic: &str) -> String {
    let upper = mnemonic.to_ascii_uppercase();
    match upper.as_str() {
        "NA" => return "NO".into(),
        "NF" => return "NC".into(),
        _ => {}
    }
    for &(canonical, alias) in table(profile.syntax) {
        if upper == alias {
            return canonical.into();
        }
    }
    upper
}

/// Mnemonic shown for a canonical internal operation in `profile`.
pub fn op_mnemonic(profile: &Profile, op: &str) -> String {
    let upper = op.to_ascii_uppercase();
    for &(canonical, alias) in table(profile.syntax) {
        if upper == canonical {
            return alias.into();
        }
    }
    upper
}

pub(crate) fn canonical_generic(mnemonic: &str) -> String {
    match mnemonic.to_ascii_uppercase().as_str() {
        "NA" => "NO".into(),
        "NF" => "NC".into(),
        other => other.into(),
    }
}
