//! Worker personas: specialist agents that master personas delegate tasks to.
//!
//! Workers are exposed to masters as tools through [`worker_tool`](crate::tools::worker_tool).
//!
//! Planned workers:
//! - Bookkeeper: edits entry metadata and metadata schemas.
//! - Director: scene direction.
//! - Judge: judges the legality of player actions.
//! - Porter: moves entities between locations.
//! - Storywriter: chapter, scene and combat log tasks.

use myte_core::inspect::Inspect;
use myte_core::metadata::SetMetaField;
use myte_core::search::Search;
use myte_core::{graph, lore};

use crate::persona::{Persona, Role, TemplateRef, scouts};

/// Worker persona for worldbuilding: creates and edits lore entries
/// and links them together in the [`WorldGraph`](myte_core::graph::WorldGraph).
pub fn worldsmith() -> Persona {
    Persona::new(
        Role::Worker,
        "Worldsmith",
        "Worldbuilding expert. Forges lore entries and links them together",
        TemplateRef::from("preamble/worldsmith.md"),
    )
    .with_doc(TemplateRef::from("docs/engine.md"))
    .with_doc(TemplateRef::from("docs/workers.md"))
    .with_doc(TemplateRef::from("docs/rules.md"))
    .with_doc(TemplateRef::from("docs/campaign.md"))
    .with_cmd(Inspect)
    .with_cmd(Search)
    .with_cmd(SetMetaField)
    .with_cmd_group(lore::commands)
    .with_cmd_group(graph::commands)
    .with_worker(scouts::insight)
}
