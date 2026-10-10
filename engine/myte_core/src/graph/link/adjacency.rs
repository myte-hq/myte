//! Symmetric links between entries of the same type: [`Adjacency`].
//!
//! Example within the engine: [`LocationLinkTable`](crate::graph::LocationLinkTable).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::graph::link::LinkTable;
use crate::id::Id;

/// Symmetric many-to-many connections between entries of the same type.
/// All connections are bidirectional; all lookups check both directions.
/// Example use: Connected locations
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(concrete(A = String))]
pub struct Adjacency<A: TS, E: TS> {
    table: LinkTable<Id<A>, Id<A>, E>,
}

impl<A: TS, E: TS> Default for Adjacency<A, E> {
    fn default() -> Self {
        Self {
            table: Default::default(),
        }
    }
}

impl<A: TS, E: TS + Clone> Adjacency<A, E> {
    /// Connect two entries in both directions, replacing any existing link between them.
    pub fn connect(&mut self, a: Id<A>, b: Id<A>, edge: E) {
        self.table.remove_links_between(&a, &b);
        self.table.remove_links_between(&b, &a);
        self.table.insert(a, b, edge);
    }

    /// Break the connection between two entries, in both directions.
    pub fn disconnect(&mut self, a: &Id<A>, b: &Id<A>) {
        self.table.remove_links_between(a, b);
        self.table.remove_links_between(b, a);
    }

    /// All entries connected to `id`, with their edge data.
    pub fn neighbors(&self, id: &Id<A>) -> impl Iterator<Item = (&Id<A>, &E)> {
        self.table.links_from(id).chain(self.table.links_to(id))
    }

    /// The edge data of the link between `a` and `b`, if they are connected.
    pub fn edge(&self, a: &Id<A>, b: &Id<A>) -> Option<&E> {
        self.table.edge(a, b).or_else(|| self.table.edge(b, a))
    }

    /// True if an edge between `a` and `b` exists.
    pub fn edge_exists(&self, a: &Id<A>, b: &Id<A>) -> bool {
        self.edge(a, b).is_some()
    }

    /// Number of connections. Each connection counts once, not once per direction.
    pub fn link_count(&self) -> usize {
        self.table.iter().count()
    }
}
