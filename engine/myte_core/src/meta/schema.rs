//! Simple data shape schemas.

use std::collections::BTreeMap;

use derive_more::Display;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
pub struct Schema {
    fields: BTreeMap<String, SchemaField>,
}

impl Schema {
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert a schema field. Rejects if the name is taken.
    pub fn insert_field(&mut self, name: &str, field: SchemaField) -> InsertField {
        if self.fields.contains_key(name) {
            InsertField::Exists
        } else {
            self.fields.insert(name.to_string(), field);
            InsertField::Inserted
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
    pub fn validate(&self, name: &str, value: &FieldValue) -> Result<Valid, Invalid> {
        if let Some(field) = self.fields.get(name) {
            let expected = field.kind;
            let found = value.kind();

            if found == expected {
                Ok(Valid)
            } else {
                Err(Invalid::UnexpectedKind { expected, found })
            }
        } else {
            Err(Invalid::UnknownField {
                name: name.to_string(),
            })
        }
    }
}

/// Expresses successful validation of a single field against a schema.
#[derive(Debug, Clone, Copy)]
pub struct Valid;

/// Expresses failed validation of a single field against a schema.
#[derive(Debug, thiserror::Error)]
pub enum Invalid {
    #[error("unknown field {name}")]
    UnknownField { name: String },
    #[error("expected {expected}, found {found}")]
    UnexpectedKind {
        expected: FieldKind,
        found: FieldKind,
    },
}

// /// Validation issue accumulator.
// #[derive(Debug, Default, Clone)]
// pub struct Issues {
//     inner: Vec<String>,
// }
//
// impl Issues {
//     pub fn new() -> Self {
//         Self::default()
//     }
//
//     pub fn is_empty(&self) -> bool {
//         self.inner.is_empty()
//     }
//
//     pub fn push(&mut self, issue: impl Display) {
//         self.inner.push(issue.to_string());
//     }
// }

#[derive(Debug, Clone, Display)]
pub enum InsertField {
    #[display("Schema field inserted")]
    Inserted,
    #[display("Schema field already exists; drop first")]
    Exists,
}

#[derive(Debug, Clone, Display)]
pub enum DropField {
    #[display("Schema field dropped")]
    Dropped,
    #[display("Schema field does not exist")]
    Missing,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct SchemaField {
    /// The kind of value allowed to be stored in this field.
    pub kind: FieldKind,
    /// What to use this field for.
    pub summary: String,
}

/// Type that selects a field kind without specifying value.
#[derive(Debug, Display, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[serde(rename_all = "camelCase")]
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
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
#[serde(rename_all = "camelCase")]
pub enum FieldValue {
    Text { value: String },
    Number { value: f64 },
    Integer { value: i64 },
    Boolean { value: bool },
}

impl FieldValue {
    pub fn is_of_kind(&self, kind: &FieldKind) -> bool {
        &self.kind() == kind
    }

    pub fn kind(&self) -> FieldKind {
        match self {
            FieldValue::Text { .. } => FieldKind::Text,
            FieldValue::Number { .. } => FieldKind::Number,
            FieldValue::Integer { .. } => FieldKind::Integer,
            FieldValue::Boolean { .. } => FieldKind::Boolean,
        }
    }
}
