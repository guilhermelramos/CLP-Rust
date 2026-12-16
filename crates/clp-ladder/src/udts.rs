//! User-defined structured types stored in the project RON file.
use crate::Error;
use crate::compile::identifier;
use clp_core::{Address, DataType};
use clp_profiles::Profile;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One structured type: scalar fields in deterministic name order.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct UdtDef {
    #[serde(deserialize_with = "crate::unique::udt_fields")]
    pub fields: BTreeMap<String, DataType>,
}

/// User-defined structured types, keyed by type name.
pub type UdtDefs = BTreeMap<String, UdtDef>;

/// A tag of a structured type with its fields assigned to memory addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UdtDecl {
    pub type_name: String,
    pub fields: BTreeMap<String, Address>,
}

impl UdtDecl {
    pub fn address(&self, field: &str) -> Option<Address> {
        self.fields.get(field).copied()
    }

    pub fn addresses(&self) -> impl Iterator<Item = Address> + '_ {
        self.fields.values().copied()
    }
}

/// Validate type and field names against the profile and reserved words.
pub fn validate_udts(profile: &Profile, definitions: &UdtDefs) -> Result<(), Error> {
    for (name, definition) in definitions {
        if !identifier(name) || crate::literal(name).is_some() || profile.address(name).is_ok() {
            return Err(Error::Tag(format!(
                "Tipo UDT '{name}': nome reservado ou inválido"
            )));
        }
        if definition.fields.is_empty() {
            return Err(Error::Tag(format!("Tipo UDT '{name}': sem campos")));
        }
        for field in definition.fields.keys() {
            if !identifier(field) || crate::literal(field).is_some() {
                return Err(Error::Tag(format!(
                    "Campo '{field}' inválido no tipo UDT '{name}'"
                )));
            }
        }
    }
    Ok(())
}
