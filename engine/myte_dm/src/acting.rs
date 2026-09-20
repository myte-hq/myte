//! Types related to player/character actions in gameplay

use myte_core::id::Id;
use myte_core::lore::character::Character;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A bounded set of possible actions a player can make as a character.
/// Each action displays as a string that can be used to resolve a turn using the DM agent
/// Forming a template for what players can and cannot do, and gives the
/// action agent a guide on how to help players and block illegal actions.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PlayerAction {
    /// A physical action attempted by the character.
    Do(String),
    /// Something the character says out loud.
    Say(String),
}

impl std::fmt::Display for PlayerAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "player action")
    }
}

/// A player action tied to a character ID that is assumed to be valid.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct CharacterAction {
    character: Id<Character>,
    action: PlayerAction,
}

impl std::fmt::Display for CharacterAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "character action: {}", self.action)
    }
}
