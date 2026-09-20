//! Region lore entries: the large territories of a campaign world.
//!
//! Regions group locations through the [`RegionMapTable`](crate::graph::RegionMapTable).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::command::Register;
use crate::crud::create::Create;
use crate::crud::edit::Edit;
use crate::field::{NameField, TextField};
use crate::icons;

/// Region editing commands
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(Region::build_create_command());
    reg.register(Region::build_edit_command());
}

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
