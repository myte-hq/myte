use myte_core::id::Id;
use myte_core::lore::Character;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A bounded set of possible actions a player can make as a character.
/// Each action displays as a string that can be used to resolve a turn using the DM agent
/// Forming a template for what players can and cannot do, and gives the
/// action agent a guide on how to help players and block illegal actions.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PlayerAction {
    Do(String),
    Say(String),
}

/// A player action tied to a character ID that is assumed to be valid.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct CharacterAction {
    character: Id<Character>,
    action: PlayerAction,
}
