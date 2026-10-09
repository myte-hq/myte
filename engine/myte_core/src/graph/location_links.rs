use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::campaign::Campaign;
use crate::command::{Command, Invoke, Register};
use crate::crud::Issues;
use crate::document::Print;
use crate::field::{LineField, TextField};
use crate::graph::GraphError;
use crate::graph::link::Adjacency;
use crate::graph::link::OneToMany;
use crate::icons;
use crate::id::Id;
use crate::lore::location::Location;
use crate::lore::region::Region;

/// Adjacency links between locations.
pub type LocationLinks = Adjacency<Location, LocationLink>;

/// Edge data for location-to-location links.
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
pub struct LocationLink {
    /// Distance narration for travel descriptions.
    pub distance: TextField,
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
