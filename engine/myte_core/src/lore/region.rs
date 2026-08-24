use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::field::{NameField, TextField};
use crate::icons;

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

