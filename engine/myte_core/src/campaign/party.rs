//! The party: the characters that the players and their companions play.
//!
//! Membership is a world fact. Who controls a member is a session fact, which the campaign
//! does not hold. A member is *on-screen* when its character is placed at the scene location.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Campaign;
use crate::campaign::lore::Character;
use crate::campaign::scene::{PlayError, require_character};
use crate::command::{Register, command};
use crate::icons;
use crate::id::Id;
use crate::table::Table;

/// Party commands.
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(JoinParty);
    reg.register(LeaveParty);
}

/// The party table. Each character is in it at most once.
pub type Party = Table<Member>;

/// A party member.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "core/")]
pub struct Member {
    pub character: Id<Character>,
}

impl Campaign {
    /// True when `character` is a party member.
    pub fn in_party(&self, character: &Id<Character>) -> bool {
        self.party.iter().any(|(_, m)| &m.character == character)
    }

    /// The characters of the party, in party order.
    pub fn members(&self) -> impl Iterator<Item = &Id<Character>> {
        self.party.iter().map(|(_, m)| &m.character)
    }

    /// True when `character` is placed at the scene location. False with no scene.
    pub fn on_screen(&self, character: &Id<Character>) -> bool {
        let Some(scene) = &self.scene else {
            return false;
        };
        self.graph
            .character_placement
            .parent(character)
            .is_some_and(|(location, _)| location == &scene.location)
    }
}

command! {
    /// Command: add a character to the party.
    pub struct JoinParty,
    args = {
        /// The character to add.
        character: Id<Character>,
    },
    description = "Add a character to the party.",
    icon = [icons::character(), icons::create(), icons::party()],
    output = String,
    error = PlayError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl JoinParty {
    fn summarize(&self, args: &JoinPartyArgs, c: &Campaign) -> String {
        format!("Add {} to the party", c.character_name(&args.character))
    }

    fn apply(&self, args: JoinPartyArgs, c: &mut Campaign) -> Result<String, PlayError> {
        require_character(c, &args.character)?;
        if c.in_party(&args.character) {
            return Err(PlayError::rejected("The character is in the party already."));
        }
        c.party.insert_new(Member {
            character: args.character,
        });
        Ok("The character joined the party.".to_string())
    }
}

command! {
    /// Command: remove a character from the party.
    pub struct LeaveParty,
    args = {
        /// The character to remove.
        character: Id<Character>,
    },
    description = "Remove a character from the party. The character stays in the world.",
    icon = [icons::character(), icons::delete(), icons::party()],
    output = String,
    error = PlayError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl LeaveParty {
    fn summarize(&self, args: &LeavePartyArgs, c: &Campaign) -> String {
        format!("Remove {} from the party", c.character_name(&args.character))
    }

    fn apply(&self, args: LeavePartyArgs, c: &mut Campaign) -> Result<String, PlayError> {
        let rows: Vec<_> = (c.party.iter())
            .filter(|(_, m)| m.character == args.character)
            .map(|(id, _)| id.clone())
            .collect();
        if rows.is_empty() {
            return Err(PlayError::rejected("The character is not in the party."));
        }
        for row in rows {
            c.party.remove(&row);
        }
        Ok("The character left the party.".to_string())
    }
}
