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

use std::fmt::Display;
use std::marker::PhantomData;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::directive::Directives;
use crate::graph::WorldGraph;
use crate::icons;
use crate::id::Id;
use crate::lore::Lorebook;
use crate::meta::MetaTable;
use crate::rule::HouseRule;
use crate::table::Table;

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
    /// Structured metadata for lorebook entries. See [`MetaTable`].
    pub meta: MetaTable,
}

/// General purpose "campaign entry" trait for types that represent some category of entry in the campaign.
/// For generating user/agent facing display text in generic types and command-generating code.
/// Examples: `character`/`characters`, `region`/`regions` etc.
pub trait Entry:
    Sized + Send + Sync + Serialize + for<'de> Deserialize<'de> + TS + 'static
{
    /// Singular form of the entry kind name.
    const SINGULAR: &str;
    /// Plural form of the entry kind name.
    const PLURAL: &str;
    /// Leading article for the entry kind name. "a" / "an".
    const ARTICLE: &str = "a";

    /// Type used to address instances of this entry in the campaign.
    type Address: Display + Clone + Send + Sync + 'static;

    /// Returns a reference to an entry in the campaign using its address.
    fn find<'a>(addr: &Self::Address, campaign: &'a Campaign) -> Option<&'a Self>;

    /// Returns a mutable reference to an entry in the campaign using its address.
    fn find_mut<'a>(addr: &Self::Address, campaign: &'a mut Campaign) -> Option<&'a mut Self>;

    /// Returns an emoji to display for this entry kind.
    fn icon() -> &'static str {
        icons::unknown()
    }

    /// Format a string with the name of this kind of entry.
    /// Returns `Kind` that implements `Display` and can be converted to different casings and form for alternate `Display` impl's.
    ///
    /// ```
    /// use crate::myte_core::lore::character::Character;
    /// use crate::myte_core::campaign::Entry;
    /// let k = Character::kind().title_case().plural().to_string();
    /// assert_eq!(k, "Characters");
    /// ```
    fn kind() -> Kind<Self, Lowercase, Singular> {
        Kind::new()
    }
}

/// Types that can produce a short display label.
/// Used for user-facing and agent-facing text, for example in
/// [`EditReport`](crate::crud::edit::EditReport).
pub trait Label {
    /// Produce a text label for this type.
    fn label(&self) -> String;
}

/// Zero size helper for picking casing and form of a kind name.
pub struct Kind<T, U, V> {
    entry: PhantomData<T>,
    casing: PhantomData<U>,
    form: PhantomData<V>,
}

impl<T, U, V> Kind<T, U, V> {
    /// Create a new kind name formatter; starts as lowercase and singular.
    pub fn new() -> Self {
        Self {
            entry: PhantomData,
            casing: PhantomData,
            form: PhantomData,
        }
    }
}

impl<T, U, V> Default for Kind<T, U, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T, U> Kind<T, Lowercase, U> {
    /// Switch to title case: `character` becomes `Character`.
    pub fn title_case(self) -> Kind<T, TitleCase, U> {
        let Self {
            entry,
            casing: _,
            form,
        } = self;

        Kind {
            entry,
            casing: PhantomData,
            form,
        }
    }
}

impl<T, U> Kind<T, U, Singular> {
    /// Switch to plural form: `character` becomes `characters`.
    pub fn plural(self) -> Kind<T, U, Plural> {
        let Self {
            entry,
            casing,
            form: _,
        } = self;

        Kind {
            entry,
            casing,
            form: PhantomData,
        }
    }
}

trait Casing {
    const TITLE: bool;
}
trait Number {
    const PLURAL: bool;
}

impl Casing for Lowercase {
    const TITLE: bool = false;
}
impl Casing for TitleCase {
    const TITLE: bool = true;
}
impl Number for Singular {
    const PLURAL: bool = false;
}
impl Number for Plural {
    const PLURAL: bool = true;
}

impl<T: Entry, C: Casing, N: Number> Display for Kind<T, C, N> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let base = if N::PLURAL { T::PLURAL } else { T::SINGULAR };
        if C::TITLE {
            let mut s = base.to_string();
            if let Some(c) = s.get_mut(0..1) {
                c.make_ascii_uppercase();
            }
            write!(f, "{s}")
        } else {
            write!(f, "{base}")
        }
    }
}

/// Casing marker for [`Kind`]: renders the entry kind name in lowercase.
pub struct Lowercase;
/// Casing marker for [`Kind`]: renders the entry kind name in title case.
pub struct TitleCase;
/// Number marker for [`Kind`]: renders the entry kind name in singular form.
pub struct Singular;
/// Number marker for [`Kind`]: renders the entry kind name in plural form.
pub struct Plural;

/// Marker for entry types with only a single address.
#[derive(Clone, Copy, Debug)]
pub struct Singleton;

impl Display for Singleton {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "")
    }
}

/// Trait for address types that can be "minted" (generated as fresh unique value)
pub trait Mint {
    /// Mint a fresh, unique address value.
    fn mint() -> Self;
}

impl<T> Mint for Id<T> {
    fn mint() -> Self {
        Id::mint()
    }
}

/// Small helper trait for types that carry an entry address.
pub trait GetAddress {
    /// The kind of [`Entry::Address`] this value carries.
    type Address: Display + Clone + Send + Sync + 'static;

    /// Get the campaign address carried by this value.
    fn get_address(&self) -> &Self::Address;
}

macro_rules! impl_singleton_entry {
    ($entry:ty, $field:ident, $singular:literal, $plural:literal, $article:literal, $icon:expr) => {
        impl crate::campaign::Entry for $entry {
            const SINGULAR: &str = $singular;
            const PLURAL: &str = $plural;
            const ARTICLE: &str = $article;
            type Address = crate::campaign::Singleton;

            fn icon() -> &'static str {
                $icon
            }
            fn find<'a>(_: &Self::Address, c: &'a crate::campaign::Campaign) -> Option<&'a Self> {
                Some(&c.$field)
            }
            fn find_mut<'a>(
                _: &Self::Address,
                c: &'a mut crate::campaign::Campaign,
            ) -> Option<&'a mut Self> {
                Some(&mut c.$field)
            }
        }
    };
}
pub(crate) use impl_singleton_entry;

macro_rules! impl_address {
    ($target:ty, $type:ty, $field:ident) => {
        impl crate::campaign::GetAddress for $target {
            type Address = $type;
            fn get_address(&self) -> &Self::Address {
                &self.$field
            }
        }
    };
}
pub(crate) use impl_address;

macro_rules! impl_singleton_address {
    ($target:ty) => {
        impl crate::campaign::GetAddress for $target {
            type Address = crate::campaign::Singleton;
            fn get_address(&self) -> &Self::Address {
                &crate::campaign::Singleton
            }
        }
    };
}
pub(crate) use impl_singleton_address;
