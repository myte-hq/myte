//! Simple data shape schemas.

use std::collections::BTreeMap;

use derive_more::Display;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::document::{Document, Print};
use crate::text::Mentions;

#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
#[ts(export_to = "core/")]
pub struct Schema {
    fields: BTreeMap<String, SchemaField>,
}

impl Schema {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    /// List schema fields in name order.
    pub fn fields(&self) -> impl Iterator<Item = (&str, &SchemaField)> {
        self.fields
            .iter()
            .map(|(name, field)| (name.as_str(), field))
    }

    /// Create a schema field. Rejects if the name is taken.
    pub fn create_field(&mut self, name: &str, field: SchemaField) -> CreateField {
        if self.fields.contains_key(name) {
            CreateField::Exists
        } else {
            self.fields.insert(name.to_string(), field);
            CreateField::Inserted
        }
    }

    /// Drops a schema field, if the name exists.
    pub fn drop_field(&mut self, name: &str) -> DropField {
        if self.fields.remove(name).is_some() {
            DropField::Dropped
        } else {
            DropField::Missing
        }
    }

    /// Validate a proposed field change against this schema.
    /// This may coerce the field value type in case it *could* fit in the schema;
    /// in that case the returned `FieldValue` will be of the coerced kind.
    pub fn validate(&self, name: &str, value: FieldValue) -> Result<FieldValue, Invalid> {
        let field = self
            .fields
            .get(name)
            .ok_or_else(|| Invalid::UnknownField { key: name.into() })?;
        value.coerce(field.kind)
    }
}

/// Expresses successful validation of a single field against a schema.
#[derive(Debug, Clone, Copy, Serialize, Display)]
pub struct Valid;

/// Expresses failed validation of a single field against a schema.
#[derive(Debug, thiserror::Error)]
pub enum Invalid {
    #[error("unknown field {key}")]
    UnknownField { key: String },
    #[error("expected {expected}, found {found}")]
    UnexpectedKind {
        expected: FieldKind,
        found: FieldKind,
    },
}

#[derive(Debug, Clone)]
pub enum CreateField {
    Inserted,
    Exists,
}
impl Print for CreateField {
    fn print<'a>(&'a self, doc: &mut Document<'a>) {
        doc.paragraph(match self {
            CreateField::Inserted => "Field was created.",
            CreateField::Exists => "Field already exists; drop it first.",
        });
    }
}

#[derive(Debug, Clone)]
pub enum DropField {
    Dropped,
    Missing,
}
impl Print for DropField {
    fn print<'a>(&'a self, doc: &mut Document<'a>) {
        doc.paragraph(match self {
            DropField::Dropped => "Field was dropped.",
            DropField::Missing => "Field does not exist.",
        });
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export_to = "core/")]
pub struct SchemaField {
    /// The kind of value allowed to be stored in this field.
    pub kind: FieldKind,
    /// What to use this field for.
    pub summary: String,
}

/// Type that selects a field kind without specifying value.
#[derive(Debug, Display, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export_to = "core/")]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    #[display("text")]
    Text,
    #[display("number")]
    Number,
    #[display("integer")]
    Integer,
    #[display("boolean")]
    Boolean,
}

/// Type that can hold any kind of field value.
///
/// **Serde shape frozen.** Every stable campaign format uses this type, see [`crate::campaign`].
///
/// Wire format is a plain json scalar: "text", 123, 123.0, true.
///
/// Variant order matters: untagged derive tries variants top to bottom,
/// and f64 accepts every integral json number. Integer first keeps
/// integral literals integers when stored content loads from disk.
///
/// Float literals always land in Number, even 11.0, so serialize and
/// deserialize are exact inverses. Leniency between number and integer
/// is kind-directed and lives in `FieldValue::coerce`.
#[derive(Debug, Display, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export_to = "core/")]
#[serde(untagged)]
#[display("{_0}")]
pub enum FieldValue {
    Text(String),
    Integer(i32),
    Number(f64),
    Boolean(bool),
}

impl FieldValue {
    pub fn is_of_kind(&self, kind: &FieldKind) -> bool {
        &self.kind() == kind
    }

    pub fn kind(&self) -> FieldKind {
        match self {
            FieldValue::Text(_) => FieldKind::Text,
            FieldValue::Number(_) => FieldKind::Number,
            FieldValue::Integer(_) => FieldKind::Integer,
            FieldValue::Boolean(_) => FieldKind::Boolean,
        }
    }

    /// Coerce this value to the field's kind.
    /// Number/integer leniency: 11.0 counts as an integer, every integer is a valid number.
    pub fn coerce(self, kind: FieldKind) -> Result<FieldValue, Invalid> {
        match (kind, self) {
            (FieldKind::Text, v @ FieldValue::Text(_))
            | (FieldKind::Integer, v @ FieldValue::Integer(_))
            | (FieldKind::Number, v @ FieldValue::Number(_))
            | (FieldKind::Boolean, v @ FieldValue::Boolean(_)) => Ok(v),

            (FieldKind::Number, FieldValue::Integer(i)) => Ok(FieldValue::Number(i as f64)),

            // range guard before the cast: f64 -> i32 with `as` saturates
            // instead of failing; 11.5 keeps fract() != 0.0 and errors.
            (FieldKind::Integer, FieldValue::Number(n))
                if n.fract() == 0.0 && (-2_147_483_648.0..2_147_483_648.0).contains(&n) =>
            {
                Ok(FieldValue::Integer(n as i32))
            }

            (expected, v) => Err(Invalid::UnexpectedKind {
                expected,
                found: v.kind(),
            }),
        }
    }
}

/// Only text values take part in search; numbers and booleans never match.
impl Mentions for FieldValue {
    fn mentions(&self, needle: &str) -> bool {
        match self {
            FieldValue::Text(text) => text.mentions(needle),
            FieldValue::Integer(_) | FieldValue::Number(_) | FieldValue::Boolean(_) => false,
        }
    }
}
