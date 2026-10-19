use serde::{Deserialize, Serialize};

use crate::Campaign;
use crate::command::{Command, Invoke};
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

/// Args for the `place_character` command. See [`PlaceCharacter`].
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PlaceCharacterArgs {
    /// The character to place.
    character_id: Id<Character>,
    /// The target location.
    location_id: Id<Location>,
    /// Optionally describe where the character is within the location; hard cap at 80 characters.
    /// For example "behind the bar".
    position: Option<LineField>,
}

/// Command: place a character at a location.
/// Moves the character away from any previous location.
pub struct PlaceCharacter;

impl Command for PlaceCharacter {
    const CMD_NAME: &'static str = "place_character";

    fn description(&self) -> String {
        "Place a character at a location. Moves the character away from any previous location."
            .to_string()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        format!(
            "{0}{1}{2}",
            icons::character(),
            icons::pin(),
            icons::location()
        )
        .into()
    }

    fn summary(&self, args: &Self::Args, _: &Campaign) -> String {
        format!(
            "Place character {0} at location {1}",
            args.character_id, args.location_id
        )
    }
}

impl Invoke for PlaceCharacter {
    type Args = PlaceCharacterArgs;
    type Output<'c> = String;
    type Error = GraphError;

    fn invoke<'c>(
        &self,
        args: Self::Args,
        c: &'c mut Campaign,
    ) -> Result<Self::Output<'c>, Self::Error> {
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

/// Args for the `unplace_character` command. See [`UnplaceCharacter`].
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct UnplaceCharacterArgs {
    /// The character to affect.
    character_id: Id<Character>,
}

/// Command: remove a character from the location it is at, if any.
pub struct UnplaceCharacter;

impl Command for UnplaceCharacter {
    const CMD_NAME: &'static str = "unplace_character";

    fn description(&self) -> String {
        "Remove a character from the location it is at. The character then has no known whereabouts."
            .to_string()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        format!(
            "{0}{1}{2}",
            icons::location(),
            icons::delete(),
            icons::character()
        )
        .into()
    }

    fn summary(&self, args: &Self::Args, _: &Campaign) -> String {
        format!("Remove character {0} from location", args.character_id)
    }
}

impl Invoke for UnplaceCharacter {
    type Args = UnplaceCharacterArgs;
    type Output<'c> = String;
    type Error = GraphError;

    fn invoke<'c>(
        &self,
        args: Self::Args,
        c: &'c mut Campaign,
    ) -> Result<Self::Output<'c>, Self::Error> {
        Ok(
            match c.graph.character_placement.remove(&args.character_id) {
                Some((previous, _)) => format!("Character removed from location {previous}."),
                None => "Character was not at any location. Nothing changed.".to_string(),
            },
        )
    }
}
