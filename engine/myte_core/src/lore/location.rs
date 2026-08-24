use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::field::{NameField, TextField};
use crate::icons;

crate::lore::lore_entry! {
    Location, locations,
    "location", "locations", icons::location(),
    fields {
        /// Known names of this location.
        pub name: NameField,
        /// Location brief; sights, smells and any potential interactivity.
        pub description: Option<TextField>,
    }
}

