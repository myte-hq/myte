//! One-to-one links between two entry types: [`OneToOne`].

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::graph::link::LinkTable;
use crate::id::Id;

/// One-to-one links; each A links to at most one B, and vice versa.
/// Example use: Assuming items are unique: items linked to locations (present in scene) or characters (present in inventory)
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export_to = "core/")]
#[ts(concrete(A = String, B = String))]
pub struct OneToOne<A: TS, B: TS, E: TS> {
    table: LinkTable<Id<A>, Id<B>, E>,
}

impl<A: TS, B: TS, E: TS> Default for OneToOne<A, B, E> {
    fn default() -> Self {
        Self {
            table: Default::default(),
        }
    }
}

impl<A: TS, B: TS, E: TS> OneToOne<A, B, E> {
    /// Link `a` to `b`, evicting any existing links on either side.
    pub fn set(&mut self, a: Id<A>, b: Id<B>, edge: E) {
        self.table.remove_links_to(&b);
        self.table.insert_unique_src(a, b, edge);
    }

    /// Remove any link starting at `a`.
    pub fn clear(&mut self, a: &Id<A>) {
        self.table.remove_links_from(a);
    }

    /// The `B` entry linked from `a`, with its edge data, if any.
    pub fn get(&self, a: &Id<A>) -> Option<(&Id<B>, &E)> {
        self.table.links_from(a).next()
    }

    /// The `A` entry linked to `b`, with its edge data, if any.
    pub fn get_reverse(&self, b: &Id<B>) -> Option<(&Id<A>, &E)> {
        self.table.links_to(b).next()
    }
}
