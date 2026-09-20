//! Identifier for lore registry entries.

use std::borrow::Cow;
use std::fmt::Display;
use std::marker::PhantomData;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// An opaque, domain-typed identifier.
#[derive(Debug)]
pub struct Id<M> {
    inner: String,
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
            inner: nanoid::nanoid!(6),
            marker: PhantomData,
        }
    }
}

impl<M> Clone for Id<M> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            marker: PhantomData,
        }
    }
}

impl<M> Serialize for Id<M> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        // Using an explicit `String` here to ensure
        // the serializer and deserializer types always match.
        String::serialize(&self.inner, serializer)
    }
}

impl<'de, M> Deserialize<'de> for Id<M> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let inner = String::deserialize(deserializer)?;
        Ok(Self {
            inner,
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
