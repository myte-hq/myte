use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Campaign;
use crate::campaign::clock::TimeSpan;
use crate::campaign::graph::{GraphError, require};
use crate::campaign::lore::location::Location;
use crate::command::command;
use crate::document::Print;
use crate::field::TextField;
use crate::icons;
use crate::id::Id;
use crate::link::Adjacency;

/// Adjacency links between locations.
pub type LocationLinks = Adjacency<Location, LocationLink>;

/// Edge data for location-to-location links.
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
#[ts(export_to = "core/")]
pub struct LocationLink {
    /// Distance narration for travel descriptions.
    pub distance: TextField,
    /// The in-world time of a trip along this link, in either direction.
    pub travel: TimeSpan,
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

command! {
    /// Command: connect two locations with a travel distance.
    pub struct ConnectLocations,
    args = {
        /// Left location ID.
        left: Id<Location>,
        /// Right location ID.
        right: Id<Location>,
        /// Distance narration for travel descriptions.
        distance: TextField,
        /// The in-world time of a trip along the link: numbers with units, for example `20m`
        /// or `1d 4h`. Units: `y`, `mo`, `d`, `h`, `m`, `s`. Moves of the party advance the
        /// clock by this time.
        travel: TimeSpan,
    },
    description = "Connect two locations with a travel distance and a travel time.",
    icon = [icons::location(), icons::link(), icons::location()],
    output = ConnectLocationOutput,
    error = GraphError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl ConnectLocations {
    fn summarize(&self, args: &ConnectLocationsArgs, _: &Campaign) -> String {
        format!("Link locations {0} and {1}", args.left, args.right)
    }

    fn apply(
        &self,
        args: ConnectLocationsArgs,
        c: &mut Campaign,
    ) -> Result<ConnectLocationOutput, GraphError> {
        require(c, args.left.clone())?;
        require(c, args.right.clone())?;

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
                travel: args.travel,
            },
        );

        Ok(output)
    }
}

command! {
    /// Command: break the link between two locations, in both directions.
    pub struct DisconnectLocations,
    args = {
        /// Left location ID.
        left: Id<Location>,
        /// Right location ID.
        right: Id<Location>,
    },
    description = "Breaks any existing link between locations.",
    icon = [icons::location(), icons::unlink(), icons::location()],
    output = &'static str,
    error = GraphError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl DisconnectLocations {
    fn summarize(&self, args: &DisconnectLocationsArgs, _: &Campaign) -> String {
        format!("Unlink locations {0} and {1}", args.left, args.right)
    }

    fn apply(
        &self,
        args: DisconnectLocationsArgs,
        c: &mut Campaign,
    ) -> Result<&'static str, GraphError> {
        // TODO: Check first, print a nice message if no link was found.
        c.graph.location_links.disconnect(&args.left, &args.right);
        Ok("Locations disconnected.")
    }
}
