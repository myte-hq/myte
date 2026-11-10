//! Table structure used for content tables.
//!
//! **Serde shape frozen.** Campaigns of every stable format contain this type. A change to its
//! JSON shape needs a migration step that finds each use. Make a new type instead.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::document::{Document, Print};
use crate::id::Id;

/// Stores an ordered set of entries of type `T` each element with an unique identifier `id`.
/// In the engine this is an ordered hash map, but it (de)serializes as an array of "table rows" with ID columns.
#[derive(Debug, Clone, ts_rs::TS)]
#[ts(export_to = "core/")]
#[ts(type = "Array<{ id: string } & T>")]
pub struct Table<T: TS> {
    content: IndexMap<Id<T>, T>,
    // TODO: Store in-world/offworld timestamps as sidecar data.
}

impl<T: TS> Default for Table<T> {
    fn default() -> Self {
        Self {
            content: IndexMap::new(),
        }
    }
}

impl<T: TS + PartialEq> PartialEq for Table<T> {
    fn eq(&self, other: &Self) -> bool {
        self.content == other.content
    }
}

impl<T: TS + Print> Print for Table<T> {
    fn print<'a>(&'a self, doc: &mut Document<'a>) {
        for (id, entry) in self.iter() {
            doc.section(id.as_str(), |doc| {
                doc.print(entry);
            });
        }
    }
}

impl<T: TS> Table<T> {
    /// New empty table.
    pub fn new() -> Self {
        Table::default()
    }

    /// New table from an iterator of values; each value gets a freshly minted [`Id`].
    pub fn from_values(values: impl IntoIterator<Item = T>) -> Self {
        let iter = values.into_iter();
        let mut content = IndexMap::with_capacity(iter.size_hint().0);
        for entry in iter {
            content.insert(Id::mint(), entry);
        }
        Table { content }
    }

    /// Get an entry by id.
    pub fn get(&self, id: &Id<T>) -> Option<&T> {
        self.content.get(id)
    }

    /// Get a mutable reference to an entry by id.
    pub fn get_mut(&mut self, id: &Id<T>) -> Option<&mut T> {
        self.content.get_mut(id)
    }

    /// Iterate entries as `(id, entry)` pairs, in insertion order.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (&Id<T>, &T)> {
        self.content.iter()
    }

    /// Mutably iterate entries as `(id, entry)` pairs, in insertion order.
    pub fn iter_mut(&mut self) -> impl DoubleEndedIterator<Item = (&Id<T>, &mut T)> {
        self.content.iter_mut()
    }

    /// Insert an entry under a freshly minted [`Id`]; returns the new id.
    pub fn insert_new(&mut self, entry: T) -> Id<T> {
        let id = Id::mint();
        self.content.insert(id.clone(), entry);
        id
    }

    /// Insert an entry under a given id; returns the previous entry if the id was taken.
    pub fn insert_at(&mut self, id: Id<T>, entry: T) -> Option<T> {
        self.content.insert(id, entry)
    }

    /// Remove an entry by id, preserving the order of the rest.
    /// Returns the removed entry if it existed.
    pub fn remove(&mut self, id: &Id<T>) -> Option<T> {
        self.content.shift_remove(id)
    }
}

// Custom serde impl for tables to serialize them as normal Javascript arrays:
// type Table<T> = { id: string, ...T }[]
// Fast lookup on rust side, simple shape in TS

#[derive(Serialize)]
struct TableEntryRef<'a, T> {
    id: &'a Id<T>,
    #[serde(flatten)]
    value: &'a T,
}

#[derive(Deserialize)]
struct TableEntryOwned<T> {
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
            .map(|(id, value)| TableEntryRef { id, value })
            .collect();
        entries.serialize(serializer)
    }
}

impl<'de, T: TS + Deserialize<'de>> Deserialize<'de> for Table<T> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let entries = Vec::<TableEntryOwned<T>>::deserialize(deserializer)?;
        let mut content = IndexMap::with_capacity(entries.len());
        for entry in entries {
            content.insert(entry.id, entry.value);
        }
        Ok(Table { content })
    }
}
