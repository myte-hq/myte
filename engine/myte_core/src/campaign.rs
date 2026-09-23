//! Self-contained game state snapshot.
//!
//! # Campaign state
//! The campaign state is a large, interlinked representation of a
//! snapshot in time of a myte session. The campaign can be easily
//! duplicated, is fully JSON-compatible and exports its full
//! type tree into @myte/shared for use in frontend and backend.
//!
//! [`Directives`] groups text fields that set the overall tone and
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
//! ## Campaign component co-dependencies
//!
//! - [`WorldGraph`] stores references to entries in [`Lorebook`].
//! - Scene (TODO) stores references to entries in [`Lorebook`] and **needs [`WorldGraph`] to resolve the
//!   expanded scene view for context rendering** - pulling in all lore entries with links to stuff in
//!   the scene, curating a relevant subset of the full campaign state to avoid polluting agent context.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::directive::Directives;
use crate::graph::WorldGraph;
use crate::lore::Lorebook;
use crate::meta::Metadata;
use crate::rule::HouseRule;
use crate::table::Table;

mod category;
mod entry;
mod kind;
mod macros;
mod store;

pub use category::{Categorize, Category};
pub use entry::{Addressable, Entry, Label, Mint, Singleton};

pub(crate) use category::categorize;
pub(crate) use macros::{impl_address, impl_singleton_address, impl_singleton_entry};

/// Represents the world, lore and story of an ongoing myte campaign.
#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
pub struct Campaign {
    /// Campaign-wide direction and tone settings. See [`Directives`].
    pub directives: Directives,
    /// House rules the DM and players should uphold. See [`HouseRule`].
    pub rules: Table<HouseRule>,
    /// The authored world content. See [`Lorebook`].
    pub lore: Lorebook,
    /// Links between lore entries. See [`WorldGraph`].
    pub graph: WorldGraph,
    /// Structured metadata for lorebook entries. See [`Metadata`].
    pub meta: Metadata,
}
