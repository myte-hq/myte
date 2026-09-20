//! Item lore entries: the notable objects of a campaign world.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::command::Register;
use crate::crud::create::Create;
use crate::crud::edit::Edit;
use crate::field::{NameField, TextField};
use crate::icons;

/// Item editing commands
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(Item::build_create_command());
    reg.register(Item::build_edit_command());
}

crate::lore::lore_entry! {
    Item, items,
    "item", "items", icons::item(),
    fields {
        /// Name of this item.
        pub name: NameField,
        /// Short base description of essential traits.
        pub description: Option<TextField>,
    }
}
