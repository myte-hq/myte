//! Generic link tables used by the [`WorldGraph`](crate::graph::WorldGraph).
//!
//! [`LinkTable`] is the raw directed table. The wrapping types
//! [`Adjacency`], [`OneToMany`], [`OneToOne`] and [`Relation`]
//! enforce common relationship shapes on top of it.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::id::Id;
use crate::lore::{LoreEntry, Lorebook};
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
/// Resolve ids to entries through a `Lorebook` reference using `neighbors`.
///
/// Generic params:
/// - `Src`: the source key type (usually `Id<A>`)
/// - `Dst`: the destination key type (usually `Id<B>`)
/// - `Edge`: data attached to the link, such as distance or relationship type.
///   Use `()` for unweighted links.
///
/// Note: In the generated TS bindings, `Src` and `Dst` are fixed as strings, since
/// the `Id` type is always represented as a plain string outside of Rust.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(concrete(Src = String, Dst = String))]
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
#[ts(concrete(Src = String, Dst = String))]
pub struct Link<Src, Dst, Edge> {
    /// Source key of this directed link.
    pub src: Src,
    /// Destination key of this directed link.
    pub dst: Dst,
    /// Data attached to this link, such as distance or relationship type.
    pub edge: Edge,
}

/// The id type used inside a `LinkTable<Id<A>, Id<B>, E>`.
pub type LinkId<A, B, E> = Id<Link<Id<A>, Id<B>, E>>;
/// The entry type stored inside a `LinkTable<Id<A>, Id<B>, E>`.
pub type LinkEntry<A, B, E> = Link<Id<A>, Id<B>, E>;
/// A vector of LinkId-LinkEntry pairs.
pub type LinkVec<A, B, E> = Vec<(LinkId<A, B, E>, LinkEntry<A, B, E>)>;

/// The id type used inside a symmetric `LinkTable<Id<A>, Id<A>, E>`.
pub type SymLinkId<A, E> = Id<Link<Id<A>, Id<A>, E>>;
/// The entry type stored inside a symmetric `LinkTable<Id<A>, Id<A>, E>`.
pub type SymLinkEntry<A, E> = Link<Id<A>, Id<A>, E>;
/// A vector of SymLinkId-SymLinkEntry pairs.
pub type SymLinkVec<A, E> = Vec<(SymLinkId<A, E>, SymLinkEntry<A, E>)>;

/// Query methods for `LinkTable` keyed by `Id<A>` and `Id<B>`.
///
/// These are linear scans over the flat `Table` storage.
/// All three methods borrow only `&self`, so you can call them
/// without moving or cloning the table.
impl<A, B, E: TS> LinkTable<Id<A>, Id<B>, E> {
    /// Iterate all links as `(link_id, link_entry)` pairs.
    /// Use this when you need the link's own `Id` (for deletion, etc.).
    pub fn iter(&self) -> impl Iterator<Item = (&LinkId<A, B, E>, &LinkEntry<A, B, E>)> {
        self.links.iter()
    }

    /// Mutable iteration over all links.
    pub fn iter_mut(
        &mut self,
    ) -> impl Iterator<Item = (&LinkId<A, B, E>, &mut LinkEntry<A, B, E>)> {
        self.links.iter_mut()
    }

    /// All outgoing links from `src`: yields `(destination_id, edge_data)`.
    ///
    /// For symmetric links (e.g. location adjacency), insert both directions
    /// on creation so this method returns all neighbors.
    /// For directed links, this returns only the outgoing direction.
    ///
    /// For one-to-many links (e.g. location→region), this returns
    /// at most one entry — the write layer should enforce that.
    pub fn links_from(&self, src: &Id<A>) -> impl Iterator<Item = (&Id<B>, &E)> {
        self.links
            .iter()
            .filter(move |&(_, link)| &link.src == src)
            .map(|(_, link)| (&link.dst, &link.edge))
    }

    /// All incoming links to `dst`: yields `(source_id, edge_data)`.
    ///
    /// Use this for reverse lookups, e.g. "which characters are at this location?"
    /// or "which locations are in this region?"
    pub fn links_to(&self, dst: &Id<B>) -> impl Iterator<Item = (&Id<A>, &E)> {
        self.links
            .iter()
            .filter(move |&(_, link)| &link.dst == dst)
            .map(|(_, link)| (&link.src, &link.edge))
    }

    /// Look up the edge data for a specific `src → dst` pair.
    ///
    /// Returns `None` if no such link exists.
    /// Use this for existence checks or to read edge data for a known pair.
    pub fn edge(&self, src: &Id<A>, dst: &Id<B>) -> Option<&E> {
        self.links
            .iter()
            .find_map(|(_, link)| (&link.src == src && &link.dst == dst).then_some(&link.edge))
    }

    /// Check whether a link exists for a specific `src → dst` pair.
    pub fn has_link(&self, src: &Id<A>, dst: &Id<B>) -> bool {
        self.edge(src, dst).is_some()
    }

    /// Insert a new link and return its id.
    pub fn insert(&mut self, src: Id<A>, dst: Id<B>, edge: E) -> LinkId<A, B, E> {
        self.links.insert(Link { src, dst, edge })
    }

    /// Remove a link by id; returns the removed entry if it existed.
    pub fn remove(&mut self, link_id: &LinkId<A, B, E>) -> Option<LinkEntry<A, B, E>> {
        self.links.remove(link_id)
    }

    /// Remove all links pointing at `dst`; returns the removed links.
    pub fn remove_links_to(&mut self, dst: &Id<B>) -> LinkVec<A, B, E> {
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
    pub fn remove_links_from(&mut self, src: &Id<A>) -> LinkVec<A, B, E> {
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
    pub fn remove_links_between(&mut self, src: &Id<A>, dst: &Id<B>) -> LinkVec<A, B, E> {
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
        src: Id<A>,
        dst: Id<B>,
        edge: E,
    ) -> (LinkId<A, B, E>, LinkVec<A, B, E>) {
        let removed = self.remove_links_to(&dst);
        let inserted = self.links.insert(Link { src, dst, edge });
        (inserted, removed)
    }

    /// Insert a link, first evicting all existing links that start at `src`.
    /// Returns the id of the new link and the evicted links.
    ///
    /// This is the write layer for one-to-one and one-to-many shapes;
    /// see [`OneToOne`] and [`OneToMany`].
    pub fn insert_unique_src(
        &mut self,
        src: Id<A>,
        dst: Id<B>,
        edge: E,
    ) -> (LinkId<A, B, E>, LinkVec<A, B, E>) {
        let removed = self.remove_links_from(&src);
        let inserted = self.links.insert(Link { src, dst, edge });
        (inserted, removed)
    }
}

// Symmetric link management unlocks when both key types in the link table match.
impl<A, E: TS + Clone> LinkTable<Id<A>, Id<A>, E> {
    /// Establish a symmetric connection between two entries.
    /// This creates two links, one each way, and clones `E` once into the first link.
    pub fn connect(&mut self, a: Id<A>, b: Id<A>, edge: E) -> (SymLinkId<A, E>, SymLinkId<A, E>) {
        self.remove_links_between(&a, &b);
        self.remove_links_between(&b, &a);
        (
            self.links.insert(Link {
                src: a.clone(),
                dst: b.clone(),
                edge: edge.clone(),
            }),
            self.links.insert(Link {
                src: b,
                dst: a,
                edge,
            }),
        )
    }

    /// Break a symmetric connection, removing both directions.
    /// Returns all removed links.
    pub fn disconnect(&mut self, a: &Id<A>, b: &Id<A>) -> SymLinkVec<A, E> {
        let mut removed = self.remove_links_between(a, b);
        removed.extend(self.remove_links_between(b, a));
        removed
    }
}

/// Resolution layer: bridge from link ids to lore entries.
///
/// These methods require both endpoint types to implement `LoreEntry`,
/// which gives access to the backing table through `LoreEntry::table`.
impl<A: LoreEntry, B: LoreEntry, E: TS> LinkTable<Id<A>, Id<B>, E> {
    /// Resolve all outgoing links from `src` into `(destination_entry, edge_data)`.
    ///
    /// Looks up each destination id in the lorebook through `B::table`.
    /// Skips links whose destination has been removed from the lorebook.
    ///
    /// Example: get all adjacent locations with their distance data:
    /// ```ignore
    /// for (neighbor, edge) in world.location_links.outgoing(&lore, &loc_id) {
    ///     println!("{} is {} away", neighbor.name(), edge.distance);
    /// }
    /// ```
    pub fn outgoing<'a>(
        &'a self,
        lorebook: &'a Lorebook,
        src: &Id<A>,
    ) -> impl Iterator<Item = (&'a B, &'a E)> {
        let table = B::table(lorebook);
        self.links_from(src)
            .filter_map(move |(dst_id, edge)| table.get(dst_id).map(|b| (b, edge)))
    }

    /// Resolve all incoming links to `dst` from `(source_entry, edge_data)`.
    /// AKA backlinks.
    ///
    /// Looks up each source id in the lorebook through `B::table`.
    /// Skips links whose source has been removed from the lorebook.
    pub fn incoming<'a>(
        &'a self,
        lorebook: &'a Lorebook,
        dst: &Id<B>,
    ) -> impl Iterator<Item = (&'a A, &'a E)> {
        let table = A::table(lorebook);
        self.links_to(dst)
            .filter_map(move |(src_id, edge)| table.get(src_id).map(|a| (a, edge)))
    }
}
