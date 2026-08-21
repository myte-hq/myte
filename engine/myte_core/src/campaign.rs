use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::icons;
use crate::lore::Lorebook;
use crate::meta::Metadata;
use crate::world::World;

/// Represents the world, lore and story of an ongoing myte campaign.
#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
pub struct Campaign {
    pub meta: Metadata,
    pub lore: Lorebook,
    pub world: World,
}

/// Super general purpose "named entity" trait for types that represent some category of entity in the campaign.
/// For generating user/agent facing display text in generic types and command-generating code.
/// Examples: `character`/`characters`, `region`/`regions` etc.
pub trait Entity {
    /// Name of the entity for labels etc.
    const ENTITY_NAME: &str;
    /// Name of the entity in plural for listings etc.
    const ENTITY_NAME_PLURAL: &str;
    const ARTICLE: &str = "a";

    /// Type used to address instances of this entity in the campaign.
    type Address: Clone + Send + Sync + 'static;

    /// Returns a reference to an entity in the campaign using its address.
    fn find<'a>(addr: &Self::Address, campaign: &'a Campaign) -> Option<&'a Self>;

    /// Returns a mutable reference to an entity in the campaign using its address.
    fn find_mut<'a>(addr: &Self::Address, campaign: &'a mut Campaign) -> Option<&'a mut Self>;

    /// Returns an emoji to display for this entity type.
    fn icon() -> &'static str {
        icons::unknown()
    }

    /// Formats a string with the name of this kind of entity.
    fn entity_name(plural: bool, title_case: bool) -> String {
        let mut s = if plural {
            Self::ENTITY_NAME_PLURAL
        } else {
            Self::ENTITY_NAME
        }
        .to_string();

        if title_case && let Some(c) = s.get_mut(0..1) {
            c.make_ascii_uppercase();
        }

        s
    }
}

/// Small helper trait for types that carry an entity address.
pub trait GetAddress {
    type Address;

    fn get_address(&self) -> &Self::Address;
}

macro_rules! impl_singleton_entity {
    ($entity:ty, $field:ident, $singular:literal, $plural:literal, $article:literal, $icon:expr) => {
        impl Entity for $entity {
            const ENTITY_NAME: &str = $singular;
            const ENTITY_NAME_PLURAL: &str = $plural;
            const ARTICLE: &str = $article;
            type Address = ();
            fn icon() -> &'static str {
                $icon
            }
            fn find<'a>(_: &Self::Address, c: &'a Campaign) -> Option<&'a Self> {
                Some(&c.$field)
            }
            fn find_mut<'a>(_: &Self::Address, c: &'a mut Campaign) -> Option<&'a mut Self> {
                Some(&mut c.$field)
            }
        }
    };
}
pub(crate) use impl_singleton_entity;

macro_rules! impl_address {
    ($target:ty, $type:ty, $field:ident) => {
        impl GetAddress for $target {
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
        impl GetAddress for $target {
            type Address = ();
            fn get_address(&self) -> &Self::Address {
                &()
            }
        }
    };
}
pub(crate) use impl_singleton_address;
