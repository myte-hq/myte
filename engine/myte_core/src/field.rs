//! Data field types for campaign structures.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Standard text field for prose.
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema, TS)]
#[serde(transparent)]
#[ts(type = "string")]
pub struct TextField {
    /// The text content.
    pub text: String,
}

impl TextField {
    pub fn as_str(&self) -> &str {
        &self.text
    }
}

impl From<&str> for TextField {
    fn from(text: &str) -> Self {
        TextField {
            text: text.to_string(),
        }
    }
}

impl From<String> for TextField {
    fn from(text: String) -> Self {
        TextField { text }
    }
}

impl std::fmt::Display for TextField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.text.fmt(f)
    }
}

/// One-line label field for names, etc
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema, TS)]
#[serde(transparent)]
#[ts(type = "string")]
pub struct LabelField {
    /// The label content.
    pub text: String,
}

impl LabelField {
    pub fn as_str(&self) -> &str {
        &self.text
    }
}

impl From<&str> for LabelField {
    fn from(text: &str) -> Self {
        LabelField {
            text: text.to_string(),
        }
    }
}

impl From<String> for LabelField {
    fn from(text: String) -> Self {
        LabelField { text }
    }
}

impl std::fmt::Display for LabelField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.text.fmt(f)
    }
}

/// Naming structure for a lore entry. Allows for alternative names.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct NameField {
    /// Primary name, used as label.
    pub base: String,
    /// Alternative names, used for querying.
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

    pub fn as_str(&self) -> &str {
        &self.base
    }
}

impl std::fmt::Display for NameField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.base.fmt(f)
    }
}
