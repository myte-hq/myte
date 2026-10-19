use crate::Campaign;
use crate::command::command;
use crate::field::LineField;
use crate::icons;
use crate::id::Id;
use crate::link::OneToMany;
use crate::validate::Issues;
use crate::versions::v1::graph::placement::Placement;
use crate::versions::v1::graph::{GraphError, require};
use crate::versions::v1::lore::{Character, Location};

/// Tie characters to the location they are at.
/// Each character may only be at one location.
pub type CharacterPlacement = OneToMany<Id<Location>, Id<Character>, Placement>;

command! {
    /// Command: place a character at a location.
    /// Moves the character away from any previous location.
    pub struct PlaceCharacter,
    args = {
        /// The character to place.
        character_id: Id<Character>,
        /// The target location.
        location_id: Id<Location>,
        /// Optionally describe where the character is within the location; hard cap at 80 characters.
        /// For example "behind the bar".
        position: Option<LineField>,
    },
    description = "Place a character at a location. Moves the character away from any previous location.",
    icon = [icons::character(), icons::pin(), icons::location()],
    output = String,
    error = GraphError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl PlaceCharacter {
    fn summarize(&self, args: &PlaceCharacterArgs, _: &Campaign) -> String {
        format!(
            "Place character {0} at location {1}",
            args.character_id, args.location_id
        )
    }

    fn apply(&self, args: PlaceCharacterArgs, c: &mut Campaign) -> Result<String, GraphError> {
        let mut issues = Issues::new();
        issues.field("position", &args.position);
        if !issues.is_empty() {
            return Err(GraphError::Validation(issues));
        }
        require(c, args.character_id.clone())?;
        require(c, args.location_id.clone())?;

        let evicted = c.graph.character_placement.add(
            args.location_id,
            args.character_id,
            Placement {
                position: args.position,
            },
        );
        Ok(match evicted {
            Some((previous, _)) => format!("Character moved away from location {previous}."),
            None => "Character placed.".to_string(),
        })
    }
}

command! {
    /// Command: remove a character from the location it is at, if any.
    pub struct UnplaceCharacter,
    args = {
        /// The character to affect.
        character_id: Id<Character>,
    },
    description = "Remove a character from the location it is at. The character then has no known whereabouts.",
    icon = [icons::location(), icons::delete(), icons::character()],
    output = String,
    error = GraphError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl UnplaceCharacter {
    fn summarize(&self, args: &UnplaceCharacterArgs, _: &Campaign) -> String {
        format!("Remove character {0} from location", args.character_id)
    }

    fn apply(&self, args: UnplaceCharacterArgs, c: &mut Campaign) -> Result<String, GraphError> {
        Ok(
            match c.graph.character_placement.remove(&args.character_id) {
                Some((previous, _)) => format!("Character removed from location {previous}."),
                None => "Character was not at any location. Nothing changed.".to_string(),
            },
        )
    }
}
