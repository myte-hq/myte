use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::id::Id;

#[derive(Debug, Clone, ts_rs::TS)]
#[ts(type = "Array<{ id: string } & T>")]
pub struct Catalog<T: TS> {
    pub content: IndexMap<Id<T>, T>,
    // TODO: Store in-world/offworld timestamps as sidecar data.
}

impl<T: TS> Default for Catalog<T> {
    fn default() -> Self {
        Self {
            content: IndexMap::new(),
        }
    }
}

impl<T: TS> Catalog<T> {
    pub fn from_values(values: Vec<T>) -> Self {
        let mut content = IndexMap::with_capacity(values.len());
        for entry in values {
            content.insert(Id::mint(), entry);
        }
        Catalog { content }
    }

    pub fn last(&self) -> Option<&T> {
        self.content.last().map(|(_, v)| v)
    }

    pub fn last_mut(&mut self) -> Option<&mut T> {
        self.content.last_mut().map(|(_, v)| v)
    }

    pub fn push(&mut self, entry: T) {
        self.content.insert(Id::mint(), entry);
    }

    pub fn iter(&self) -> impl Iterator<Item = (&Id<T>, &T)> {
        self.content.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&Id<T>, &mut T)> {
        self.content.iter_mut()
    }
}

// Custom serde impl for catalogs to serialize them as normal Javascript arrays:
// type Catalog<T> = { id: string, ...T }[]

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

impl<T: TS + Serialize> Serialize for Catalog<T> {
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

impl<'de, T: TS + Deserialize<'de>> Deserialize<'de> for Catalog<T> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let entries = Vec::<CatalogEntryOwned<T>>::deserialize(deserializer)?;
        let mut content = IndexMap::with_capacity(entries.len());
        for entry in entries {
            content.insert(entry.id, entry.value);
        }
        Ok(Catalog { content })
    }
}
