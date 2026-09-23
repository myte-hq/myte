//! Character lore entries: the people and creatures of a campaign world.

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

/// Character editing commands
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(Character::build_create_command());
    reg.register(Character::build_edit_command());
}

categorize!(
    Character,
    Category::Lore(LoreKind::Character),
    icons::item(),
    "a",
    "character",
    "characters",
);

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
