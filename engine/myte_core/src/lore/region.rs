//! Region lore entries: the large territories of a campaign world.
//!
//! Regions group locations through the [`RegionMapTable`](crate::graph::RegionMapTable).

use crate::campaign::{Category, entry};
use crate::command::Register;
use crate::crud::{Create, Edit};
use crate::field::{NameField, TextField};
use crate::icons;
use crate::lore::LoreKind;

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
        /// Key regional characteristics - climate, landscape, nature, population
        pub description: Option<TextField>,
    },
    label = name,
    stored = lore.regions,
    categorize = {
        Category::Lore(LoreKind::Region),
        icons::region(),
        "a",
        "region",
        "regions",
    }
}
