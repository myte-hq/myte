use std::fmt::Display;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::id::Id;

/// A collection of registries making up the backing lore of a campaign.
/// May be built in edit mode and modified during play.
#[derive(Debug, Default, Clone, Serialize, Deserialize, ts_rs::TS)]
pub struct Lorebook {
    locations: Registry<Location>,
    characters: Registry<Character>,
}

#[derive(Debug, Clone, ts_rs::TS)]
#[ts(type = "Array<{ id: string } & T>")]
pub struct Registry<T: TS> {
    pub content: IndexMap<Id<T>, T>,
    // TODO: Store timestamps as sidecar data.
}

impl<T: TS> Default for Registry<T> {
    fn default() -> Self {
        Self {
            content: IndexMap::new(),
        }
    }
}

impl<T: TS> Registry<T> {
    pub fn from_values(values: Vec<T>) -> Self {
        let mut content = IndexMap::with_capacity(values.len());
        for entry in values {
            content.insert(Id::mint(), entry);
        }
        Registry { content }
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

#[derive(Serialize)]
struct RegistryEntryRef<'a, T> {
    id: &'a Id<T>,
    #[serde(flatten)]
    value: &'a T,
}

#[derive(Deserialize)]
struct RegistryEntryOwned<T> {
    id: Id<T>,
    #[serde(flatten)]
    value: T,
}

impl<T: TS + Serialize> Serialize for Registry<T> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let entries: Vec<_> = self
            .content
            .iter()
            .map(|(id, value)| RegistryEntryRef { id, value })
            .collect();
        entries.serialize(serializer)
    }
}

impl<'de, T: TS + Deserialize<'de>> Deserialize<'de> for Registry<T> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let entries = Vec::<RegistryEntryOwned<T>>::deserialize(deserializer)?;
        let mut content = IndexMap::with_capacity(entries.len());
        for entry in entries {
            content.insert(entry.id, entry.value);
        }
        Ok(Registry { content })
    }
}

/// A schema for naming entities with a canonical name and optional alternatives.
/// Prints the canonical name on display. Allows for substring or fuzzy matching. (todo)
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct Name {
    /// "Canonical" term used in e.g. labels
    canonical: String,
    /// Synonyms, nicknames, lead-in terms
    alternatives: Vec<String>,
}

impl Name {
    pub fn new(canonical: String) -> Self {
        Name {
            canonical,
            alternatives: vec![],
        }
    }

    pub fn with_alt(mut self, alt_name: String) -> Self {
        self.alternatives.push(alt_name);
        self
    }

    pub fn canonical(&self) -> &str {
        &self.canonical
    }

    pub fn alternatives(&self) -> &[String] {
        &self.alternatives
    }
}

impl Display for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.canonical.fmt(f)
    }
}

pub trait Lore {
    /// Produce a text label for this lore entry.
    fn label(&self) -> String;

    // TODO: Produce str refs of all search-able text for querying
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct Location {
    pub name: Name,
}

impl Lore for Location {
    fn label(&self) -> String {
        self.name.to_string()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct Character {
    pub name: Name,
}

impl Lore for Character {
    fn label(&self) -> String {
        self.name.to_string()
    }
}
