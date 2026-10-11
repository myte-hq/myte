//! Lorebook and its content types; the backing "database" for user-authored worldbuilding.

use std::borrow::Borrow;
use std::fmt::Display;

use derive_more::{Display, From};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::command::Register;
use crate::document::Print;
use crate::entry::Category;
use crate::id::Id;
use crate::table::Table;
use crate::text::{Label, Mentions};

pub mod character;
pub mod item;
pub mod location;
pub mod region;

pub use character::Character;
pub use item::Item;
pub use location::Location;
pub use region::Region;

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
#[ts(export_to = "core/")]
pub struct Lorebook {
    regions: Table<Region>,
    locations: Table<Location>,
    characters: Table<Character>,
    items: Table<Item>,
}

impl Lorebook {
    /// Find a any kind of lore by its ID.
    pub fn find<'a>(&'a self, id: &LoreId) -> Option<LoreRef<'a>> {
        match id {
            LoreId::Region(id) => self.regions.get(id).map(Into::into),
            LoreId::Location(id) => self.locations.get(id).map(Into::into),
            LoreId::Character(id) => self.characters.get(id).map(Into::into),
            LoreId::Item(id) => self.items.get(id).map(Into::into),
        }
    }

    /// Returns `true` if this lorebook contains an entry of matching kind and ID.
    pub fn exists(&self, id: &LoreId) -> bool {
        self.find(id).is_some()
    }

    /// Iterate all lore entries, grouped by kind in `LoreKind` order.
    pub fn iter(&self) -> impl Iterator<Item = (LoreId, LoreRef<'_>)> {
        fn rows<'a, T: ts_rs::TS>(
            table: &'a Table<T>,
        ) -> impl Iterator<Item = (LoreId, LoreRef<'a>)>
        where
            LoreId: From<Id<T>>,
            LoreRef<'a>: From<&'a T>,
        {
            table
                .iter()
                .map(|(id, entry)| (LoreId::from(id.clone()), LoreRef::from(entry)))
        }
        rows(&self.regions)
            .chain(rows(&self.locations))
            .chain(rows(&self.characters))
            .chain(rows(&self.items))
    }
}

/// Enumerates all kinds of lore.
#[derive(
    Debug,
    Display,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    JsonSchema,
    TS,
)]
#[ts(export_to = "core/")]
#[serde(rename_all = "snake_case")]
#[display(rename_all = "snake_case")]
pub enum LoreKind {
    Region,
    Location,
    Character,
    Item,
}

impl LoreKind {
    /// Wraps the lore kind in a `Category`.
    pub fn category(&self) -> Category {
        Category::Lore(*self)
    }
}

/// Enumerates all address identifiers for lore.
#[derive(Debug, Clone, From, PartialEq, Eq, Hash, PartialOrd, Ord, JsonSchema, TS)]
#[ts(export_to = "core/")]
#[ts(as = "LoreIdRepr")]
#[schemars(with = "LoreIdRepr")]
pub enum LoreId {
    Region(Id<Region>),
    Location(Id<Location>),
    Character(Id<Character>),
    Item(Id<Item>),
}

impl Display for LoreId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = self.kind();
        let id = self.as_plain_str();
        write!(f, "{kind} {id}")
    }
}

impl LoreId {
    /// Build a lore ID from its kind and plain ID string.
    pub fn from_parts(kind: LoreKind, id: String) -> Self {
        match kind {
            LoreKind::Region => LoreId::Region(Id::from(id)),
            LoreKind::Location => LoreId::Location(Id::from(id)),
            LoreKind::Character => LoreId::Character(Id::from(id)),
            LoreKind::Item => LoreId::Item(Id::from(id)),
        }
    }

    pub fn kind(&self) -> LoreKind {
        match self {
            LoreId::Region(_) => LoreKind::Region,
            LoreId::Location(_) => LoreKind::Location,
            LoreId::Character(_) => LoreKind::Character,
            LoreId::Item(_) => LoreKind::Item,
        }
    }

    pub fn as_plain_str(&self) -> &str {
        match self {
            LoreId::Region(id) => id.borrow(),
            LoreId::Location(id) => id.borrow(),
            LoreId::Character(id) => id.borrow(),
            LoreId::Item(id) => id.borrow(),
        }
    }
}

impl Mentions for LoreId {
    fn mentions(&self, needle: &str) -> bool {
        match self {
            LoreId::Region(id) => id.mentions(needle),
            LoreId::Location(id) => id.mentions(needle),
            LoreId::Character(id) => id.mentions(needle),
            LoreId::Item(id) => id.mentions(needle),
        }
    }
}

/// Address a lore entry by its kind and ID.
#[derive(Serialize, Deserialize, JsonSchema, TS)]
#[ts(export_to = "core/", rename = "LoreId")]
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
            id: self.as_plain_str().to_owned(),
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
        Ok(LoreId::from_parts(repr.kind, repr.id))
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

impl LoreRef<'_> {
    pub fn kind(&self) -> LoreKind {
        match self {
            LoreRef::Region(_) => LoreKind::Region,
            LoreRef::Location(_) => LoreKind::Location,
            LoreRef::Character(_) => LoreKind::Character,
            LoreRef::Item(_) => LoreKind::Item,
        }
    }
}

impl Label for LoreRef<'_> {
    fn label(&self) -> std::borrow::Cow<'_, str> {
        match self {
            LoreRef::Region(entry) => entry.label(),
            LoreRef::Location(entry) => entry.label(),
            LoreRef::Character(entry) => entry.label(),
            LoreRef::Item(entry) => entry.label(),
        }
    }
}

impl Mentions for LoreRef<'_> {
    fn mentions(&self, needle: &str) -> bool {
        match self {
            LoreRef::Region(entry) => entry.mentions(needle),
            LoreRef::Location(entry) => entry.mentions(needle),
            LoreRef::Character(entry) => entry.mentions(needle),
            LoreRef::Item(entry) => entry.mentions(needle),
        }
    }
}

impl Print for LoreRef<'_> {
    fn print<'a>(&'a self, doc: &mut crate::document::Document<'a>) {
        match self {
            LoreRef::Region(entry) => entry.print(doc),
            LoreRef::Location(entry) => entry.print(doc),
            LoreRef::Character(entry) => entry.print(doc),
            LoreRef::Item(entry) => entry.print(doc),
        }
    }
}
