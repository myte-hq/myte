use std::fmt::Display;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::campaign::Campaign;
use crate::campaign::kind::{KindName, Lowercase, Singular};
use crate::icons;
use crate::id::Id;

/// General purpose "campaign entry" trait for types that represent some kind of entry in the campaign.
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

    fn exists(addr: &Self::Address, campaign: &'_ Campaign) -> bool {
        Self::find(addr, campaign).is_some()
    }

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
    fn kind_name() -> KindName<Self, Lowercase, Singular> {
        KindName::new()
    }
}

/// Types that can produce a short display label.
/// Used for user-facing and agent-facing text, for example in
/// [`EditReport`](crate::crud::edit::EditReport).
pub trait Label {
    /// Produce a text label for this type.
    fn label(&self) -> String;
}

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
pub trait Addressable {
    /// The kind of [`Entry::Address`] this value carries.
    type Address: Display + Clone + Send + Sync + 'static;

    /// Get the campaign address carried by this value.
    fn get_address(&self) -> &Self::Address;
}
