//! Item lore entries: the notable objects of a campaign world.

use crate::command::Register;
use crate::crud::{Create, Edit};
use crate::entry::entry;
use crate::field::{ListField, NameField, TextField};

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
        /// Campaign-relevant use cases for this item.
        pub use_cases: ListField,
        /// Visual item description. If empty, the item is assumed to be invisible.
        pub visual: Option<TextField>,
        /// Physical item properties if relevant; material, weight, reactions with other items, etc.
        pub physical: Option<TextField>,
    },
    label = name,
}
