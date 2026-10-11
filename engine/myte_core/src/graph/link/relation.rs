//! Directed many-to-many relations between two entry types: [`Relation`].

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::graph::link::LinkTable;
use crate::id::Id;

/// Directed many-to-many, supporting two independent edges between the same ID pair.
/// Example use: "Subjective" character relationships (like Tomodachi Life)
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export_to = "core/")]
#[ts(concrete(A = String, B = String))]
pub struct Relation<A: TS, B: TS, E: TS> {
    table: LinkTable<Id<A>, Id<B>, E>,
}

impl<A: TS, B: TS, E: TS> Default for Relation<A, B, E> {
    fn default() -> Self {
        Self {
            table: Default::default(),
        }
    }
}

impl<A: TS, B: TS, E: TS> Relation<A, B, E> {
    /// Point `a` at `b`, replacing any existing edge in that direction.
    /// The reverse direction is untouched.
    pub fn link(&mut self, a: Id<A>, b: Id<B>, edge: E) {
        self.table.remove_links_between(&a, &b);
        self.table.insert(a, b, edge);
    }

    /// Remove the directed edge from `a` to `b`, if it exists.
    pub fn unlink(&mut self, a: &Id<A>, b: &Id<B>) {
        self.table.remove_links_between(a, b);
    }

    /// All `B`'s that `A` points to
    pub fn outgoing(&self, a: &Id<A>) -> impl Iterator<Item = (&Id<B>, &E)> {
        self.table.links_from(a)
    }

    /// All `A`'s that point to `B`
    pub fn incoming(&self, b: &Id<B>) -> impl Iterator<Item = (&Id<A>, &E)> {
        self.table.links_to(b)
    }
}
