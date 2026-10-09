//! Links lorebook entries together in link tables.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::command::Register;
use crate::crud::Issues;
use crate::graph::location_links::{ConnectLocations, DisconnectLocations, LocationLinks};
use crate::graph::location_map::{AddLocationToRegion, LocationMap, RemoveLocationFromRegion};

pub mod link;
pub mod location_links;
pub mod location_map;

/// Full set of world graph editing commands.
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(ConnectLocations);
    reg.register(DisconnectLocations);
    reg.register(AddLocationToRegion);
    reg.register(RemoveLocationFromRegion);
}

/// Holds all relationship data between lore entries that lives outside the
/// lore tables themselves. This is the graph layer on top of the lore nodes.
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
pub struct WorldGraph {
    /// Adjacency links between [`Location`]s, carrying travel distance. See [`LocationLinkTable`].
    pub location_links: LocationLinks,
    /// Assignment of locations to regions, carrying map marker data. See [`RegionMapTable`].
    pub location_map: LocationMap,
}

/// World graph operation errors.
#[derive(Debug, thiserror::Error)]
pub enum GraphError {
    #[error("missing entry")]
    MissingEntry,
    /// The args failed validation. The campaign was not modified.
    #[error("{0}")]
    Validation(Issues),
}
