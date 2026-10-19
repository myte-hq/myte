//! Lore entry metadata stored as a table + per-lore-kind schemas.

use std::collections::BTreeMap;
use std::convert::Infallible;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Campaign;
use crate::command::{Command, Invoke, Register};
use crate::icons;
use crate::text::Label;
use crate::versions::v1::lore::{LoreId, LoreKind};
use crate::versions::v1::metadata::schema::{
    CreateField, DropField, FieldValue, Invalid, Schema, SchemaField, Valid,
};

pub mod schema;

/// Metadata command suite including the ability to create and drop schema fields.
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(SetMetaField);
    reg.register(CreateMetaSchemaField);
    reg.register(DropMetaSchemaField);
}

/// Stores metadata associated with campaign lorebook entries.
/// Each lore kind gets its own schema definition;
/// DM and users can set up schemas that fit the campaign style;
/// any attempt to set meta fields will validate against the schema.
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
#[ts(export_to = "core/")]
pub struct Metadata {
    // Metadata uses BTreeMaps for stable ordering - same key removed and inserted again gets the same position,
    // reducing campaign diff sizes, and ensuring schema-field and meta-field ordering never diverge.
    schemas: BTreeMap<LoreKind, Schema>,
    #[serde(with = "content_rows")]
    #[ts(as = "Vec<content_rows::MetaRow>")]
    content: BTreeMap<LoreId, BTreeMap<String, FieldValue>>,
}

mod content_rows {
    use super::*;
    use serde::{Deserializer, Serializer};

    #[derive(Serialize)]
    struct RowRef<'a> {
        kind: LoreKind,
        id: &'a str,
        fields: &'a BTreeMap<String, FieldValue>,
    }

    /// Metadata fields of one lore entry.
    #[derive(Deserialize, TS)]
    #[ts(export_to = "core/")]
    pub struct MetaRow {
        /// Which lore category the entry belongs to.
        kind: LoreKind,
        /// ID of the lore entry, local to the category named in `kind`.
        id: String,
        /// Field values, keyed by schema field key.
        fields: BTreeMap<String, FieldValue>,
    }

    pub fn serialize<S: Serializer>(
        content: &BTreeMap<LoreId, BTreeMap<String, FieldValue>>,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        content
            .iter()
            .map(|(id, fields)| RowRef {
                kind: id.kind(),
                id: id.as_plain_str(),
                fields,
            })
            .collect::<Vec<_>>()
            .serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        d: D,
    ) -> Result<BTreeMap<LoreId, BTreeMap<String, FieldValue>>, D::Error> {
        let rows = Vec::<MetaRow>::deserialize(d)?;
        // Duplicate ids in the array collapse to the last row.
        // Same behavior as Table.
        Ok(rows
            .into_iter()
            .map(|r| (LoreId::from_parts(r.kind, r.id), r.fields))
            .collect())
    }
}

impl Metadata {
    pub fn new() -> Self {
        Default::default()
    }

    /// Get a reference to the schema of a lore kind.
    pub fn schema_for(&self, kind: &LoreKind) -> Option<&Schema> {
        self.schemas.get(kind)
    }

    /// List schemas in lore kind order. Includes schemas whose fields were all dropped.
    pub fn schemas(&self) -> impl Iterator<Item = (LoreKind, &Schema)> {
        self.schemas.iter().map(|(kind, schema)| (*kind, schema))
    }

    /// Insert a schema field into the schema of `kind`.
    pub fn create_schema_field(
        &mut self,
        kind: LoreKind,
        key: &str,
        field: SchemaField,
    ) -> CreateField {
        self.schemas
            .entry(kind)
            .or_default()
            .create_field(key, field)
    }

    /// Drop an existing schema field, along with all content related to the field.
    pub fn drop_schema_field(&mut self, kind: LoreKind, key: &str) -> DropField {
        let dropped = if let Some(schema) = self.schemas.get_mut(&kind) {
            schema.drop_field(key)
        } else {
            DropField::Missing
        };

        if matches!(dropped, DropField::Dropped) {
            self.prune_metadata(kind, key)
        }

        dropped
    }

    /// Prune all metadata fields matching the lore kind and field key.
    fn prune_metadata(&mut self, kind: LoreKind, key: &str) {
        for (id, meta) in &mut self.content {
            if id.kind() == kind {
                meta.remove(key);
            }
        }
    }

    /// List metadata fields tied to an entry.
    pub fn list_fields(&self, entry_id: &LoreId) -> impl Iterator<Item = (&String, &FieldValue)> {
        self.content.get(entry_id).into_iter().flatten()
    }

    /// Get a metadata field of entry.
    pub fn get_field(&self, entry_id: impl AsRef<LoreId>, key: &str) -> Option<&FieldValue> {
        self.content
            .get(entry_id.as_ref())
            .and_then(|fields| fields.get(key))
    }

    /// Validate and set a metadata field for an entry.
    /// The provided lore entry ID is assumed to be valid.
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
        let value = schema.validate(&key, value)?;
        self.content.entry(id).or_default().insert(key, value);
        Ok(Valid)
    }

    /// Drop all metadata for an entry.
    pub fn drop_entry(&mut self, id: impl AsRef<LoreId>) {
        self.content.remove(id.as_ref());
    }
}

#[derive(Debug, thiserror::Error)]
pub enum MetaError {
    #[error("Missing {0}")]
    Missing(LoreId),
    #[error("Schema validation failed: {0}")]
    Schema(#[from] Invalid),
}

/// Command to set a metadata field.
pub struct SetMetaField;

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SetMetaFieldArgs {
    /// Lore entry kind and ID to tie metadata to
    target: LoreId,
    /// Key of the field to set; must be present in schema.
    key: String,
    /// New field value; must match the relevant schema field definition.
    value: FieldValue,
}

impl Command for SetMetaField {
    const CMD_NAME: &'static str = "set_meta_field";

    fn description(&self) -> String {
        "Set a metadata field associated with a lore entry. Validated against the lore kind's schema.".to_string()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        format!("{0}{1}", icons::edit(), icons::metadata()).into()
    }

    fn summary(&self, args: &Self::Args, c: &Campaign) -> String {
        let category = args.target.kind().category().name().to_string();
        let label = c.lore.find(&args.target).short_label().to_string();

        format!(
            "Set metadata for {0} {1}: {2} => {3}",
            category, label, args.key, args.value
        )
    }
}

impl Invoke for SetMetaField {
    type Args = SetMetaFieldArgs;
    type Output<'c> = &'static str;
    type Error = MetaError;

    fn invoke<'c>(
        &self,
        args: Self::Args,
        c: &'c mut Campaign,
    ) -> Result<Self::Output<'c>, Self::Error> {
        if !c.lore.exists(&args.target) {
            return Err(MetaError::Missing(args.target));
        }
        c.meta.set_field(args.target, args.key, args.value)?;
        Ok("Metadata updated.")
    }
}

/// Command to create a metadata schema field.
struct CreateMetaSchemaField;

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CreateMetaSchemaFieldArgs {
    /// Lore kind of the schema to modify.
    kind: LoreKind,
    /// Key of the field to create; must be unique within this schema.
    key: String,
    /// The schema field definition to create.
    field: SchemaField,
}

impl Command for CreateMetaSchemaField {
    const CMD_NAME: &'static str = "create_meta_schema_field";

    fn description(&self) -> String {
        "Create a metadata field in a schema associated with a lore kind.".to_string()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        format!("{0}{1}", icons::create(), icons::metadata()).into()
    }

    fn summary(&self, args: &Self::Args, _: &Campaign) -> String {
        let category = args.kind.category().name().to_string();
        format!("Create metadata field for {0}: {1}", category, args.key)
    }
}

impl Invoke for CreateMetaSchemaField {
    type Args = CreateMetaSchemaFieldArgs;
    type Output<'c> = CreateField;
    type Error = Infallible;

    fn invoke<'c>(
        &self,
        args: Self::Args,
        c: &'c mut Campaign,
    ) -> Result<Self::Output<'c>, Self::Error> {
        Ok(c.meta.create_schema_field(args.kind, &args.key, args.field))
    }
}

/// Command to drop a metadata schema field.
/// Also prunes *all* content related to the field.
struct DropMetaSchemaField;

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct DropMetaSchemaFieldArgs {
    /// Lore kind of the schema to modify.
    kind: LoreKind,
    /// Key of the field to drop.
    key: String,
}

impl Command for DropMetaSchemaField {
    const CMD_NAME: &'static str = "drop_meta_schema_field";

    fn description(&self) -> String {
        "Drop a metadata field in a schema associated with a lore kind, along with **all** metadata content related to the field.".to_string()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        format!("{0}{1}", icons::delete(), icons::metadata()).into()
    }

    fn summary(&self, args: &Self::Args, _: &Campaign) -> String {
        let category = args.kind.category().name().to_string();
        format!("Drop metadata field for {0}: {1}", category, args.key)
    }
}

impl Invoke for DropMetaSchemaField {
    type Args = DropMetaSchemaFieldArgs;
    type Output<'c> = DropField;
    type Error = Infallible;

    fn invoke<'c>(
        &self,
        args: Self::Args,
        c: &'c mut Campaign,
    ) -> Result<Self::Output<'c>, Self::Error> {
        Ok(c.meta.drop_schema_field(args.kind, &args.key))
    }
}
