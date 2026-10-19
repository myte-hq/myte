use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Campaign;
use crate::command::{Command, Invoke};
use crate::field::LineField;
use crate::icons;
use crate::id::Id;
use crate::link::OneToMany;
use crate::validate::Issues;
use crate::versions::v1::graph::{GraphError, require};
use crate::versions::v1::lore::location::Location;
use crate::versions::v1::lore::region::Region;

/// Tie locations to regions to group them and create kingdoms.
/// Each location may only map to one region.
pub type LocationMap = OneToMany<Id<Region>, Id<Location>, MapMarker>;

/// Edge data for locations linked to regions, decorating the region with "map markers".
#[derive(Debug, Default, Clone, Serialize, Deserialize, schemars::JsonSchema, TS)]
#[ts(export_to = "core/")]
pub struct MapMarker {
    /// Role of the location within the region, for example "capital".
    pub role: Option<LineField>,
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
            icons::location(),
            icons::pin(),
            icons::region()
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
    type Output<'c> = String;
    type Error = GraphError;

    fn invoke<'c>(
        &self,
        args: Self::Args,
        c: &'c mut Campaign,
    ) -> Result<Self::Output<'c>, Self::Error> {
        let mut issues = Issues::new();
        issues.field("role", &args.role);
        if !issues.is_empty() {
            return Err(GraphError::Validation(issues));
        }
        require(c, args.location_id.clone())?;
        require(c, args.region_id.clone())?;

        let evicted = c.graph.location_map.add(
            args.region_id,
            args.location_id,
            MapMarker { role: args.role },
        );
        Ok(match evicted {
            Some((previous, _)) => format!("Location moved away from region {previous}."),
            None => "Location added to region.".to_string(),
        })
    }
}

/// Args for the `remove_location_from_region` command. See [`RemoveLocationFromRegion`].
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
    type Args = RemoveLocationFromRegionArgs;
    type Output<'c> = String;
    type Error = GraphError;

    fn invoke<'c>(
        &self,
        args: Self::Args,
        c: &'c mut Campaign,
    ) -> Result<Self::Output<'c>, Self::Error> {
        Ok(match c.graph.location_map.remove(&args.location_id) {
            Some((previous, _)) => format!("Location removed from region {previous}."),
            None => "Location was not in any region. Nothing changed.".to_string(),
        })
    }
}
