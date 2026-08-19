use derive_more::Display;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use ts_rs::TS;

/// Standard text field for prose.
#[derive(Clone, Debug, Default, Display, Serialize, Deserialize, JsonSchema, TS)]
#[serde(transparent)]
#[ts(type = "string")]
pub struct Text {
    pub value: String,
}

/// One-line label field for names, etc
#[derive(Clone, Debug, Default, Display, Serialize, Deserialize, JsonSchema, TS)]
#[serde(transparent)]
#[ts(type = "string")]
pub struct Label {
    pub value: String,
}

/// Naming structure for a lore entity.
/// Supports simple names (e.g. `"Gandalf"`) or base+alts (`{ base: "Gandalf" alts: ["Grey Pilgrim", "Mithrandir"] }`)
#[derive(Debug, Clone, Serialize, TS)]
pub struct Name {
    /// "Canonical" term used in e.g. labels
    pub base: String,
    /// Synonyms, nicknames, lead-in terms
    pub alts: Vec<String>,
}

impl Name {
    pub fn new(base: String) -> Self {
        Name {
            base,
            alts: Vec::new(),
        }
    }

    pub fn with_alt(mut self, alt_name: String) -> Self {
        self.alts.push(alt_name);
        self
    }
}

impl std::fmt::Display for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.base.fmt(f)
    }
}

impl<'de> Deserialize<'de> for Name {
    fn deserialize<D>(d: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        // Accept a plain string for simple names.
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr {
            Simple(String),
            Full {
                base: String,
                #[serde(default)]
                alts: Vec<String>,
            },
        }
        match Repr::deserialize(d)? {
            Repr::Simple(base) => Ok(Name::new(base)),
            Repr::Full { base, alts } => Ok(Name { base, alts }),
        }
    }
}

impl JsonSchema for Name {
    fn schema_name() -> Cow<'static, str> {
        "Name".into()
    }

    fn schema_id() -> Cow<'static, str> {
        concat!(module_path!(), "::Name").into()
    }

    fn json_schema(_gen: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "anyOf": [
                { "type": "string" },
                {
                    "type": "object",
                    "properties": {
                        "base": { "type": "string", "description": "Canonical term used in labels" },
                        "alts": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "Synonyms, nicknames, lead-in terms"
                        }
                    },
                    "required": ["base"]
                }
            ]
        })
    }
}

// impl Validate for Name {
//     fn validate_with(&self, _: &mut crate::field::Validation) {}
// }

// impl Validate for Text {
//     fn validate_with(&self, validation: &mut Validation) {
//         if self.value.chars().count() > 1024 {
//             validation.push_issue("Max text length is 1024 characters.")
//         }
//     }
// }
//
// impl Validate for Label {
//     fn validate_with(&self, validation: &mut Validation) {
//         if self.value.chars().count() > 128 {
//             validation.push_issue("Max label length is 128 characters.")
//         }
//     }
// }
//
// impl<T: Validate> Validate for Option<T> {
//     fn validate_with(&self, validation: &mut Validation) {
//         if let Some(val) = self {
//             val.validate_with(validation)
//         }
//     }
// }
