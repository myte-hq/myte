//! Generic link tables used by the [`WorldGraph`](crate::campaign::graph::WorldGraph).
//!
//! [`LinkTable`] is the raw directed table. The wrapping types
//! [`Adjacency`], [`OneToMany`], [`OneToOne`] and [`Relation`]
//! enforce common relationship shapes on top of it.
//!
//! **Serde shape frozen.** Campaigns of every stable format contain these types. A change to
//! their JSON shape needs a migration step that finds each use. Make a new type instead.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::entry::{Store, Stored};
use crate::id::Id;
use crate::table::Table;

pub mod adjacency;
pub mod one_to_many;
pub mod one_to_one;
pub mod relation;

pub use {adjacency::Adjacency, one_to_many::OneToMany, one_to_one::OneToOne, relation::Relation};

// Future optimization: add a non-serialized `IndexMap<&Id<A>, Vec<&Id<Link>>>`
// as a secondary index so that `links_from` and `links_to` are O(1) lookups
// instead of linear scans. This requires custom serde to skip the index
// when serializing, and build it while deserializing.

/// A table of directed links between two entry types.
///
/// Each link row stores a source id, a destination id, and edge data.
/// The link table does not own the entries - it only stores their ids.
/// Resolve ids to entries with [`LinkTable::outgoing`] and [`LinkTable::incoming`].
///
/// Generic params:
/// - `Src`: the source key type (usually `Id<A>`)
/// - `Dst`: the destination key type (usually `Id<B>`)
/// - `Edge`: data attached to the link, such as distance or relationship type.
///   Use `()` for unweighted links.
///
/// Note: In the generated TS bindings, any `Id` key is a plain `string`.
/// Sum-type keys such as [`Holder`](crate::campaign::graph::placement::Holder) keep their own TS type.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export_to = "core/")]
pub struct LinkTable<Src: TS, Dst: TS, Edge: TS> {
    links: Table<Link<Src, Dst, Edge>>,
}

impl<A: TS, B: TS, C: TS> Default for LinkTable<A, B, C> {
    fn default() -> Self {
        Self {
            links: Default::default(),
        }
    }
}

/// A single directed link from `src` to `dst` with associated `edge` data.
/// Stored as a row inside a `LinkTable`.
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
#[ts(export_to = "core/")]
pub struct Link<Src, Dst, Edge> {
    /// Source key of this directed link.
    pub src: Src,
    /// Destination key of this directed link.
    pub dst: Dst,
    /// Data attached to this link, such as distance or relationship type.
    pub edge: Edge,
}

/// The id type used inside a `LinkTable<S, D, E>`.
pub type LinkId<S, D, E> = Id<Link<S, D, E>>;
/// A vector of link id and link entry pairs.
pub type LinkVec<S, D, E> = Vec<(LinkId<S, D, E>, Link<S, D, E>)>;

/// Query and write methods. Queries are linear scans over the flat `Table` storage.
///
/// Keys need only equality, so any key type works: plain [`Id`]s or sum types over them.
impl<S: TS + PartialEq, D: TS + PartialEq, E: TS> LinkTable<S, D, E> {
    /// Iterate all links as `(link_id, link_entry)` pairs.
    /// Use this when you need the link's own `Id` (for deletion, etc.).
    pub fn iter(&self) -> impl Iterator<Item = (&LinkId<S, D, E>, &Link<S, D, E>)> {
        self.links.iter()
    }

    /// Mutable iteration over all links.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&LinkId<S, D, E>, &mut Link<S, D, E>)> {
        self.links.iter_mut()
    }

    /// All outgoing links from `src`: yields `(destination_id, edge_data)`.
    ///
    /// Only the outgoing direction: [`Adjacency`] stores one row per connection,
    /// so it reads both directions itself.
    ///
    /// For one-to-many links (e.g. location→region), this returns
    /// at most one entry — the write layer should enforce that.
    pub fn links_from(&self, src: &S) -> impl Iterator<Item = (&D, &E)> {
        self.links
            .iter()
            .filter(move |&(_, link)| &link.src == src)
            .map(|(_, link)| (&link.dst, &link.edge))
    }

    /// All incoming links to `dst`: yields `(source_id, edge_data)`.
    ///
    /// Use this for reverse lookups, e.g. "which characters are at this location?"
    /// or "which locations are in this region?"
    pub fn links_to(&self, dst: &D) -> impl Iterator<Item = (&S, &E)> {
        self.links
            .iter()
            .filter(move |&(_, link)| &link.dst == dst)
            .map(|(_, link)| (&link.src, &link.edge))
    }

    /// Look up the edge data for a specific `src → dst` pair.
    ///
    /// Returns `None` if no such link exists.
    /// Use this for existence checks or to read edge data for a known pair.
    pub fn edge(&self, src: &S, dst: &D) -> Option<&E> {
        self.links
            .iter()
            .find_map(|(_, link)| (&link.src == src && &link.dst == dst).then_some(&link.edge))
    }

    /// Check whether a link exists for a specific `src → dst` pair.
    pub fn has_link(&self, src: &S, dst: &D) -> bool {
        self.edge(src, dst).is_some()
    }

    /// Insert a new link and return its id.
    pub fn insert(&mut self, src: S, dst: D, edge: E) -> LinkId<S, D, E> {
        self.links.insert_new(Link { src, dst, edge })
    }

    /// Remove a link by id; returns the removed entry if it existed.
    pub fn remove(&mut self, link_id: &LinkId<S, D, E>) -> Option<Link<S, D, E>> {
        self.links.remove(link_id)
    }

    /// Remove all links pointing at `dst`; returns the removed links.
    pub fn remove_links_to(&mut self, dst: &D) -> LinkVec<S, D, E> {
        let mut to_remove = Vec::new();
        for (id, link) in self.iter() {
            if &link.dst == dst {
                to_remove.push(id.clone());
            }
        }

        let mut removed = Vec::new();
        for id in to_remove {
            if let Some(entry) = self.remove(&id) {
                removed.push((id, entry));
            }
        }
        removed
    }

    /// Remove all links starting at `src`; returns the removed links.
    pub fn remove_links_from(&mut self, src: &S) -> LinkVec<S, D, E> {
        let mut to_remove = Vec::new();
        for (id, link) in self.iter() {
            if &link.src == src {
                to_remove.push(id.clone());
            }
        }

        let mut removed = Vec::new();
        for id in to_remove {
            if let Some(entry) = self.remove(&id) {
                removed.push((id, entry));
            }
        }
        removed
    }

    /// Remove all links from `src` to `dst`; returns the removed links.
    pub fn remove_links_between(&mut self, src: &S, dst: &D) -> LinkVec<S, D, E> {
        let mut to_remove = Vec::new();
        for (id, link) in self.iter() {
            if &link.src == src && &link.dst == dst {
                to_remove.push(id.clone());
            }
        }

        let mut removed = Vec::new();
        for id in to_remove {
            if let Some(entry) = self.remove(&id) {
                removed.push((id, entry));
            }
        }
        removed
    }

    /// Insert a link, first evicting all existing links that point at `dst`.
    /// Returns the id of the new link and the evicted links.
    ///
    /// This is the write layer for one-to-many shapes; see [`OneToMany`].
    pub fn insert_unique_dst(
        &mut self,
        src: S,
        dst: D,
        edge: E,
    ) -> (LinkId<S, D, E>, LinkVec<S, D, E>) {
        let removed = self.remove_links_to(&dst);
        let inserted = self.links.insert_new(Link { src, dst, edge });
        (inserted, removed)
    }

    /// Insert a link, first evicting all existing links that start at `src`.
    /// Returns the id of the new link and the evicted links.
    ///
    /// This is the write layer for one-to-one and one-to-many shapes;
    /// see [`OneToOne`] and [`OneToMany`].
    pub fn insert_unique_src(
        &mut self,
        src: S,
        dst: D,
        edge: E,
    ) -> (LinkId<S, D, E>, LinkVec<S, D, E>) {
        let removed = self.remove_links_from(&src);
        let inserted = self.links.insert_new(Link { src, dst, edge });
        (inserted, removed)
    }
}

/// Resolution layer: bridge from link ids to the entries in a [`Store`].
impl<A, B, E: TS> LinkTable<Id<A>, Id<B>, E>
where
    A: Stored<Address = Id<A>>,
    B: Stored<Address = Id<B>>,
{
    /// Resolve all outgoing links from `src` into `(destination_entry, edge_data)`.
    /// Skips links whose destination is not in `store`.
    pub fn outgoing<'a>(
        &'a self,
        store: &'a impl Store<<B as Stored>::Address, B>,
        src: &Id<A>,
    ) -> impl Iterator<Item = (&'a B, &'a E)> {
        self.links_from(src)
            .filter_map(move |(dst_id, edge)| store.get(dst_id).map(|b| (b, edge)))
    }

    /// Resolve all incoming links to `dst` into `(source_entry, edge_data)`. AKA backlinks.
    /// Skips links whose source is not in `store`.
    pub fn incoming<'a>(
        &'a self,
        store: &'a impl Store<<A as Stored>::Address, A>,
        dst: &Id<B>,
    ) -> impl Iterator<Item = (&'a A, &'a E)> {
        self.links_to(dst)
            .filter_map(move |(src_id, edge)| store.get(src_id).map(|a| (a, edge)))
    }
}
