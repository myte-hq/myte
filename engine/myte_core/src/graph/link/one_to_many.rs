//! One-to-many links from one `A` to many `B`s: [`OneToMany`].
//!
//! Example within the engine: [`RegionMapTable`](crate::graph::RegionMapTable).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::graph::link::LinkTable;
use crate::id::Id;

/// One-to-many links; works exactly as if a foreign key was stored on the `B` side.
/// Example use: Faction members, region locations
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(concrete(A = String, B = String))]
pub struct OneToMany<A: TS, B: TS, E: TS> {
    table: LinkTable<Id<B>, Id<A>, E>,
}

impl<A: TS, B: TS, E: TS> Default for OneToMany<A, B, E> {
    fn default() -> Self {
        Self {
            table: Default::default(),
        }
    }
}

impl<A: TS, B: TS, E: TS> OneToMany<A, B, E> {
    /// Link `many` to `one`, evicting any previous parent of `many`.
    pub fn add(&mut self, one: Id<A>, many: Id<B>, edge: E) {
        // This will evict the B's previous row;
        // upholding the invariant of each B being linked to at most one A.
        self.table.insert_unique_src(many, one, edge);
    }

    /// Unlink `many` from its parent, if it has one.
    pub fn remove(&mut self, many: &Id<B>) {
        // Unlinks this B from any A; erasing the "foreign key"
        self.table.remove_links_from(many);
    }

    /// All `B` entries linked to `one`, with their edge data.
    pub fn children(&self, one: &Id<A>) -> impl Iterator<Item = (&Id<B>, &E)> {
        self.table.links_to(one)
    }

    /// The `A` entry that `many` is linked to, if any.
    pub fn parent(&self, many: &Id<B>) -> Option<(&Id<A>, &E)> {
        // .next() is all we need since add() enforces uniqueness.
        self.table.links_from(many).next()
    }

    /// Number of `B` entries linked to any `A`.
    pub fn link_count(&self) -> usize {
        self.table.iter().count()
    }
}
