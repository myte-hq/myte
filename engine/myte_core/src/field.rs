//! Data field types for campaign structures.

use std::borrow::Cow;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::campaign::Label;

/// Target line width for in-engine formatting.
/// Mostly improves legibility in agent context (and thus output), and command messages etc.
const LINE_WIDTH: usize = 80;

/// Standard text field for prose.
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema, TS)]
#[serde(transparent)]
#[ts(type = "string")]
pub struct TextField {
    /// The text content.
    text: String,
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

impl Label for TextField {
    fn label(&self) -> Cow<'_, str> {
        unicode_ellipsis::truncate_str(self.as_str(), LINE_WIDTH)
    }
}

/// One-line text field for names, etc - 80 character cap.
/// The type is set up so that all input is automatically truncated.
#[derive(Clone, Debug, Default, JsonSchema, TS)]
#[ts(type = "string")]
#[schemars(with = "String")]
pub struct LineField {
    /// The line content.
    text: String,
}

impl LineField {
    pub fn as_str(&self) -> &str {
        &self.text
    }
}

impl From<&str> for LineField {
    fn from(text: &str) -> Self {
        LineField {
            text: unicode_ellipsis::truncate_str(text, LINE_WIDTH).to_string(),
        }
    }
}

impl From<String> for LineField {
    fn from(text: String) -> Self {
        let text = match unicode_ellipsis::truncate_str(&text, LINE_WIDTH) {
            Cow::Borrowed(_) => text,
            Cow::Owned(cut) => cut,
        };
        LineField { text }
    }
}

impl std::fmt::Display for LineField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.text.fmt(f)
    }
}

impl Label for LineField {
    fn label(&self) -> Cow<'_, str> {
        // Invariant: Constructors auto-trim input.
        self.as_str().into()
    }
}

impl Serialize for LineField {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        unicode_ellipsis::truncate_str(&self.text, LINE_WIDTH).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for LineField {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        Ok(LineField::from(String::deserialize(deserializer)?))
    }
}

/// Naming structure for a lore entry. Allows for alternative names.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct NameField {
    /// Primary name, used as label.
    base: String,
    /// Alternative names, used for querying.
    alts: Vec<String>,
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

impl Label for NameField {
    fn label(&self) -> Cow<'_, str> {
        self.as_str().into()
    }
}
