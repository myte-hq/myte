//! Links lorebook entries together in link tables.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::command::{Command, CommandOutput, Register};
use crate::field::{LabelField, TextField};
use crate::graph::link::Adjacency;
use crate::graph::link::OneToMany;
use crate::icons;
use crate::id::Id;
use crate::lore::location::Location;
use crate::lore::region::Region;

pub mod link;

/// Full set of world graph editing commands.
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(ConnectLocations);
    reg.register(DisconnectLocations);
}

/// Holds all relationship data between lore entries that lives outside the
/// lore tables themselves. This is the graph layer on top of the lore nodes.
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
pub struct WorldGraph {
    /// Adjacency links between [`Location`]s, carrying travel distance. See [`LocationLinkTable`].
    pub location_links: LocationLinkTable,
    /// Assignment of locations to regions, carrying map marker data. See [`RegionMapTable`].
    pub region_map: RegionMapTable,
}

/// Symmetric adjacency links between locations.
/// Insert both directions (A→B and B→A) on link creation so that
/// `links_from` returns all neighbors without a reverse lookup.
pub type LocationLinkTable = Adjacency<Location, LocationLink>;

/// Edge data for location-to-location links.
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
pub struct LocationLink {
    /// Distance narration for travel descriptions.
    pub distance: TextField,
}

/// Tie locations to regions to group them and create kingdoms.
/// Each location may only map to one region.
pub type RegionMapTable = OneToMany<Region, Location, MapMarker>;

/// Edge data for locations linked to regions, decorating the region with "map markers".
#[derive(Debug, Default, Clone, Serialize, Deserialize, schemars::JsonSchema, TS)]
pub struct MapMarker {
    /// Role of the location within the region, for example "capital".
    pub role: Option<LabelField>,
}

/// Args for the `connect_locations` command. See [`ConnectLocations`].
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ConnectLocationArgs {
    /// Left location ID.
    left: Id<Location>,
    /// Right location ID.
    right: Id<Location>,
    /// Distance narration for travel descriptions.
    distance: TextField,
}

/// Args for the `disconnect_locations` command. See [`DisconnectLocations`].
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct DisconnectLocationArgs {
    /// Left location ID.
    left: Id<Location>,
    /// Right location ID.
    right: Id<Location>,
}

/// Command: connect two locations with a travel distance.
/// Writes both directions of the [`LocationLinkTable`].
pub struct ConnectLocations;
impl Command for ConnectLocations {
    type Args = ConnectLocationArgs;

    type OutputData = String;

    const CMD_NAME: &'static str = "connect_locations";

    fn description(&self) -> String {
        "Connect two locations with a given travel distance.".to_string()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        format!("{0}{1}{0}", icons::location(), icons::link()).into()
    }

    fn summary(&self, args: &Self::Args) -> String {
        format!("Link locations {0} and {1}", args.left, args.right)
    }

    fn invoke(
        &self,
        args: Self::Args,
        _: &crate::campaign::Campaign,
    ) -> crate::command::CommandResult<Self::OutputData> {
        // TODO: Check first, print a message if an existing link was overwritten
        Ok(
            CommandOutput::display(format!("📏 {}", args.distance)).and_mutate(move |c| {
                c.graph.location_links.connect(
                    args.left,
                    args.right,
                    LocationLink {
                        distance: args.distance,
                    },
                );
            }),
        )
    }
}

/// Command: break the link between two locations, in both directions.
/// Removes the pair from the [`LocationLinkTable`].
pub struct DisconnectLocations;
impl Command for DisconnectLocations {
    type Args = DisconnectLocationArgs;

    type OutputData = String;

    const CMD_NAME: &'static str = "disconnect_locations";

    fn description(&self) -> String {
        "Breaks any existing link between locations.".to_string()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        format!("{0}{1}{0}", icons::location(), icons::unlink()).into()
    }

    fn summary(&self, args: &Self::Args) -> String {
        format!("Unlink locations {0} and {1}", args.left, args.right)
    }

    fn invoke(
        &self,
        args: Self::Args,
        _: &crate::campaign::Campaign,
    ) -> crate::command::CommandResult<Self::OutputData> {
        // TODO: Check first, print a nice message if no link was found.
        Ok(
            CommandOutput::display("Unlinked".to_string()).and_mutate(move |c| {
                c.graph.location_links.disconnect(&args.left, &args.right);
            }),
        )
    }
}
