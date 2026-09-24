//! Lorebook and its content types; the backing "database" for user-authored worldbuilding.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::command::Register;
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
    /// Resolve the kind of entry an erased id points to.
    pub fn resolve_kind(&self, id: &str) -> Option<LoreKind> {
        todo!()
        // fn probe<T: Stored>(c: &Campaign, id: &str) -> Option<LoreKind> {
        //     T::find(id, c).map(|e| e.kind())
        // }
        //
        // probe::<Region>(self, id)
        //     .or_else(|| probe::<Location>(self, id))
        //     .or_else(|| probe::<Character>(self, id))
        //     .or_else(|| probe::<Item>(self, id))
    }
}

/// Enumerates all categories of lore.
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
