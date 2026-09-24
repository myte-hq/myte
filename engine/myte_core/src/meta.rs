//! Lore entry metadata stored as a table + per-lore-kind schemas.

use std::collections::BTreeMap;
use std::sync::Arc;

use derive_more::Display;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::campaign::Campaign;
use crate::command::{Command, Invoke, Register};
use crate::icons;
use crate::lore::{LoreId, LoreKind};
use crate::meta::schema::{
    DropField, FieldValue, InsertField, Invalid, Schema, SchemaField, Valid,
};

pub mod schema;

pub fn commands<T: Register>(reg: &mut T) {
    reg.register(SetMetaField);
}

/// Stores metadata associated with campaign lorebook entries.
/// Each lore kind gets its own schema definition;
/// DM and users can set up schemas that fit the campaign style;
/// any attempt to set meta fields will validate against the schema.
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
pub struct Metadata {
    // Metadata uses BTreeMaps for stable ordering - same key removed and inserted again gets the same position,
    // reducing campaign diff sizes, and ensuring schema-field and meta-field ordering never diverge.
    schemas: BTreeMap<LoreKind, Schema>,
    content: BTreeMap<LoreId, BTreeMap<String, FieldValue>>,
}

impl Metadata {
    pub fn new() -> Self {
        Default::default()
    }

    /// Get a reference to the schema of a lore kind.
    pub fn schema_for(&self, kind: &LoreKind) -> Option<&Schema> {
        self.schemas.get(kind)
    }

    /// Insert a schema field into the schema of `kind`.
    pub fn create_schema_field(
        &mut self,
        kind: LoreKind,
        key: &str,
        field: SchemaField,
    ) -> InsertField {
        self.schemas
            .entry(kind)
            .or_default()
            .insert_field(key, field)
    }

    /// Drop an existing schema field.
    pub fn drop_schema_field(&mut self, kind: LoreKind, key: &str) -> DropField {
        if let Some(schema) = self.schemas.get_mut(&kind) {
            schema.drop_field(key)
        } else {
            DropField::Missing
        }
    }

    /// List metadata fields tied to an entry.
    pub fn list_fields(
        &self,
        entry_id: impl AsRef<LoreId>,
    ) -> impl Iterator<Item = (&String, &FieldValue)> {
        self.content.get(entry_id.as_ref()).into_iter().flatten()
    }

    /// Get a metadata field of entry.
    pub fn get_field(&self, entry_id: impl AsRef<LoreId>, key: &str) -> Option<&FieldValue> {
        self.content
            .get(entry_id.as_ref())
            .and_then(|fields| fields.get(key))
    }

    /// Validate and set a metadata field for an entry.
    pub fn set_field(
        &mut self,
        entry_id: impl Into<LoreId>,
        key: String,
        value: FieldValue,
    ) -> Result<Valid, Invalid> {
        let id = entry_id.into();
        let kind = id.kind();
        let schema = self
            .schemas
            .get(&kind)
            .ok_or_else(|| Invalid::UnknownField {
                key: key.to_string(),
            })?;
        let valid = schema.validate(&key, &value)?;
        self.content.entry(id).or_default().insert(key, value);
        Ok(valid)
    }

    /// Drop all metadata for an entry.
    pub fn drop_entry(&mut self, id: impl AsRef<LoreId>) {
        self.content.remove(id.as_ref());
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SetMetaFieldArgs {
    /// Lore entry kind and ID to tie metadata to
    target: LoreId,
    /// Key of the field to set; must be present in schema.
    key: String,
    /// New field value; must match the relevant schema field definition.
    value: FieldValue,
}

#[derive(Serialize, Display)]
#[display("OK")]
pub struct SetMetaFieldOutput;

#[derive(Debug, thiserror::Error)]
pub enum MetaError {
    #[error("Missing lore entry ID: {0}")]
    Missing(String),
    #[error("Schema valdidation failed: {0}")]
    Schema(#[from] Invalid),
}

struct SetMetaField;

impl Command for SetMetaField {
    const CMD_NAME: &'static str = "set_meta_field";

    fn description(&self) -> String {
        "Set a metadata field associated with a lore entry.".to_string()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        format!("{0}{1}", icons::edit(), icons::metadata()).into()
    }

    fn summary(&self, args: &Self::Args, _: &Campaign) -> String {
        format!(
            "Set metadata for {0}: {1} => {2}",
            args.target, args.key, args.value
        )
    }
}

impl Invoke for SetMetaField {
    type Args = SetMetaFieldArgs;
    type Output = SetMetaFieldOutput;
    type Error = MetaError;

    fn invoke(&self, args: Self::Args, c: &mut Campaign) -> Result<Self::Output, Self::Error> {
        // TODO: Validate existence of the lore entry

        c.meta.set_field(args.target, args.key, args.value)?;
        Ok(SetMetaFieldOutput)
    }
}
