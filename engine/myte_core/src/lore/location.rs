//! Location lore entries: the places of a campaign world.
//!
//! Locations connect to each other through the
//! [`LocationLinkTable`](crate::graph::LocationLinkTable) and to regions through the
//! [`RegionMapTable`](crate::graph::RegionMapTable).

use crate::campaign::{Category, entry};
use crate::command::Register;
use crate::crud::{Create, Edit};
use crate::field::{NameField, TextField};
use crate::icons;
use crate::lore::LoreKind;

/// Location editing commands
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(Location::build_create_command());
    reg.register(Location::build_edit_command());
}

entry! {
    /// A location.
    pub struct Location {
        /// Known names of this location.
        pub name: NameField,
        /// Location brief; sights, smells and any potential interactivity.
        pub description: Option<TextField>,
    },
    label = name,
    stored = lore.locations,
    categorize = {
        Category::Lore(LoreKind::Location),
        icons::location(),
        "a",
        "location",
        "locations",
    }
}
