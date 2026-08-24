use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::field::{NameField, TextField};
use crate::icons;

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

