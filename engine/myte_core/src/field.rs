//! Data field types for campaign structures.

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::campaign::Label;
use crate::crud::Validate;
use crate::search::Mentions;

/// Target line width for in-engine formatting.
/// Mostly improves legibility in agent context (and thus output), and command messages etc.
/// Also the hard cap for [`LineField`] input, enforced by validation.
pub(crate) const LINE_WIDTH: usize = 80;

/// Standard text field for prose.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export_to = "core/")]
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
        self.as_str().into()
    }
}

/// One-line text field for names, etc.
/// Input wider than the line width is rejected by validation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "core/")]
#[serde(transparent)]
#[ts(type = "string")]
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
            text: text.to_string(),
        }
    }
}

impl From<String> for LineField {
    fn from(text: String) -> Self {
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
        self.as_str().into()
    }
}

impl JsonSchema for LineField {
    fn schema_name() -> Cow<'static, str> {
        "LineField".into()
    }

    fn schema_id() -> Cow<'static, str> {
        concat!(module_path!(), "::LineField").into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_gen: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "description": format!(
                "One-line text. Hard cap at {LINE_WIDTH} characters; longer input is rejected."
            )
        })
    }
}

impl Validate for LineField {
    fn validate(&self) -> Vec<String> {
        let fits = matches!(
            unicode_ellipsis::truncate_str(&self.text, LINE_WIDTH),
            Cow::Borrowed(_)
        );
        if fits {
            return Vec::new();
        }
        vec![format!(
            "{} characters exceeds the {} character cap. Shorten the text.",
            unicode_ellipsis::str_width(&self.text),
            LINE_WIDTH
        )]
    }
}

impl Validate for TextField {
    fn validate(&self) -> Vec<String> {
        Vec::new()
    }
}

impl Mentions for TextField {
    fn mentions(&self, needle: &str) -> bool {
        self.text.mentions(needle)
    }
}

impl Mentions for LineField {
    fn mentions(&self, needle: &str) -> bool {
        self.text.mentions(needle)
    }
}

/// Naming structure for a lore entry. Allows for alternative names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export_to = "core/")]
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

impl Mentions for NameField {
    fn mentions(&self, needle: &str) -> bool {
        self.base.mentions(needle) || self.alts.iter().any(|alt| alt.mentions(needle))
    }
}

impl Validate for NameField {
    fn validate(&self) -> Vec<String> {
        let mut issues = Vec::new();
        if self.base.is_empty() {
            issues.push("must not be empty.".into());
        }
        if self.alts.iter().any(|alt| alt.is_empty()) {
            issues.push("alternative names must not be empty.".into());
        }
        issues
    }
}
