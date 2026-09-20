//! Lore entry metadata stored as a table + per-lore-category schemas.

use std::collections::BTreeMap;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::campaign::Campaign;
use crate::command::{Command, CommandResult};
use crate::id::{AnyId, Id};
use crate::lore::LoreCategory;
use crate::schema::{FieldValue, Schema};

/// Stores metadata associated with campaign lorebook entries.
/// Each lore category gets its own schema definition;
/// DM and users can set up schemas that fit the campaign style;
/// any attempt to set meta fields will validate against the schema.
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
pub struct Metadata {
    // Metadata uses BTreeMap for stable ordering - same key removed and inserted again
    // gets the same position, reducing campaign diff sizes.
    schemas: BTreeMap<LoreCategory, Schema>,
    content: BTreeMap<AnyId, IndexMap<String, FieldValue>>,
}

impl Metadata {
    pub fn new() -> Self {
        Default::default()
    }

    pub fn schema_for(&self, category: &LoreCategory) -> Option<&Schema> {
        self.schemas.get(category)
    }

    /// List metadata fields tied to an entry.
    pub fn list_fields<M>(&self, id: &Id<M>) -> impl Iterator<Item = (&String, &FieldValue)> {
        self.content
            .get(&id.without_generics())
            .into_iter()
            .flatten()
    }

    /// Get a metadata field of entry.
    pub fn get_field(&self, id: &str, name: &str) -> Option<&FieldValue> {
        self.content.get(id).and_then(|fields| fields.get(name))
    }

    /// Set a metadata field for an entry.
    pub fn set_field<M>(&mut self, id: Id<M>, name: String, value: FieldValue) {
        // TODO: Schema validation and errors.
        let id = id.without_generics();
        self.content.entry(id).or_default().insert(name, value);
    }

    /// Drop all metadata for an entry.
    pub fn drop_entry(&mut self, id: &str) {
        self.content.remove(id);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SetMetaFieldArgs {
    /// Entry to tie metadata to; must be an existing entry.
    target: AnyId,
    /// Name of the field to set; must be present in schema.
    name: String,
    /// New field value; must match the relevant schema field definition.
    value: FieldValue,
}

struct SetMetaField;

impl Command for SetMetaField {
    type Args = SetMetaFieldArgs;

    type OutputData = ();

    const CMD_NAME: &'static str = "set_meta_field";

    fn description(&self) -> String {
        todo!()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        todo!()
    }

    fn summary(&self, args: &Self::Args) -> String {
        todo!()
    }

    fn invoke(&self, args: Self::Args, campaign: &Campaign) -> CommandResult<Self::OutputData> {
        todo!()
        // TODO: Look up any lore entry, by AnyId, or at least check existence.
        // TODO: Schema validation: ensure name exists in schema
        // TODO: Schema validation: ensure value kind matches schema definition
    }
}
