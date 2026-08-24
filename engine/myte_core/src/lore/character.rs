use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::field::{NameField, TextField};
use crate::icons;

crate::lore::lore_entry! {
    Character, characters,
    "character", "characters", icons::character(),
    fields {
        /// Name of this character. Use `alts` to track nicknames.
        pub name: NameField,
        /// Short base description; physical looks, key alignments, core traits.
        pub description: Option<TextField>,
        /// Likes, dislikes, habits, secrets.
        pub personality: Option<TextField>,
        /// A place, a mystery or a short punchy backstory.
        pub background: Option<TextField>,
    }
}
