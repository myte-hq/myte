//! Character lore entries: the people and creatures of a campaign world.

use crate::campaign::{Category, entry};
use crate::command::Register;
use crate::crud::{Create, Edit};
use crate::field::{NameField, TextField};
use crate::icons;
use crate::lore::LoreKind;

/// Character editing commands
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(Character::build_create_command());
    reg.register(Character::build_edit_command());
}

entry! {
    /// A character.
    pub struct Character {
        /// Name of this character. Use `alts` to track nicknames.
        pub name: NameField,
        /// Short base description; physical looks, key alignments, core traits.
        pub description: Option<TextField>,
        /// Likes, dislikes, habits, secrets.
        pub personality: Option<TextField>,
        /// A place, a mystery or a short punchy backstory.
        pub background: Option<TextField>,
    },
    label = name,
    stored = lore.characters,
    categorize = {
        Category::Lore(LoreKind::Character),
        icons::character(),
        "a",
        "character",
        "characters",
    }
}
