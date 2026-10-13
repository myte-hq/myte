//! Location lore entries: the places of a campaign world.
//!
//! Locations connect to each other through
//! [`LocationLinks`](crate::graph::location_links::LocationLinks) and to regions through
//! [`LocationMap`](crate::graph::location_map::LocationMap).

use crate::command::Register;
use crate::crud::{Create, Edit};
use crate::entry::{Category, entry};
use crate::field::{NameField, TextField};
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
    categorize = Category::Lore(LoreKind::Location),
}
