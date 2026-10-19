use serde::{Deserialize, Serialize};

use crate::Campaign;
use crate::command::{Command, Invoke};
use crate::field::LineField;
use crate::icons;
use crate::id::Id;
use crate::link::OneToMany;
use crate::validate::Issues;
use crate::versions::v1::graph::placement::{Holder, Placement};
use crate::versions::v1::graph::{GraphError, require};
use crate::versions::v1::lore::Item;

/// Tie items to the character or location that holds them.
/// Each item may only have one holder.
pub type ItemPlacement = OneToMany<Holder, Id<Item>, Placement>;

/// Args for the `place_item` command. See [`PlaceItem`].
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PlaceItemArgs {
    /// The item to place.
    item_id: Id<Item>,
    /// The new holder: a character (carried) or a location (lying in the scene).
    holder: Holder,
    /// Optionally describe where or how the item is held; hard cap at 80 characters.
    /// For example "worn on a chain" or "under the floorboards".
    position: Option<LineField>,
}

/// Command: place an item with a character or at a location.
/// Takes the item away from any previous holder.
pub struct PlaceItem;

impl Command for PlaceItem {
    const CMD_NAME: &'static str = "place_item";

    fn description(&self) -> String {
        "Give an item to a character, or place it at a location. Takes the item away from any previous holder."
            .to_string()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        format!("{0}{1}", icons::item(), icons::pin()).into()
    }

    fn summary(&self, args: &Self::Args, _: &Campaign) -> String {
        format!("Place item {0} with {1}", args.item_id, args.holder)
    }
}

impl Invoke for PlaceItem {
    type Args = PlaceItemArgs;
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
        require(c, args.item_id.clone())?;
        require(c, args.holder.clone())?;

        let evicted = c.graph.item_placement.add(
            args.holder,
            args.item_id,
            Placement {
                position: args.position,
            },
        );
        Ok(match evicted {
            Some((previous, _)) => format!("Item taken away from {previous}."),
            None => "Item placed.".to_string(),
        })
    }
}

/// Args for the `unplace_item` command. See [`UnplaceItem`].
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct UnplaceItemArgs {
    /// The item to affect.
    item_id: Id<Item>,
}

/// Command: remove an item from its holder, if any.
pub struct UnplaceItem;

impl Command for UnplaceItem {
    const CMD_NAME: &'static str = "unplace_item";

    fn description(&self) -> String {
        "Remove an item from its holder. The item then has no known whereabouts.".to_string()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        format!("{0}{1}", icons::delete(), icons::item()).into()
    }

    fn summary(&self, args: &Self::Args, _: &Campaign) -> String {
        format!("Remove item {0} from its holder", args.item_id)
    }
}

impl Invoke for UnplaceItem {
    type Args = UnplaceItemArgs;
    type Output<'c> = String;
    type Error = GraphError;

    fn invoke<'c>(
        &self,
        args: Self::Args,
        c: &'c mut Campaign,
    ) -> Result<Self::Output<'c>, Self::Error> {
        Ok(match c.graph.item_placement.remove(&args.item_id) {
            Some((previous, _)) => format!("Item removed from {previous}."),
            None => "Item had no holder. Nothing changed.".to_string(),
        })
    }
}
