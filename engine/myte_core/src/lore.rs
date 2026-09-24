//! Lorebook and its content types; the backing "database" for user-authored worldbuilding.

use derive_more::{Display, From};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::campaign::{Campaign, Stored};
use crate::command::Register;
use crate::id::Id;
use crate::table::Table;

use character::Character;
use item::Item;
use location::Location;
use region::Region;

pub mod character;
pub mod item;
pub mod location;
pub mod region;

/// Full set of lorebook editing commands.
pub fn commands<T: Register>(reg: &mut T) {
    reg.register_group(region::commands);
    reg.register_group(location::commands);
    reg.register_group(character::commands);
    reg.register_group(item::commands);
}

/// A collection of registries making up the backing lore of a campaign.
/// May be built in edit mode and modified during play.
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
pub struct Lorebook {
    regions: Table<Region>,
    locations: Table<Location>,
    characters: Table<Character>,
    items: Table<Item>,
}

impl Lorebook {
    pub fn find<'a>(&'a self, id: &LoreId) -> Option<LoreRef<'a>> {
        match id {
            LoreId::Region(id) => self.regions.get(id).map(Into::into),
            LoreId::Location(id) => self.locations.get(id).map(Into::into),
            LoreId::Character(id) => self.characters.get(id).map(Into::into),
            LoreId::Item(id) => self.items.get(id).map(Into::into),
        }
    }
}

/// Enumerates all kinds of lore.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema, TS,
)]
#[serde(rename_all = "camelCase")]
pub enum LoreKind {
    Region,
    Location,
    Character,
    Item,
}

/// Enumerates all address identifiers for lore.
#[derive(Debug, Display, Clone, From, PartialEq, Eq, Hash, PartialOrd, Ord, JsonSchema, TS)]
#[display("{_0}")]
#[ts(as = "LoreIdRepr")]
#[schemars(with = "LoreIdRepr")]
pub enum LoreId {
    Region(Id<Region>),
    Location(Id<Location>),
    Character(Id<Character>),
    Item(Id<Item>),
}

impl LoreId {
    pub fn kind(&self) -> LoreKind {
        match self {
            LoreId::Region(_) => LoreKind::Region,
            LoreId::Location(_) => LoreKind::Location,
            LoreId::Character(_) => LoreKind::Character,
            LoreId::Item(_) => LoreKind::Item,
        }
    }
}

/// Address a lore entry by its kind and ID.
#[derive(Serialize, Deserialize, JsonSchema, TS)]
#[schemars(rename = "LoreId")]
struct LoreIdRepr {
    /// Which lore category this id addresses.
    kind: LoreKind,
    /// Id string, local to the cateegory named in `kind`.
    id: String,
}

impl Serialize for LoreId {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        LoreIdRepr {
            kind: self.kind(),
            id: self.to_string(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for LoreId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let repr = LoreIdRepr::deserialize(deserializer)?;
        Ok(match repr.kind {
            LoreKind::Region => LoreId::Region(Id::from(repr.id)),
            LoreKind::Location => LoreId::Location(Id::from(repr.id)),
            LoreKind::Character => LoreId::Character(Id::from(repr.id)),
            LoreKind::Item => LoreId::Item(Id::from(repr.id)),
        })
    }
}

/// Enumerates lore references for all lore kinds.
#[derive(Debug, From)]
pub enum LoreRef<'a> {
    Region(&'a Region),
    Location(&'a Location),
    Character(&'a Character),
    Item(&'a Item),
}
