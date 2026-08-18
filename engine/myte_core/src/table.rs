use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::id::Id;

/// Stores an ordered set of entries of type `T` each element with an unique identifier `id`.
/// In the engine this is an ordered hash map, but it (de)serializes as an array of "table rows" with ID columns.
#[derive(Debug, Clone, ts_rs::TS)]
#[ts(type = "Array<{ id: string } & T>")]
pub struct Table<T: TS> {
    pub content: IndexMap<Id<T>, T>,
    // TODO: Store in-world/offworld timestamps as sidecar data.
}

impl<T: TS> Default for Table<T> {
    fn default() -> Self {
        Self {
            content: IndexMap::new(),
        }
    }
}

impl<T: TS> Table<T> {
    pub fn from_values(values: impl IntoIterator<Item = T>) -> Self {
        let iter = values.into_iter();
        let mut content = IndexMap::with_capacity(iter.size_hint().0);
        for entry in iter {
            content.insert(Id::mint(), entry);
        }
        Table { content }
    }
}

// Custom serde impl for catalogs to serialize them as normal Javascript arrays:
// type Table<T> = { id: string, ...T }[]

#[derive(Serialize)]
struct CatalogEntryRef<'a, T> {
    id: &'a Id<T>,
    #[serde(flatten)]
    value: &'a T,
}

#[derive(Deserialize)]
struct CatalogEntryOwned<T> {
    id: Id<T>,
    #[serde(flatten)]
    value: T,
}

impl<T: TS + Serialize> Serialize for Table<T> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let entries: Vec<_> = self
            .content
            .iter()
            .map(|(id, value)| CatalogEntryRef { id, value })
            .collect();
        entries.serialize(serializer)
    }
}

impl<'de, T: TS + Deserialize<'de>> Deserialize<'de> for Table<T> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let entries = Vec::<CatalogEntryOwned<T>>::deserialize(deserializer)?;
        let mut content = IndexMap::with_capacity(entries.len());
        for entry in entries {
            content.insert(entry.id, entry.value);
        }
        Ok(Table { content })
    }
}
