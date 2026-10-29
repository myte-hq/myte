//! Location lore entries: the places of a campaign world.
//!
//! Locations connect to each other through
//! [`LocationLinks`](crate::campaign::graph::location_links::LocationLinks) and to regions through
//! [`LocationMap`](crate::campaign::graph::location_map::LocationMap).

use crate::command::Register;
use crate::crud::{Create, Edit};
use crate::entry::entry;
use crate::field::{LineField, NameField, TextField};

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
        /// Visual location description. The colors, the scenery, the scale.
        pub visual: Option<TextField>,
        /// The social role of this location if any. E.g. "Bar", "Restaurant", "Town hall"
        pub social: Option<LineField>,
    },
    label = name,
}
