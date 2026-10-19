//! Shared types for placing characters and items in the world:
//! the [`Placement`] edge and the [`Holder`] key.

use std::fmt::Display;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::field::LineField;
use crate::id::Id;
use crate::versions::v1::lore::{Character, Location, LoreId};

/// Edge data for characters placed at locations and items placed with holders.
#[derive(Debug, Default, Clone, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export_to = "core/")]
pub struct Placement {
    /// Where or how the entry sits within its parent, for example "behind the bar" or "worn on a chain".
    pub position: Option<LineField>,
}

/// An entry that can hold items: a character (inventory) or a location (scenery).
#[derive(Debug, Clone, PartialEq, Eq, Hash, JsonSchema, TS)]
#[ts(export_to = "core/")]
#[ts(as = "HolderRepr")]
#[schemars(with = "HolderRepr")]
pub enum Holder {
    Character(Id<Character>),
    Location(Id<Location>),
}

/// Enumerates the lore kinds that can hold items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export_to = "core/")]
#[serde(rename_all = "snake_case")]
pub enum HolderKind {
    Character,
    Location,
}

/// Address a holder by its kind and ID. Same wire shape as [`LoreId`].
#[derive(Serialize, Deserialize, JsonSchema, TS)]
#[ts(export_to = "core/", rename = "Holder")]
#[schemars(rename = "Holder")]
struct HolderRepr {
    /// Which lore category this id addresses.
    kind: HolderKind,
    /// Id string, local to the category named in `kind`.
    id: String,
}

impl Holder {
    pub fn kind(&self) -> HolderKind {
        match self {
            Holder::Character(_) => HolderKind::Character,
            Holder::Location(_) => HolderKind::Location,
        }
    }

    pub fn as_plain_str(&self) -> &str {
        match self {
            Holder::Character(id) => id.as_str(),
            Holder::Location(id) => id.as_str(),
        }
    }
}

impl From<Holder> for LoreId {
    fn from(holder: Holder) -> Self {
        match holder {
            Holder::Character(id) => LoreId::Character(id),
            Holder::Location(id) => LoreId::Location(id),
        }
    }
}

impl TryFrom<LoreId> for Holder {
    type Error = LoreId;

    /// Fails with the given id when its kind cannot hold items.
    fn try_from(id: LoreId) -> Result<Self, Self::Error> {
        match id {
            LoreId::Character(id) => Ok(Holder::Character(id)),
            LoreId::Location(id) => Ok(Holder::Location(id)),
            other => Err(other),
        }
    }
}

impl Display for Holder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        LoreId::from(self.clone()).fmt(f)
    }
}

impl Serialize for Holder {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        HolderRepr {
            kind: self.kind(),
            id: self.as_plain_str().to_owned(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Holder {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let repr = HolderRepr::deserialize(deserializer)?;
        Ok(match repr.kind {
            HolderKind::Character => Holder::Character(Id::from(repr.id)),
            HolderKind::Location => Holder::Location(Id::from(repr.id)),
        })
    }
}
