//! Types related to player/character actions in gameplay

use myte_core::icons;
use myte_core::id::Id;
use myte_core::lore::character::Character;
use myte_core::lore::item::Item;
use myte_core::lore::location::Location;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A bounded set of possible actions a player can make as a character.
/// Each action displays as a string that can be used to resolve a turn using the DM agent
/// Forming a template for what players can and cannot do, and gives the
/// action agent a guide on how to help players and block illegal actions.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PlayerAction {
    /// Say something out loud.
    Talk { dialogue: String },
    /// Express something non-verbally.
    Emote { emote: String },
    /// Interact with a nearby character or item.
    Interact { with: InteractWith },
    /// Attack a nearby character.
    Attack { target: Id<Character> },
    /// Travel to a connected location.
    Travel { to: Id<Location> },
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InteractWith {
    Character { id: Id<Character> },
    Item { id: Id<Item> },
}

impl PlayerAction {
    pub fn name(&self) -> &'static str {
        match self {
            PlayerAction::Talk { .. } => "Talk",
            PlayerAction::Emote { .. } => "Emote",
            PlayerAction::Interact { .. } => "Interact",
            PlayerAction::Attack { .. } => "Attack",
            PlayerAction::Travel { .. } => "Travel",
        }
    }

    pub fn icon(&self) -> &'static str {
        match self {
            PlayerAction::Talk { .. } => icons::talk(),
            PlayerAction::Emote { .. } => icons::emote(),
            PlayerAction::Interact { .. } => icons::interact(),
            PlayerAction::Attack { .. } => icons::attack(),
            PlayerAction::Travel { .. } => icons::travel(),
        }
    }
}

impl std::fmt::Display for PlayerAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{0} {1}", self.icon(), self.name())
    }
}

/// A player action tied to a character ID that is assumed to be valid.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
pub struct CharacterAction {
    character: Id<Character>,
    action: PlayerAction,
}

impl std::fmt::Display for CharacterAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "character action: {}", self.action)
    }
}
