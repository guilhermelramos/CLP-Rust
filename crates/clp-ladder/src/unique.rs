//! Deserializers for string-keyed maps that refuse a repeated key.
//!
//! The RON parser silently keeps the last value of a repeated map key, so a hand-edited or merged
//! project would lose a definition without any warning. Each function below names the map and the
//! kind of entry so the error tells the student exactly what is repeated.
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor},
};
use std::{collections::BTreeMap, fmt, marker::PhantomData};

struct UniqueVisitor<V> {
    noun: &'static str,
    map: &'static str,
    value: PhantomData<V>,
}

impl<'de, V: Deserialize<'de>> Visitor<'de> for UniqueVisitor<V> {
    type Value = BTreeMap<String, V>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("um mapa de nomes")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Self::Value, A::Error> {
        let mut out = BTreeMap::new();
        while let Some((key, value)) = access.next_entry::<String, V>()? {
            if out.contains_key(&key) {
                return Err(serde::de::Error::custom(format!(
                    "{} '{key}' aparece duas vezes em {}",
                    self.noun, self.map
                )));
            }
            out.insert(key, value);
        }
        Ok(out)
    }
}

fn unique<'de, D, V>(
    deserializer: D,
    noun: &'static str,
    map: &'static str,
) -> Result<BTreeMap<String, V>, D::Error>
where
    D: Deserializer<'de>,
    V: Deserialize<'de>,
{
    deserializer.deserialize_map(UniqueVisitor {
        noun,
        map,
        value: PhantomData,
    })
}

macro_rules! unique_map {
    ($(#[$doc:meta])* $name:ident, $noun:literal, $map:literal) => {
        $(#[$doc])*
        pub fn $name<'de, D, V>(deserializer: D) -> Result<BTreeMap<String, V>, D::Error>
        where
            D: Deserializer<'de>,
            V: Deserialize<'de>,
        {
            unique(deserializer, $noun, $map)
        }
    };
}

unique_map!(
    /// `Project::tags`.
    tags,
    "Tag",
    "tags"
);
unique_map!(
    /// `Project::wiring`.
    wiring,
    "Sinal",
    "wiring"
);
unique_map!(
    /// `Project::tag_meta`.
    tag_meta,
    "Tag",
    "tag_meta"
);
unique_map!(
    /// `Project::udts`.
    udts,
    "Tipo",
    "udts"
);
unique_map!(
    /// `UdtDef::fields`.
    udt_fields,
    "Campo",
    "fields de um tipo (udts)"
);
unique_map!(
    /// `Scenario::tags`.
    scenario_tags,
    "Tag",
    "tags do cenário"
);
unique_map!(
    /// `Scenario::wiring`.
    scenario_wiring,
    "Sinal",
    "wiring do cenário"
);
