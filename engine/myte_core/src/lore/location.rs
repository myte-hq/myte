//! Location lore entries: the places of a campaign world.
//!
//! Locations connect to each other through the
//! [`LocationLinkTable`](crate::graph::LocationLinkTable) and to regions through the
//! [`RegionMapTable`](crate::graph::RegionMapTable).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::command::Register;
use crate::crud::create::Create;
use crate::crud::edit::Edit;
use crate::field::{NameField, TextField};
use crate::icons;

/// Location editing commands
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(Location::build_create_command());
    reg.register(Location::build_edit_command());
}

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
