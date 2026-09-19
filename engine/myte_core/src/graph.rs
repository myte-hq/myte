//! Links lorebook entries together in link tables.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::command::Register;
use crate::field::TextField;
use crate::graph::link::Adjacency;
use crate::graph::link::OneToMany;
use crate::lore::location::Location;
use crate::lore::region::Region;

pub mod link;

/// Full set of world graph editing commands.
pub fn commands<T: Register>(_reg: &mut T) {}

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
pub type LocationLinkTable = Adjacency<Location, LocationLink>;

/// Edge data for location-to-location links.
/// `distance` is a free-text field for travel descriptions.
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
pub struct LocationLink {
    pub distance: TextField,
}

/// Tie locations to regions to group them and create kingdoms.
/// Each location may only map to one region.
pub type RegionMapTable = OneToMany<Region, Location, ()>;
