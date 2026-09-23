//! Region lore entries: the large territories of a campaign world.
//!
//! Regions group locations through the [`RegionMapTable`](crate::graph::RegionMapTable).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::campaign::{Category, categorize};
use crate::command::Register;
use crate::crud::create::Create;
use crate::crud::edit::Edit;
use crate::field::{NameField, TextField};
use crate::icons;
use crate::lore::LoreKind;

/// Region editing commands
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(Region::build_create_command());
    reg.register(Region::build_edit_command());
}

categorize!(
    Region,
    Category::Lore(LoreKind::Region),
    icons::region(),
    "a",
    "region",
    "regions",
);

crate::lore::lore_entry! {
    Region, regions,
    "region", "regions", icons::region(),
    fields {
        /// Known names of this region.
        pub name: NameField,
        /// Key regional characteristics - climate, landscape, nature, population
        pub description: Option<TextField>,
    }
}
