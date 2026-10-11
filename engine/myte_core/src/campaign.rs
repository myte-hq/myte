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
//! ## Campaign component co-dependencies
//!
//! - [`WorldGraph`] stores references to entries in [`Lorebook`].
//! - Scene (TODO) stores references to entries in [`Lorebook`] and **needs [`WorldGraph`] to resolve the
//!   expanded scene view for context rendering** - pulling in all lore entries with links to stuff in
//!   the scene, curating a relevant subset of the full campaign state to avoid polluting agent context.

use std::borrow::Cow;
use std::fmt::Display;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::brief::Brief;
use crate::command::{Command, Invoke};
use crate::crud::Issues;
use crate::field::LineField;
use crate::graph::WorldGraph;
use crate::icons;
use crate::id::Id;
use crate::lore::Lorebook;
use crate::metadata::Metadata;
use crate::rule::HouseRule;
use crate::table::Table;

mod category;
mod macros;

pub use category::{Categorize, Category};

pub(crate) use macros::{address, categorize, entry, print, searchable, stored};

/// Represents the world, lore and story of an ongoing myte campaign.
#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
#[ts(export_to = "core/")]
pub struct Campaign {
    /// The title of this campaign.
    pub title: LineField,
    /// Campaign-wide direction and tone settings.
    pub brief: Brief,
    /// House rules the DM and players should uphold.
    pub rules: Table<HouseRule>,
    /// The authored world content.
    pub lore: Lorebook,
    /// Links between lore entries.
    pub graph: WorldGraph,
    /// Structured metadata for lorebook entries.
    pub meta: Metadata,
}

/// The capacity for `Self` to be stored in (and looked up from) the campaign.
pub trait Stored: Sized + Send + Sync + 'static {
    type Address: Display + Clone + Send + Sync + 'static;

    fn store(campaign: &Campaign) -> &impl Store<Self::Address, Self>;
    fn store_mut(campaign: &mut Campaign) -> &mut impl Store<Self::Address, Self>;

    fn find<'a>(a: &Self::Address, c: &'a Campaign) -> Option<&'a Self> {
        Self::store(c).get(a)
    }

    fn find_mut<'a>(a: &Self::Address, c: &'a mut Campaign) -> Option<&'a mut Self> {
        Self::store_mut(c).get_mut(a)
    }

    fn exists(a: &Self::Address, c: &Campaign) -> bool {
        Self::find(a, c).is_some()
    }

    fn insert_new(self, c: &mut Campaign) -> Self::Address {
        Self::store_mut(c).insert_new(self)
    }

    fn insert_at(self, a: Self::Address, c: &mut Campaign) -> Option<Self> {
        Self::store_mut(c).insert_at(a, self)
    }

    fn remove(a: &Self::Address, c: &mut Campaign) -> Option<Self> {
        Self::store_mut(c).remove(a)
    }
}

/// The capacity to store entries of `T` using addresses of `A`.
pub trait Store<A, T> {
    fn get(&self, a: &A) -> Option<&T>;
    fn get_mut(&mut self, a: &A) -> Option<&mut T>;
    fn insert_new(&mut self, t: T) -> A;
    fn insert_at(&mut self, a: A, t: T) -> Option<T>;
    fn remove(&mut self, a: &A) -> Option<T>;
}

impl<T: TS> Store<Id<T>, T> for Table<T> {
    fn get(&self, a: &Id<T>) -> Option<&T> {
        Table::get(self, a)
    }

    fn get_mut(&mut self, a: &Id<T>) -> Option<&mut T> {
        Table::get_mut(self, a)
    }

    fn insert_new(&mut self, t: T) -> Id<T> {
        Table::insert_new(self, t)
    }

    fn insert_at(&mut self, a: Id<T>, t: T) -> Option<T> {
        Table::insert_at(self, a, t)
    }

    fn remove(&mut self, a: &Id<T>) -> Option<T> {
        Table::remove(self, a)
    }
}

/// Capacity to carry an entry address of type `A`.
pub trait Address<A> {
    /// Get the entry address carried by this value.
    fn address(&self) -> &A;
}

/// Types that can produce a short display label.
/// Used for user-facing and agent-facing text, for example in
/// [`EditReport`](crate::crud::EditReport).
pub trait Label {
    /// Produce a full text label for this type.
    fn label(&self) -> Cow<'_, str>;

    /// Produce a label truncated to fit on one line.
    fn short_label(&self) -> Cow<'_, str> {
        let width = crate::field::LINE_WIDTH;
        match self.label() {
            Cow::Borrowed(s) => unicode_ellipsis::truncate_str(s, width),
            Cow::Owned(s) => match unicode_ellipsis::truncate_str(&s, width) {
                Cow::Borrowed(_) => Cow::Owned(s),
                Cow::Owned(t) => Cow::Owned(t),
            },
        }
    }
}

impl<T: Label + ?Sized> Label for &T {
    fn label(&self) -> Cow<'_, str> {
        (**self).label()
    }
}

pub const NONE: &str = "<none>";
impl<T: Label> Label for Option<T> {
    fn label(&self) -> Cow<'_, str> {
        match self {
            Some(val) => val.label(),
            None => NONE.into(),
        }
    }
}

/// Marker for entry types with only a single address.
#[derive(Clone, Copy, Debug)]
pub struct Singleton;

impl Display for Singleton {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "")
    }
}

/// Command to set the campaign title
pub struct SetCampaignTitle;

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SetCampaignTitleArgs {
    /// New title for this campaign; hard cap at 80 characters.
    title: LineField,
}

/// Errors that can occur when setting the campaign title.
#[derive(Debug, thiserror::Error)]
pub enum SetTitleError {
    /// The title failed validation. The campaign was not modified.
    #[error("{0}")]
    Validation(Issues),
}

impl Command for SetCampaignTitle {
    const CMD_NAME: &'static str = "set_campaign_title";

    fn description(&self) -> String {
        "Set the campaign title.".to_string()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        format!("{0}{1}", icons::edit(), icons::campaign()).into()
    }

    fn summary(&self, args: &Self::Args, _: &Campaign) -> String {
        format!("Set campaign title to {0}", args.title)
    }
}

impl Invoke for SetCampaignTitle {
    type Args = SetCampaignTitleArgs;
    type Output<'c> = &'static str;
    type Error = SetTitleError;

    fn invoke<'c>(
        &self,
        args: Self::Args,
        c: &'c mut Campaign,
    ) -> Result<Self::Output<'c>, Self::Error> {
        let mut issues = Issues::new();
        issues.field("title", &args.title);
        if !issues.is_empty() {
            return Err(SetTitleError::Validation(issues));
        }
        c.title = args.title;
        Ok("Campaign title updated.")
    }
}
