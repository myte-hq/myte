use crate::Campaign;
use crate::command::command;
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

command! {
    /// Command: place an item with a character or at a location.
    /// Takes the item away from any previous holder.
    pub struct PlaceItem,
    args = {
        /// The item to place.
        item_id: Id<Item>,
        /// The new holder: a character (carried) or a location (lying in the scene).
        holder: Holder,
        /// Optionally describe where or how the item is held; hard cap at 80 characters.
        /// For example "worn on a chain" or "under the floorboards".
        position: Option<LineField>,
    },
    description = "Give an item to a character, or place it at a location. Takes the item away from any previous holder.",
    icon = [icons::item(), icons::pin()],
    output = String,
    error = GraphError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl PlaceItem {
    fn summarize(&self, args: &PlaceItemArgs, _: &Campaign) -> String {
        format!("Place item {0} with {1}", args.item_id, args.holder)
    }

    fn apply(&self, args: PlaceItemArgs, c: &mut Campaign) -> Result<String, GraphError> {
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

command! {
    /// Command: remove an item from its holder, if any.
    pub struct UnplaceItem,
    args = {
        /// The item to affect.
        item_id: Id<Item>,
    },
    description = "Remove an item from its holder. The item then has no known whereabouts.",
    icon = [icons::delete(), icons::item()],
    output = String,
    error = GraphError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl UnplaceItem {
    fn summarize(&self, args: &UnplaceItemArgs, _: &Campaign) -> String {
        format!("Remove item {0} from its holder", args.item_id)
    }

    fn apply(&self, args: UnplaceItemArgs, c: &mut Campaign) -> Result<String, GraphError> {
        Ok(match c.graph.item_placement.remove(&args.item_id) {
            Some((previous, _)) => format!("Item removed from {previous}."),
            None => "Item had no holder. Nothing changed.".to_string(),
        })
    }
}
