//! Character lore entries: the people and creatures of a campaign world.

use crate::command::Register;
use crate::crud::{Create, Edit};
use crate::entry::entry;
use crate::field::{LineField, NameField, TextField};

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
        /// Voice characteristics, if this character can speak.
        pub voice: Option<LineField>,
        /// Visual character description. Species, shape, clothes.
        pub visual: Option<TextField>,
        /// Drives character behaviour. Likes, dislikes, habits, secrets.
        pub personality: Option<TextField>,
        /// Optional flavor. A place, a mystery or a short punchy backstory.
        pub background: Option<TextField>,
    },
    label = name,
}
