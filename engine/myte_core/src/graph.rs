//! Links lorebook entries together in link tables.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::campaign::Campaign;
use crate::command::{Command, Invoke, Register};
use crate::crud::Issues;
use crate::document::Print;
use crate::field::{LineField, TextField};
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
    reg.register(AddLocationToRegion);
    reg.register(RemoveLocationFromRegion);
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

/// Adjacency links between locations.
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
    pub role: Option<LineField>,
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

pub enum ConnectLocationOutput {
    Connected,
    Replaced,
}
impl Print for ConnectLocationOutput {
    fn print<'a>(&'a self, doc: &mut crate::document::Document<'a>) {
        doc.paragraph(match self {
            ConnectLocationOutput::Connected => "Locations connected.",
            ConnectLocationOutput::Replaced => "Replaced an existing connection.",
        });
    }
}

/// Args for the `disconnect_locations` command. See [`DisconnectLocations`].
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct DisconnectLocationArgs {
    /// Left location ID.
    left: Id<Location>,
    /// Right location ID.
    right: Id<Location>,
}

#[derive(Debug, thiserror::Error)]
pub enum GraphError {
    #[error("missing entry")]
    MissingEntry,
    /// The args failed validation. The campaign was not modified.
    #[error("{0}")]
    Validation(Issues),
}

/// Command: connect two locations with a travel distance.
/// Writes both directions of the [`LocationLinkTable`].
pub struct ConnectLocations;

impl Command for ConnectLocations {
    const CMD_NAME: &'static str = "connect_locations";

    fn description(&self) -> String {
        "Connect two locations with a given travel distance.".to_string()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        format!("{0}{1}{0}", icons::location(), icons::link()).into()
    }

    fn summary(&self, args: &Self::Args, _: &Campaign) -> String {
        format!("Link locations {0} and {1}", args.left, args.right)
    }
}

impl Invoke for ConnectLocations {
    type Args = ConnectLocationArgs;
    type Output = ConnectLocationOutput;
    type Error = GraphError;

    fn invoke(&self, args: Self::Args, c: &mut Campaign) -> Result<Self::Output, Self::Error> {
        let output = if c.graph.location_links.edge_exists(&args.left, &args.right) {
            ConnectLocationOutput::Replaced
        } else {
            ConnectLocationOutput::Connected
        };

        c.graph.location_links.connect(
            args.left,
            args.right,
            LocationLink {
                distance: args.distance,
            },
        );

        Ok(output)
    }
}

/// Command: break the link between two locations, in both directions.
/// Removes the pair from the [`LocationLinkTable`].
pub struct DisconnectLocations;

impl Command for DisconnectLocations {
    const CMD_NAME: &'static str = "disconnect_locations";

    fn description(&self) -> String {
        "Breaks any existing link between locations.".to_string()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        format!("{0}{1}{0}", icons::location(), icons::unlink()).into()
    }

    fn summary(&self, args: &Self::Args, _: &Campaign) -> String {
        format!("Unlink locations {0} and {1}", args.left, args.right)
    }
}

impl Invoke for DisconnectLocations {
    type Args = DisconnectLocationArgs;
    type Output = &'static str;
    type Error = GraphError;

    fn invoke(&self, args: Self::Args, c: &mut Campaign) -> Result<Self::Output, Self::Error> {
        // TODO: Check first, print a nice message if no link was found.
        c.graph.location_links.disconnect(&args.left, &args.right);
        Ok("Locations disconnected.")
    }
}

/// Args for the `add_location_to_region` command. See [`AddLocationToRegion`].
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct AddLocationToRegionArgs {
    /// The location to add.
    location_id: Id<Location>,
    /// The target region.
    region_id: Id<Region>,
    /// Optionally assign a role to this location's map marker; hard cap at 80 characters.
    /// The role should specify what the location means to that region, i.e. "capital".
    role: Option<LineField>,
}

/// Command: add a location to a region.
/// Removes any existing region link for the location.
/// Adding a location creates a map marker, with the location's optional role in the region.
pub struct AddLocationToRegion;

impl Command for AddLocationToRegion {
    const CMD_NAME: &'static str = "add_location_to_region";

    fn description(&self) -> String {
        "Add a location as part of a region.".to_string()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        format!(
            "{0}{1}{2}",
            icons::region(),
            icons::pin(),
            icons::location()
        )
        .into()
    }

    fn summary(&self, args: &Self::Args, _: &Campaign) -> String {
        format!(
            "Add location {0} to region {1}",
            args.location_id, args.region_id
        )
    }
}

impl Invoke for AddLocationToRegion {
    type Args = AddLocationToRegionArgs;
    type Output = &'static str;
    type Error = GraphError;

    fn invoke(&self, args: Self::Args, c: &mut Campaign) -> Result<Self::Output, Self::Error> {
        let mut issues = Issues::new();
        issues.field("role", &args.role);
        if !issues.is_empty() {
            return Err(GraphError::Validation(issues));
        }
        c.graph.region_map.add(
            args.region_id,
            args.location_id,
            MapMarker { role: args.role },
        );
        Ok("Location added to region.")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct RemoveLocationFromRegionArgs {
    /// The location to affect.
    location_id: Id<Location>,
}

/// Command: remove a location from the region it is attached to, if any.
pub struct RemoveLocationFromRegion;

impl Command for RemoveLocationFromRegion {
    const CMD_NAME: &'static str = "remove_location_from_region";

    fn description(&self) -> String {
        "Remove a location from the region it is attached to.".to_string()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        format!(
            "{0}{1}{2}",
            icons::region(),
            icons::delete(),
            icons::location()
        )
        .into()
    }

    fn summary(&self, args: &Self::Args, _: &Campaign) -> String {
        format!("Remove location {0} from region", args.location_id)
    }
}

impl Invoke for RemoveLocationFromRegion {
    type Args = AddLocationToRegionArgs;
    type Output = &'static str;
    type Error = GraphError;

    fn invoke(&self, args: Self::Args, c: &mut Campaign) -> Result<Self::Output, Self::Error> {
        c.graph.region_map.remove(&args.location_id);
        Ok("Location removed from region.")
    }
}
