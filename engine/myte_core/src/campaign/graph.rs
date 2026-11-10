//! Links lorebook entries together in link tables.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Campaign;
use crate::campaign::graph::character_placement::{
    CharacterPlacement, PlaceCharacter, UnplaceCharacter,
};
use crate::campaign::graph::item_placement::{ItemPlacement, PlaceItem, UnplaceItem};
use crate::campaign::graph::location_links::{
    ConnectLocations, DisconnectLocations, LocationLinks,
};
use crate::campaign::graph::location_map::{
    AddLocationToRegion, LocationMap, RemoveLocationFromRegion,
};
use crate::campaign::graph::placement::{Holder, HolderKind};
use crate::campaign::lore::{LoreId, LoreKind};
use crate::command::Register;
use crate::icons;
use crate::validate::Issues;

pub mod character_placement;
pub mod item_placement;
pub mod location_links;
pub mod location_map;
pub mod placement;

/// Full set of world graph editing commands.
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(ConnectLocations);
    reg.register(DisconnectLocations);
    reg.register(AddLocationToRegion);
    reg.register(RemoveLocationFromRegion);
    reg.register(PlaceCharacter);
    reg.register(UnplaceCharacter);
    reg.register(PlaceItem);
    reg.register(UnplaceItem);
}

/// Holds all relationship data between lore entries that lives outside the
/// lore tables themselves. This is the graph layer on top of the lore nodes.
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
#[ts(export_to = "core/")]
pub struct WorldGraph {
    /// Adjacency links between locations, carrying travel distance. Uses [`Adjacency`](crate::link::Adjacency).
    pub location_links: LocationLinks,
    /// Assignment of locations to regions, carrying map marker data. Uses [`OneToMany`](crate::link::OneToMany).
    pub location_map: LocationMap,
    /// Whereabouts of characters, carrying placement data. Uses [`OneToMany`](crate::link::OneToMany).
    pub character_placement: CharacterPlacement,
    /// Holders of items, carrying placement data. Uses [`OneToMany`](crate::link::OneToMany) keyed by [`Holder`].
    pub item_placement: ItemPlacement,
}

/// Enumerates the kinds of links in the [`WorldGraph`], in the order of their subject kinds.
/// Each kind counts the links of one table, or a part of one: the item placement table
/// splits in two, by the kind of the holder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinkKind {
    LocationMap,
    LocationLinks,
    CharacterPlacement,
    ItemsAtLocations,
    ItemsWithCharacters,
}

impl LinkKind {
    /// Number of link kinds.
    pub const COUNT: usize = Self::ALL.len();

    /// All link kinds, in the order of their subject kinds.
    pub const ALL: [LinkKind; 5] = [
        LinkKind::LocationMap,
        LinkKind::LocationLinks,
        LinkKind::CharacterPlacement,
        LinkKind::ItemsAtLocations,
        LinkKind::ItemsWithCharacters,
    ];

    /// The lore kind that the links describe. Each link tells something about an entry
    /// of this kind, for example where a character is.
    pub const fn subject(self) -> LoreKind {
        match self {
            LinkKind::LocationMap => LoreKind::Location,
            LinkKind::LocationLinks => LoreKind::Location,
            LinkKind::CharacterPlacement => LoreKind::Character,
            LinkKind::ItemsAtLocations => LoreKind::Item,
            LinkKind::ItemsWithCharacters => LoreKind::Item,
        }
    }

    /// The subject icon, the relation glyph and the object icon.
    pub const fn glyphs(self) -> [&'static str; 3] {
        let (relation, object) = match self {
            LinkKind::LocationMap => (icons::member_glyph(), LoreKind::Region.icon()),
            LinkKind::LocationLinks => (icons::link_glyph(), LoreKind::Location.icon()),
            LinkKind::CharacterPlacement => (icons::placed_glyph(), LoreKind::Location.icon()),
            LinkKind::ItemsAtLocations => (icons::placed_glyph(), LoreKind::Location.icon()),
            LinkKind::ItemsWithCharacters => (icons::placed_glyph(), LoreKind::Character.icon()),
        };
        [self.subject().icon(), relation, object]
    }

    /// Name of the links of this kind, in sentence case and plural.
    pub const fn label(self) -> &'static str {
        match self {
            LinkKind::LocationMap => "Locations in regions",
            LinkKind::LocationLinks => "Location links",
            LinkKind::CharacterPlacement => "Placed characters",
            LinkKind::ItemsAtLocations => "Items at locations",
            LinkKind::ItemsWithCharacters => "Items with characters",
        }
    }

    /// Number of links of this kind.
    pub fn link_count(self, graph: &WorldGraph) -> usize {
        match self {
            LinkKind::LocationMap => graph.location_map.link_count(),
            LinkKind::LocationLinks => graph.location_links.link_count(),
            LinkKind::CharacterPlacement => graph.character_placement.link_count(),
            LinkKind::ItemsAtLocations => (graph.item_placement)
                .link_count_where(|holder| holder.kind() == HolderKind::Location),
            LinkKind::ItemsWithCharacters => (graph.item_placement)
                .link_count_where(|holder| holder.kind() == HolderKind::Character),
        }
    }
}

/// Containment hierarchy: Region > Location > Character > Item, with items also directly at locations.
///
/// Each lore kind has a strict rank, and every link points from a lower rank to a higher rank.
/// This makes cycles impossible, so walks up the hierarchy always end.
impl WorldGraph {
    /// The entry directly containing `id`, if any.
    pub fn parent(&self, id: &LoreId) -> Option<LoreId> {
        match id {
            LoreId::Region(_) => None,
            LoreId::Location(id) => self.location_map.parent(id).map(|(p, _)| p.clone().into()),
            LoreId::Character(id) => self
                .character_placement
                .parent(id)
                .map(|(p, _)| p.clone().into()),
            LoreId::Item(id) => self
                .item_placement
                .parent(id)
                .map(|(p, _)| p.clone().into()),
        }
    }

    /// All entries containing `id`, nearest first.
    pub fn ancestors(&self, id: &LoreId) -> impl Iterator<Item = LoreId> {
        std::iter::successors(self.parent(id), |id| self.parent(id))
    }

    /// The entries directly contained in `id`.
    pub fn children(&self, id: &LoreId) -> Vec<LoreId> {
        fn ids<'a, K, E: 'a>(links: impl Iterator<Item = (&'a K, &'a E)>) -> Vec<LoreId>
        where
            K: Clone + Into<LoreId> + 'a,
        {
            links.map(|(k, _)| k.clone().into()).collect()
        }

        match id {
            LoreId::Region(id) => ids(self.location_map.children(id)),
            LoreId::Location(id) => {
                let mut children = ids(self.character_placement.children(id));
                let holder = Holder::Location(id.clone());
                children.extend(ids(self.item_placement.children(&holder)));
                children
            }
            LoreId::Character(id) => {
                let holder = Holder::Character(id.clone());
                ids(self.item_placement.children(&holder))
            }
            LoreId::Item(_) => Vec::new(),
        }
    }
}

/// World graph operation errors.
#[derive(Debug, thiserror::Error)]
pub enum GraphError {
    /// A linked entry does not exist in the lorebook. The campaign was not modified.
    #[error("Missing {0}. The campaign was not modified.")]
    MissingEntry(LoreId),
    /// The args failed validation. The campaign was not modified.
    #[error("{0}")]
    Validation(Issues),
}

/// Fail with [`GraphError::MissingEntry`] unless `id` exists in the lorebook.
fn require(c: &Campaign, id: impl Into<LoreId>) -> Result<(), GraphError> {
    let id = id.into();
    match c.lore.exists(&id) {
        true => Ok(()),
        false => Err(GraphError::MissingEntry(id)),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::campaign::lore::{Character, Item, Location, Region};
    use crate::command::{Command, Invoke};
    use crate::entry::Stored;
    use crate::field::NameField;
    use crate::id::Id;

    struct World {
        c: Campaign,
        region: Id<Region>,
        tavern: Id<Location>,
        falk: Id<Character>,
        sword: Id<Item>,
    }

    fn world() -> World {
        let mut c = Campaign::default();
        let region = Region {
            name: NameField::new("Northreach".into()),
            visual: None,
            social: None,
        }
        .insert_new(&mut c);
        let tavern = Location {
            name: NameField::new("The Drowned Goat".into()),
            visual: None,
            social: None,
        }
        .insert_new(&mut c);
        let falk = Character {
            name: NameField::new("Falk".into()),
            voice: None,
            visual: None,
            personality: None,
            background: None,
        }
        .insert_new(&mut c);
        let sword = Item {
            name: NameField::new("Rusty Sword".into()),
            use_cases: Default::default(),
            visual: None,
            physical: None,
        }
        .insert_new(&mut c);
        c.graph
            .location_map
            .add(region.clone(), tavern.clone(), Default::default());
        World {
            c,
            region,
            tavern,
            falk,
            sword,
        }
    }

    fn run<C: Invoke<Error = GraphError>>(
        cmd: C,
        args: serde_json::Value,
        c: &mut Campaign,
    ) -> Result<(), GraphError> {
        let args = serde_json::from_value(args).unwrap();
        cmd.invoke(args, c).map(|_| ())
    }

    #[test]
    fn item_has_one_holder_across_kinds() {
        let mut w = world();
        let at_tavern = json!({ "kind": "location", "id": w.tavern });
        let with_falk = json!({ "kind": "character", "id": w.falk });
        run(
            PlaceItem,
            json!({ "item_id": w.sword, "holder": at_tavern }),
            &mut w.c,
        )
        .unwrap();
        run(
            PlaceItem,
            json!({ "item_id": w.sword, "holder": with_falk, "position": "on his back" }),
            &mut w.c,
        )
        .unwrap();

        let tavern = LoreId::from(w.tavern.clone());
        let falk = LoreId::from(w.falk.clone());
        assert_eq!(w.c.graph.item_placement.link_count(), 1);
        assert_eq!(w.c.graph.children(&falk), [LoreId::from(w.sword.clone())]);
        assert!(w.c.graph.children(&tavern).is_empty());
    }

    #[test]
    fn ancestors_walk_up_to_region() {
        let mut w = world();
        run(
            PlaceCharacter,
            json!({ "character_id": w.falk, "location_id": w.tavern }),
            &mut w.c,
        )
        .unwrap();
        run(
            PlaceItem,
            json!({ "item_id": w.sword, "holder": { "kind": "character", "id": w.falk } }),
            &mut w.c,
        )
        .unwrap();

        let chain: Vec<LoreId> = w.c.graph.ancestors(&w.sword.clone().into()).collect();
        assert_eq!(
            chain,
            [
                LoreId::from(w.falk.clone()),
                LoreId::from(w.tavern.clone()),
                LoreId::from(w.region.clone()),
            ]
        );
    }

    #[test]
    fn location_children_hold_characters_and_loose_items() {
        let mut w = world();
        run(
            PlaceCharacter,
            json!({ "character_id": w.falk, "location_id": w.tavern }),
            &mut w.c,
        )
        .unwrap();
        run(
            PlaceItem,
            json!({ "item_id": w.sword, "holder": { "kind": "location", "id": w.tavern } }),
            &mut w.c,
        )
        .unwrap();

        let children = w.c.graph.children(&w.tavern.clone().into());
        assert_eq!(
            children,
            [LoreId::from(w.falk.clone()), LoreId::from(w.sword.clone())]
        );
    }

    #[test]
    fn missing_holder_is_rejected() {
        let mut w = world();
        let ghost = json!({ "kind": "character", "id": "nobody" });
        let err = run(
            PlaceItem,
            json!({ "item_id": w.sword, "holder": ghost }),
            &mut w.c,
        )
        .unwrap_err();
        assert!(matches!(
            err,
            GraphError::MissingEntry(LoreId::Character(_))
        ));
        assert_eq!(w.c.graph.item_placement.link_count(), 0);
    }

    #[test]
    fn unplace_reports_cut_thread() {
        let mut w = world();
        run(
            PlaceCharacter,
            json!({ "character_id": w.falk, "location_id": w.tavern }),
            &mut w.c,
        )
        .unwrap();
        let args = serde_json::from_value(json!({ "character_id": w.falk })).unwrap();
        let out = UnplaceCharacter.invoke(args, &mut w.c).unwrap();
        assert!(out.contains(w.tavern.as_str()));
        assert!(w.c.graph.parent(&w.falk.clone().into()).is_none());
    }

    #[test]
    fn holder_schema_avoids_one_of() {
        let schema = PlaceItem.parameters();
        let text = serde_json::to_string(&schema).unwrap();
        assert!(!text.contains("oneOf"), "{text}");
        assert!(!text.contains("\"const\""), "{text}");
    }
}
