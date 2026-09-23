//! Lore entry metadata stored as a table + per-lore-kind schemas.

use std::collections::BTreeMap;

use derive_more::Display;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::campaign::Campaign;
use crate::command::{Command, CommandError, CommandOutput, CommandResult};
use crate::id::{AnyLoreEntry, Id};
use crate::lore::LoreKind;
use crate::meta::schema::{DropField, FieldValue, InsertField, Schema, SchemaField, Validation};

pub mod schema;

/// Stores metadata associated with campaign lorebook entries.
/// Each lore kind gets its own schema definition;
/// DM and users can set up schemas that fit the campaign style;
/// any attempt to set meta fields will validate against the schema.
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
pub struct Metadata {
    // Metadata uses BTreeMaps for stable ordering - same key removed and inserted again gets the same position,
    // reducing campaign diff sizes, and ensuring schema-field and meta-field ordering never diverge.
    schemas: BTreeMap<LoreKind, Schema>,
    content: BTreeMap<Id<AnyLoreEntry>, BTreeMap<String, FieldValue>>,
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
        name: &str,
        field: SchemaField,
    ) -> InsertField {
        self.schemas
            .entry(kind)
            .or_default()
            .insert_field(name, field)
    }

    /// Drop an existing schema field.
    pub fn drop_schema_field(&mut self, kind: LoreKind, name: &str) -> DropField {
        if let Some(schema) = self.schemas.get_mut(&kind) {
            schema.drop_field(name)
        } else {
            DropField::Missing
        }
    }

    /// List metadata fields tied to an entry.
    pub fn list_fields(&self, id: &str) -> impl Iterator<Item = (&String, &FieldValue)> {
        self.content.get(id).into_iter().flatten()
    }

    /// Get a metadata field of entry.
    pub fn get_field(&self, id: &str, name: &str) -> Option<&FieldValue> {
        self.content.get(id).and_then(|fields| fields.get(name))
    }

    /// Check if the metadata name-value pair is valid in the schema of `LoreKind`.
    pub fn validate_field(&self, kind: &LoreKind, name: &str, value: &FieldValue) -> Validation {
        if let Some(schema) = self.schemas.get(kind) {
            schema.validate(name, value)
        } else {
            Validation::UnknownField {
                name: name.to_string(),
            }
        }
    }

    /// Set a metadata field for an entry. **This assumes the operation to be valid**,
    /// and may silently insert "wrong" values if not gated behind validation.
    pub fn set_field(&mut self, id: Id<AnyLoreEntry>, name: String, value: FieldValue) {
        self.content.entry(id).or_default().insert(name, value);
    }

    /// Drop all metadata for an entry.
    pub fn drop_entry(&mut self, id: &str) {
        self.content.remove(id);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SetMetaFieldArgs {
    /// ID to tie metadata to; must be an existing lore entry.
    target: Id<AnyLoreEntry>,
    /// Name of the field to set; must be present in schema.
    name: String,
    /// New field value; must match the relevant schema field definition.
    value: FieldValue,
}

#[derive(Serialize, Display)]
#[display("OK")]
pub struct SetMetaFieldOutput;

struct SetMetaField;
impl Command for SetMetaField {
    type Args = SetMetaFieldArgs;

    type OutputData = SetMetaFieldOutput;

    const CMD_NAME: &'static str = "set_meta_field";

    fn description(&self) -> String {
        todo!()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        todo!()
    }

    fn summary(&self, args: &Self::Args, _: &Campaign) -> String {
        todo!()
    }

    fn invoke(&self, args: Self::Args, campaign: &Campaign) -> CommandResult<Self::OutputData> {
        let kind = campaign
            .lore
            .resolve_kind(&args.target)
            .ok_or(CommandError::MissingEntry)?;

        match campaign.meta.validate_field(&kind, &args.name, &args.value) {
            Validation::Valid => {}
            v => todo!(),
        }

        Ok(
            CommandOutput::display(SetMetaFieldOutput).and_mutate(move |c| {
                c.meta.set_field(args.target, args.name, args.value);
                Ok(())
            }),
        )
    }
}
