//! The current campaign format: a self-contained game state snapshot.
//!
//! # Campaign state
//! The campaign state is a large, interlinked representation of a
//! snapshot in time of a myte session. The campaign can be easily
//! duplicated, is fully JSON-compatible and exports its full
//! type tree into @myte/shared for use in frontend and backend.
//!
//! [`Brief`] groups text fields that set the overall tone and
//! direction of the campaign. Its sibling table of [`HouseRule`] entries
//! stores any expanded ruleset the DM and players should (try to)
//! uphold during the campaign.
//!
//! The [`Lorebook`] acts as a central database, recording
//! the canon lore of the play session as text and numbers
//! that can be looked up from the frontend via TS bindings,
//! or from within the engine via the campaign reading commands:
//! - [`search`](crate::search)
//! - [`inspect`](crate::inspect)
//!
//! The [`WorldGraph`] holds all connections *between* lore entries
//! and any data related to these connections. The graph can be pruned to
//! discard any invalid links.
//!
//! ## Campaign component co-dependencies
//!
//! - [`WorldGraph`] stores references to entries in [`Lorebook`].
//! - The [`Party`], the [`Scene`] and the [`story`] store references to entries
//!   in [`Lorebook`]. The scene **needs [`WorldGraph`] to resolve the scene view** for context
//!   rendering: the placements at the scene location decide who is on-screen.
//!
//! [`Campaign::prune`] removes the references to lore entries that are gone.
//!
//! # Format
//!
//! This module holds the current campaign format, and only the current one. A format change
//! edits this module in place. Old formats have no Rust types. They exist only as JSON: saved
//! campaigns, and one fixture for each stable format.
//!
//! [`Campaign`] carries a [`Version`] tag with the number [`VERSION`]. The tag reads only that
//! number, so serde never loads a campaign of another format by accident. [`Campaign::load`]
//! also loads stable formats below [`VERSION`], through the `migrate` module.
//!
//! Formats up to [`STABLE_VERSION`](crate::STABLE_VERSION) are stable. The current format is the newest stable format,
//! or the format after it. That next format is unstable: any commit can change its shape.
//! [`UNSTABLE`](crate::UNSTABLE) tells apps to warn that saves can break.
//!
//! To freeze the current format:
//!
//! 1. Set [`STABLE_VERSION`](crate::STABLE_VERSION) to [`VERSION`].
//! 2. Add a fixture of the format to the `migrate` module.
//!
//! After a freeze, the first change to the serde shape of this module starts a new format:
//!
//! 1. Increment [`VERSION`].
//! 2. Write the shape step for the old number.
//! 3. If old data can fill the new data, write a semantic step for the old number.
//!
//! The [primitives](crate::primitives) marked **Serde shape frozen** occur all through the
//! campaign tree. A change to their serde shape needs a shape step that finds each use. Make a
//! new type instead.

pub mod brief;
pub mod clock;
pub mod graph;
pub mod lore;
pub mod metadata;
pub mod party;
pub mod rule;
pub mod scene;
pub mod story;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::campaign::brief::Brief;
use crate::campaign::clock::Clock;
use crate::campaign::graph::WorldGraph;
use crate::campaign::lore::Lorebook;
use crate::campaign::metadata::Metadata;
use crate::campaign::party::Party;
use crate::campaign::rule::HouseRule;
use crate::campaign::scene::Scene;
use crate::campaign::story::SceneRecord;
use crate::field::LineField;
use crate::migrate::Version;
use crate::table::Table;

/// The number of this format, written as the `version` field.
pub const VERSION: u8 = 1;

/// Register all commands of this format.
pub fn commands<T: crate::command::Register>(reg: &mut T) {
    reg.register_group(brief::commands);
    reg.register_group(clock::commands);
    reg.register_group(rule::commands);
    reg.register_group(lore::commands);
    reg.register_group(graph::commands);
    reg.register_group(metadata::commands);
    reg.register_group(party::commands);
    reg.register_group(scene::commands);
    reg.register_group(scene::clear_commands);
    reg.register_group(scene::moves::commands);
    reg.register_group(scene::combat::commands);
    reg.register_group(story::commands);
    reg.register_group(story::correction_commands);
}

/// Represents the world, lore and story of an ongoing myte campaign.
#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
#[ts(export_to = "core/")]
pub struct Campaign {
    /// The format version. See [`Version`].
    #[ts(type = "1")]
    pub version: Version<VERSION>,
    /// Campaign-wide direction and tone settings.
    pub brief: Brief,
    /// The in-world date and time. `None` until `set_clock` seeds it.
    pub clock: Option<Clock>,
    /// House rules the DM and players should uphold.
    pub rules: Table<HouseRule>,
    /// The authored world content.
    pub lore: Lorebook,
    /// Links between lore entries.
    pub graph: WorldGraph,
    /// Structured metadata for lorebook entries.
    pub meta: Metadata,
    /// The characters of the party.
    pub party: Party,
    /// The scene that plays now. A new campaign has none.
    pub scene: Option<Scene>,
    /// Closed scenes, oldest first.
    pub story: Table<SceneRecord>,
}

impl Campaign {
    pub fn title(&self) -> Option<&str> {
        self.brief.title.as_ref().map(LineField::as_str)
    }

    /// Remove the references of the party, the scene and the story to lore entries that are gone.
    /// A log actor that is gone becomes `None`, and so does the location of a closed scene.
    /// Log text still names them. The scene location must exist, so a delete of it must fail
    /// before this runs.
    pub fn prune(&mut self) {
        let lore = self.lore.clone();
        let exists = |id: &crate::campaign::lore::LoreId| lore.exists(id);
        let character = |id: &crate::id::Id<crate::campaign::lore::Character>| {
            exists(&id.clone().into())
        };

        let gone: Vec<_> = (self.party.iter())
            .filter(|(_, m)| !character(&m.character))
            .map(|(id, _)| id.clone())
            .collect();
        for id in gone {
            self.party.remove(&id);
        }

        let prune_log = |log: &mut Table<story::LogEntry>| {
            for (_, entry) in log.iter_mut() {
                if entry.actor.as_ref().is_some_and(|a| !character(a)) {
                    entry.actor = None;
                }
                entry.refs.retain(|id| exists(id));
                entry.witnesses.retain(|id| character(id));
            }
        };
        if let Some(scene) = &mut self.scene {
            prune_log(&mut scene.log);
            if let Some(combat) = &mut scene.combat {
                for (_, side) in combat.sides.iter_mut() {
                    side.members.retain(|id| character(id));
                }
            }
        }
        for (_, record) in self.story.iter_mut() {
            prune_log(&mut record.log);
            if (record.location.as_ref()).is_some_and(|l| !exists(&l.clone().into())) {
                record.location = None;
            }
        }
    }
}
