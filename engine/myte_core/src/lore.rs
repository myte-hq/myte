use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::field::Name;
use crate::lore::item::Item;
use crate::table::Table;

use character::Character;
use location::Location;
use region::Region;

/// A collection of registries making up the backing lore of a campaign.
/// May be built in edit mode and modified during play.
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
pub struct Lorebook {
    regions: Table<Region>,
    locations: Table<Location>,
    characters: Table<Character>,
    items: Table<Item>,
}

pub mod character;
pub mod item;
pub mod location;
pub mod region;

/// Implemented for the entry type in each category of lore.
pub trait Lore: TS + Sized {
    /// Name of the lore category for labels etc.
    const CATEGORY_NAME: &str;
    /// Name of the lore category in plural for listings etc.
    const CATEGORY_NAME_PLURAL: &str;

    /// Returns the name of the category this item belongs to, for display.
    fn category_name(plural: bool, title_case: bool) -> String {
        let mut s = if plural {
            Self::CATEGORY_NAME_PLURAL
        } else {
            Self::CATEGORY_NAME
        }
        .to_string();

        if title_case && let Some(c) = s.get_mut(0..1) {
            c.make_ascii_uppercase();
        }

        s
    }

    /// Get a reference to the `Name` of this lore entry.
    fn name(&self) -> &Name;

    /// Get a mutable reference to the `Name` of this lore entry.
    fn name_mut(&mut self) -> &mut Name;

    /// Produce a text label for this lore entry.
    fn label(&self) -> String {
        // Default to just name - individual lore categories may overwrite.
        self.name().to_string()
    }

    /// Access the lorebook table of this lore category.
    fn table(lorebook: &Lorebook) -> &Table<Self>;

    // TODO: Produce str refs of all search-able text for querying
}

/// Dyn-compatible surface for any kind of lore item, useful in query listings etc.
pub trait LoreDyn {
    fn category(&self, plural: bool, title_case: bool) -> String;
    fn label(&self) -> String;
}

impl<T: Lore + Serialize> LoreDyn for T {
    fn category(&self, plural: bool, title_case: bool) -> String {
        <T as Lore>::category_name(plural, title_case)
    }

    fn label(&self) -> String {
        Lore::label(self)
    }
}
