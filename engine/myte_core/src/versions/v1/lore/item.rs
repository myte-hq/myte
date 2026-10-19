//! Item lore entries: the notable objects of a campaign world.

use crate::command::Register;
use crate::crud::{Create, Edit};
use crate::entry::entry;
use crate::field::{NameField, TextField};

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
}
