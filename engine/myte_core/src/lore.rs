use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::campaign::Entity;
use crate::command::ArgsSchema;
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
pub trait Lore:
    Sized + Entity + Send + Sync + Serialize + for<'de> Deserialize<'de> + TS + 'static
{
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

    /// Mutably acceess the lorebook table of this lore category.
    fn table_mut(lorebook: &mut Lorebook) -> &mut Table<Self>;

    // TODO: Produce str refs of all search-able text for querying
}

/// Dyn-compatible surface for any kind of lore item, useful in query listings etc.
pub trait LoreDyn {
    fn entity_name(&self, plural: bool, title_case: bool) -> String;
    fn label(&self) -> String;
}

impl<T: Lore + Serialize> LoreDyn for T {
    fn entity_name(&self, plural: bool, title_case: bool) -> String {
        <T as Entity>::entity_name(plural, title_case)
    }

    fn label(&self) -> String {
        Lore::label(self)
    }
}

macro_rules! impl_lore {
    ($entity:ty, $table:ident, $name:ident, $singular:literal, $plural:literal) => {
        impl Entity for $entity {
            const ENTITY_NAME: &str = $singular;
            const ENTITY_NAME_PLURAL: &str = $plural;
            type Address = Id<$entity>;
            fn find<'a>(addr: &Self::Address, c: &'a Campaign) -> Option<&'a Self> {
                c.lore.$table.get(addr)
            }
            fn find_mut<'a>(addr: &Self::Address, c: &'a mut Campaign) -> Option<&'a mut Self> {
                c.lore.$table.get_mut(addr)
            }
        }
        impl Lore for $entity {
            fn name(&self) -> &Name {
                &self.$name
            }
            fn name_mut(&mut self) -> &mut Name {
                &mut self.$name
            }
            fn table(lb: &Lorebook) -> &Table<Self> {
                &lb.$table
            }
            fn table_mut(lb: &mut Lorebook) -> &mut Table<Self> {
                &mut lb.$table
            }
        }
    };
}
pub(crate) use impl_lore;
