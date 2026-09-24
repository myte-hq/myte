//! Item lore entries: the notable objects of a campaign world.

use crate::campaign::{Category, entry};
use crate::command::Register;
use crate::crud::{Create, Edit};
use crate::field::{NameField, TextField};
use crate::icons;
use crate::lore::LoreKind;

/// Item editing commands
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(Item::build_create_command());
    reg.register(Item::build_edit_command());
}

entry! {
    /// An item.
    pub struct Item {
        /// Name of this item.
        pub name: NameField,
        /// Short base description of essential traits.
        pub description: Option<TextField>,
    },
    label = name,
    stored = lore.items,
    categorize = {
        Category::Lore(LoreKind::Item),
        icons::item(),
        "an",
        "item",
        "items",
    }
}
