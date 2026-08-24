use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::field::TextField;
use crate::id::Id;
use crate::lore::location::Location;
use crate::lore::region::Region;
use link::LinkTable;

pub mod link;

/// Holds all relationship data between lore entries that lives outside the
/// lore tables themselves. This is the graph layer on top of the lore nodes.
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
pub struct WorldGraph {
    pub connected_locations: LocationLinkTable,
    pub region_map: RegionMapTable,
}

/// Symmetric adjacency links between locations.
/// Insert both directions (A→B and B→A) on link creation so that
/// `links_from` returns all neighbors without a reverse lookup.
pub type LocationLinkTable = LinkTable<Id<Location>, Id<Location>, LocationLink>;

/// Edge data for location-to-location links.
/// `distance` is a free-text field for travel descriptions.
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
pub struct LocationLink {
    pub distance: TextField,
}

/// Tie locations to regions to group them and create kingdoms.
/// Each location may only map to one region. Use `insert_unique_src` to enforce on insertion.
pub type RegionMapTable = LinkTable<Id<Region>, Id<Location>, ()>;
