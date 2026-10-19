//! Self-contained game state snapshot.
//!
//! # Campaign state
//! The campaign state is a large, interlinked representation of a
//! snapshot in time of a myte session. The campaign can be easily
//! duplicated, is fully JSON-compatible and exports its full
//! type tree into @myte/shared for use in frontend and backend.
//!
//! [`Brief`] groups text fields that set the overall tone and
//! direction of the campaign. Its sibling table of [`HouseRule`] entires
//! stores any expanded ruleset the DM and players should (try to)
//! uphold during the campaign.
//!
//! The [`Lorebook`] acts as a central database, recording
//! the canon lore of the play session as text and numbers
//! that can be looked up from the frontend via TS bindings
//! or from within the engine via inspection commands (TODO!).
//!
//! The [`WorldGraph`] holds all connections *between* lore entries
//! and any data related to these connections. The graph can be pruned to
//! discard any invalid links.
//!
//! ## Format versions
//!
//! Each stable campaign format carries a [`Version`] tag. A format reads only its own tag, so
//! a file of an older format fails to load until a migration converts it.
//!
//! A format owns the serde shape of its components, [`LoreId`](crate::lore::LoreId) and
//! [`Holder`](crate::graph::placement::Holder) included. The primitives below are shared by all
//! formats, and their serde shape is frozen:
//!
//! - [`Id`](crate::id::Id), [`Table`]
//! - [`TextField`](crate::field::TextField), [`LineField`], [`NameField`](crate::field::NameField)
//! - [`FieldValue`](crate::metadata::schema::FieldValue)
//! - [`Version`]
//!
//! ## Campaign component co-dependencies
//!
//! - [`WorldGraph`] stores references to entries in [`Lorebook`].
//! - Scene (TODO) stores references to entries in [`Lorebook`] and **needs [`WorldGraph`] to resolve the
//!   expanded scene view for context rendering** - pulling in all lore entries with links to stuff in
//!   the scene, curating a relevant subset of the full campaign state to avoid polluting agent context.

pub mod version;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::brief::Brief;
use crate::clock::Clock;
use crate::field::LineField;
use crate::graph::WorldGraph;
use crate::lore::Lorebook;
use crate::metadata::Metadata;
use crate::rule::HouseRule;
use crate::table::Table;
use version::Version;

/// Represents the world, lore and story of an ongoing myte campaign.
#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
#[ts(export_to = "core/")]
pub struct Campaign {
    /// The format version. See [`version`].
    #[ts(type = "1")]
    pub version: Version<1>,
    /// Campaign-wide direction and tone settings.
    pub brief: Brief,
    /// The in-world date and time.
    pub clock: Clock,
    /// House rules the DM and players should uphold.
    pub rules: Table<HouseRule>,
    /// The authored world content.
    pub lore: Lorebook,
    /// Links between lore entries.
    pub graph: WorldGraph,
    /// Structured metadata for lorebook entries.
    pub meta: Metadata,
}

impl Campaign {
    pub fn title(&self) -> Option<&str> {
        self.brief.title.as_ref().map(LineField::as_str)
    }
}
