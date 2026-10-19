use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Campaign;
use crate::command::command;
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

command! {
    /// Command: add a location to a region.
    /// Removes any existing region link for the location.
    /// Adding a location creates a map marker, with the location's optional role in the region.
    pub struct AddLocationToRegion,
    args = {
        /// The location to add.
        location_id: Id<Location>,
        /// The target region.
        region_id: Id<Region>,
        /// Optionally assign a role to this location's map marker; hard cap at 80 characters.
        /// The role should specify what the location means to that region, i.e. "capital".
        role: Option<LineField>,
    },
    description = "Add a location as part of a region.",
    icon = [icons::location(), icons::pin(), icons::region()],
    output = String,
    error = GraphError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl AddLocationToRegion {
    fn summarize(&self, args: &AddLocationToRegionArgs, _: &Campaign) -> String {
        format!(
            "Add location {0} to region {1}",
            args.location_id, args.region_id
        )
    }

    fn apply(&self, args: AddLocationToRegionArgs, c: &mut Campaign) -> Result<String, GraphError> {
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

command! {
    /// Command: remove a location from the region it is attached to, if any.
    pub struct RemoveLocationFromRegion,
    args = {
        /// The location to affect.
        location_id: Id<Location>,
    },
    description = "Remove a location from the region it is attached to.",
    icon = [icons::region(), icons::delete(), icons::location()],
    output = String,
    error = GraphError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl RemoveLocationFromRegion {
    fn summarize(&self, args: &RemoveLocationFromRegionArgs, _: &Campaign) -> String {
        format!("Remove location {0} from region", args.location_id)
    }

    fn apply(
        &self,
        args: RemoveLocationFromRegionArgs,
        c: &mut Campaign,
    ) -> Result<String, GraphError> {
        Ok(match c.graph.location_map.remove(&args.location_id) {
            Some((previous, _)) => format!("Location removed from region {previous}."),
            None => "Location was not in any region. Nothing changed.".to_string(),
        })
    }
}
