//! Lore entry metadata stored as a table + per-lore-category schemas.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::id::Id;
use crate::lore::LoreCategory;
use crate::schema::{Field, Schema};

#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
pub struct MetaTable {
    schemas: IndexMap<LoreCategory, Schema>,
    content: IndexMap<Id<AnyLore>, Metadata>,
}

/// Marker struct for IDs pointing at any kind of lore entry.
#[derive(Debug, Clone, Copy)]
pub struct AnyLore;

#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
pub struct Metadata {
    fields: IndexMap<String, Field>,
}

impl MetaTable {
    pub fn schema_for(&self, category: &LoreCategory) -> Option<&Schema> {
        self.schemas.get(category)
    }
}
