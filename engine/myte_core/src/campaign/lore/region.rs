//! Region lore entries: the large territories of a campaign world.
//!
//! Regions group locations through [`LocationMap`](crate::campaign::graph::location_map::LocationMap).

use crate::command::Register;
use crate::crud::{Create, Edit};
use crate::entry::entry;
use crate::field::{NameField, TextField};

/// Region editing commands
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(Region::build_create_command());
    reg.register(Region::build_edit_command());
}

entry! {
    /// A region.
    pub struct Region {
        /// Known names of this region.
        pub name: NameField,
        /// Visual region description. Landscape, climate, nature, scale.
        pub visual: Option<TextField>,
        /// Social region description. Population, rule, customs.
        pub social: Option<TextField>,
    },
    label = name,
}
