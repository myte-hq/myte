//! Data field types for campaign structures.

use derive_more::Display;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Standard text field for prose.
#[derive(Clone, Debug, Default, Display, Serialize, Deserialize, JsonSchema, TS)]
#[serde(transparent)]
#[ts(type = "string")]
pub struct TextField {
    /// The text content.
    pub value: String,
}

/// One-line label field for names, etc
#[derive(Clone, Debug, Default, Display, Serialize, Deserialize, JsonSchema, TS)]
#[serde(transparent)]
#[ts(type = "string")]
pub struct LabelField {
    /// The label content.
    pub value: String,
}

/// Naming structure for a lore entry. Allows for alternative names.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct NameField {
    /// Full primary name. Used as label.
    pub base: String,
    /// Synonyms, nicknames, lead-in terms. Used in lore querying.
    pub alts: Vec<String>,
}

impl NameField {
    /// New name field with only a base name and no alternative names.
    pub fn new(base: String) -> Self {
        NameField {
            base,
            alts: Vec::new(),
        }
    }

    /// Add an alternative name.
    pub fn with_alt(mut self, alt_name: String) -> Self {
        self.alts.push(alt_name);
        self
    }
}

impl std::fmt::Display for NameField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.base.fmt(f)
    }
}
