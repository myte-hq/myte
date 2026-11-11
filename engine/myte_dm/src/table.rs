//! The table view: the session facts of a play prompt, as engine types.
//!
//! The backend owns seats and the initiative. It builds a [`TableView`] per prompt, in every
//! mode, and sends it in [`PromptInput::table`](crate::prompt::PromptInput::table). The view
//! carries ids only, never world data, so the campaign stays blind to session concerns.
//! Only a play prompt has an active slot.
//!
//! A turn belongs to a [`Slot`]: a seat link, or the World. The World slot is the DM seat:
//! the Dungeon Master resolves the NPCs and the companions there. An *initiative pass* is
//! each on-screen seat link in initiative order, then World. [`next_slot`] skips seat links
//! whose character is off-screen.
//!
//! v1 has structured sessions only: the initiative decides who acts next.

use myte_core::Campaign;
use myte_core::campaign::lore::Character;
use myte_core::id::Id;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A seat id, chosen by the backend.
pub type SeatId = String;

/// A seat that acts through one party member. A seat with two characters has two links,
/// and each link gets its own slot in the pass.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
pub struct SeatLink {
    pub seat: SeatId,
    pub character: Id<Character>,
}

/// Whose turn a play checkpoint holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Slot {
    Seat { link: SeatLink },
    /// The DM seat: the Dungeon Master plays NPCs, companions and the world.
    World,
}

/// The table facts of one prompt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
pub struct TableView {
    /// Seat links in initiative order. The backend drops links to characters that
    /// are not in the party.
    pub initiative: Vec<SeatLink>,
    /// The slot of the active checkpoint. `None` outside play mode.
    pub active: Option<Slot>,
}

impl Slot {
    /// The character of a seat slot.
    pub fn character(&self) -> Option<&Id<Character>> {
        match self {
            Slot::Seat { link } => Some(&link.character),
            Slot::World => None,
        }
    }

    pub fn is_world(&self) -> bool {
        matches!(self, Slot::World)
    }

    /// A short label, for example "Alice (seat Ana)" or "World".
    pub fn label(&self, c: &Campaign) -> String {
        match self {
            Slot::Seat { link } => format!("{} (seat {})", c.character_name(&link.character), link.seat),
            Slot::World => "World".to_string(),
        }
    }
}

impl TableView {
    /// The characters that a seat plays, with their seat ids.
    pub fn seats(&self) -> Vec<(Id<Character>, String)> {
        (self.initiative.iter())
            .map(|link| (link.character.clone(), link.seat.clone()))
            .collect()
    }

    /// The first slot of a pass.
    pub fn first_slot(&self, campaign: &Campaign) -> Slot {
        first_on_screen(self.initiative.iter(), campaign)
    }
}

fn first_on_screen<'a>(links: impl Iterator<Item = &'a SeatLink>, campaign: &Campaign) -> Slot {
    links
        .filter(|link| campaign.on_screen(&link.character))
        .map(|link| Slot::Seat { link: link.clone() })
        .next()
        .unwrap_or(Slot::World)
}

/// The slot after the active slot: the next on-screen seat link in initiative order,
/// else World. After World, and with no active slot, the next pass starts.
pub fn next_slot(table: &TableView, campaign: &Campaign) -> Slot {
    match &table.active {
        None | Some(Slot::World) => table.first_slot(campaign),
        Some(Slot::Seat { link }) => match table.initiative.iter().position(|l| l == link) {
            Some(index) => first_on_screen(table.initiative[index + 1..].iter(), campaign),
            None => Slot::World,
        },
    }
}
