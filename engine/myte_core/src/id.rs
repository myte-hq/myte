//! Identifier for lore registry entries.

use std::borrow::{Borrow, Cow};
use std::fmt::Display;
use std::marker::PhantomData;
use std::sync::Arc;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::campaign::Singleton;
use crate::lore::LoreEntry;

/// A string used as an identifier of type `M`. Used to address campaign entries stored in [`Table`](crate::table::Table)s.
#[derive(Debug)]
pub struct Id<M> {
    inner: Arc<str>,
    marker: PhantomData<fn() -> M>,
}

// Manual TS impl to make it ignore the generic marker.
impl<M> TS for Id<M> {
    type WithoutGenerics = Id<()>;

    type OptionInnerType = Self;

    fn name(_cfg: &ts_rs::Config) -> String {
        "string".to_string()
    }

    fn inline(_cfg: &ts_rs::Config) -> String {
        "string".to_string()
    }
}

impl<M> JsonSchema for Id<M> {
    fn schema_name() -> Cow<'static, str> {
        "Id".into()
    }

    fn schema_id() -> Cow<'static, str> {
        concat!(module_path!(), "::Id").into()
    }

    fn json_schema(_gen: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string"
        })
    }
}

// ! All impls are manual to make them fully generic over M since it's just a marker

impl<M> Id<M> {
    /// Mint a fresh unique identifier (a 6 character nanoid).
    pub fn mint() -> Id<M> {
        Id {
            inner: nanoid::nanoid!(6).into(),
            marker: PhantomData,
        }
    }

    pub fn as_str(&self) -> &str {
        &self.inner
    }
}

/// Marker for erased lore entry ids: "some lore entry, kind unknown".
#[derive(Debug)]
pub enum AnyLoreEntry {}

impl Id<AnyLoreEntry> {
    /// Unchecked cast to an ID pointing to a concrete lore entry type.
    pub fn cast_lore_kind<M: LoreEntry>(self) -> Id<M> {
        Id {
            inner: Arc::clone(&self.inner),
            marker: PhantomData,
        }
    }
}

impl<T: LoreEntry> Id<T> {
    /// Erase the concrete lore entry type of this ID.
    pub fn erase_lore_kind(self) -> Id<AnyLoreEntry> {
        Id {
            inner: Arc::clone(&self.inner),
            marker: PhantomData,
        }
    }
}

impl<M> Clone for Id<M> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
            marker: PhantomData,
        }
    }
}

impl<M> Serialize for Id<M> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        // Wire stability: explicitly use str serializer.
        str::serialize(&self.inner, serializer)
    }
}

impl<'de, M> Deserialize<'de> for Id<M> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        // Explicit String, same reason as above.
        let inner = String::deserialize(deserializer)?;
        Ok(Self {
            inner: inner.into(),
            marker: PhantomData,
        })
    }
}

impl<M> PartialEq for Id<M> {
    fn eq(&self, other: &Self) -> bool {
        self.inner == other.inner
    }
}

impl<M> Eq for Id<M> {}

impl<M> PartialOrd for Id<M> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl<M> Ord for Id<M> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.inner.cmp(&other.inner)
    }
}

impl<M> std::hash::Hash for Id<M> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.inner.hash(state);
    }
}

impl<M> Display for Id<M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.inner)
    }
}

impl<M> Borrow<str> for Id<M> {
    fn borrow(&self) -> &str {
        &self.inner
    }
}

impl<M> AsRef<str> for Id<M> {
    fn as_ref(&self) -> &str {
        &self.inner
    }
}
