//! One-to-many links from one parent key to many child keys: [`OneToMany`].

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::link::LinkTable;

/// One-to-many links; works exactly as if a foreign key was stored on the child side.
///
/// Generic over the key types, not the entry types: `P` is the parent key and `C` is the child key.
/// Use plain [`Id`](crate::id::Id)s, or a sum type when a child may hang on parents of more than one kind.
///
/// Example use: Faction members, region locations, item holders
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export_to = "core/")]
pub struct OneToMany<P: TS, C: TS, E: TS> {
    table: LinkTable<C, P, E>,
}

impl<P: TS, C: TS, E: TS> Default for OneToMany<P, C, E> {
    fn default() -> Self {
        Self {
            table: Default::default(),
        }
    }
}

impl<P: TS + PartialEq, C: TS + PartialEq, E: TS> OneToMany<P, C, E> {
    /// Link `child` to `parent`, evicting any previous parent of `child`.
    /// Returns the evicted parent and its edge data, if any.
    pub fn add(&mut self, parent: P, child: C, edge: E) -> Option<(P, E)> {
        // Evicts the child's previous row;
        // upholding the invariant of each child being linked to at most one parent.
        let (_, evicted) = self.table.insert_unique_src(child, parent, edge);
        evicted
            .into_iter()
            .next()
            .map(|(_, link)| (link.dst, link.edge))
    }

    /// Unlink `child` from its parent. Returns the removed parent and its edge data, if any.
    pub fn remove(&mut self, child: &C) -> Option<(P, E)> {
        // Unlinks this child from any parent; erasing the "foreign key"
        let removed = self.table.remove_links_from(child);
        removed
            .into_iter()
            .next()
            .map(|(_, link)| (link.dst, link.edge))
    }

    /// All children linked to `parent`, with their edge data.
    pub fn children(&self, parent: &P) -> impl Iterator<Item = (&C, &E)> {
        self.table.links_to(parent)
    }

    /// The parent that `child` is linked to, if any.
    pub fn parent(&self, child: &C) -> Option<(&P, &E)> {
        // .next() is all we need since add() enforces uniqueness.
        self.table.links_from(child).next()
    }

    /// Number of children linked to any parent.
    pub fn link_count(&self) -> usize {
        self.table.iter().count()
    }

    /// Number of children linked to a parent that matches `filter`.
    pub fn link_count_where(&self, filter: impl Fn(&P) -> bool) -> usize {
        (self.table.iter())
            .filter(|(_, link)| filter(&link.dst))
            .count()
    }
}
