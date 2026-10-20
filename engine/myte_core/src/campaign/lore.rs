//! Lorebook and its content types; the backing "database" for user-authored worldbuilding.

use crate::icons;

pub mod character;
pub mod item;
pub mod location;
mod macros;
pub mod region;

pub use character::Character;
pub use item::Item;
pub use location::Location;
pub use region::Region;

use macros::lorebook;

// Note that lorebook items are roughtly sorted by their "size" and/or centrality in the game world;
// there is a clear ordering to be kept when extending the book

lorebook! {
    Region    in regions    { singular: "region",    plural: "regions",    article: "a",  icon: icons::region() },
    Location  in locations  { singular: "location",  plural: "locations",  article: "a",  icon: icons::location() },
    Character in characters { singular: "character", plural: "characters", article: "a",  icon: icons::character() },
    Item      in items      { singular: "item",      plural: "items",      article: "an", icon: icons::item() },
}
