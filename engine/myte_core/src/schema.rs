//! Simple user-defined data schemas.

use indexmap::IndexMap;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct Schema {
    fields: IndexMap<String, SchemaField>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct SchemaField {
    /// The kind of value allowed to be stored in this field.
    kind: FieldKind,
}

/// Type that selects a field kind without specifying value.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
#[serde(rename_all = "camelCase")]
pub enum FieldKind {
    Text,
    Number,
    Integer,
    Boolean,
}

/// Type that can hold any kind of field value.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
#[serde(rename_all = "camelCase")]
pub enum FieldValue {
    Text { value: String },
    Number { value: f32 },
    Integer { value: i32 },
    Boolean { value: bool },
}

impl FieldValue {
    pub fn kind(&self) -> FieldKind {
        match self {
            FieldValue::Text { .. } => FieldKind::Text,
            FieldValue::Number { .. } => FieldKind::Number,
            FieldValue::Integer { .. } => FieldKind::Integer,
            FieldValue::Boolean { .. } => FieldKind::Boolean,
        }
    }
}
