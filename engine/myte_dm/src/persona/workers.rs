//! Worker personas: specialist agents that master personas delegate tasks to.
//!
//! Workers are exposed to masters as tools through [`WorkerTool`](crate::tools::WorkerTool).

use myte_core::inspect::Inspect;
use myte_core::metadata::SetMetaField;
use myte_core::search::Search;
use myte_core::{graph, lore, metadata};

use crate::persona::{Persona, Role, TemplateRef};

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
}

/// Worker persona for modifying entry metadata or metadata layout schemas. Planned; not implemented yet.
pub fn bookkeeper() -> Persona {
    todo!()
}

/// Worker persona for scene direction. Planned; not implemented yet.
pub fn director() -> Persona {
    todo!()
}

/// Worker persona for judging the legality of player actions. Planned; not implemented yet.
pub fn judge() -> Persona {
    todo!()
}

/// Worker persona for moving entities between locations. Planned; not implemented yet.
pub fn porter() -> Persona {
    todo!()
}

/// Worker persona for chapter, scene and combat log tasks. Planned; not implemented yet.
pub fn storywriter() -> Persona {
    todo!()
}

/// Experimental worker persona: digs through lore and returns a deeper insight.
/// Idea: usable as a tool by other workers when a deeper look is needed.
pub fn insight() -> Persona {
    Persona::new(
        Role::Worker,
        "Insight",
        "Deep dive into lore and come up with an insight from beyond.",
        TemplateRef::from("preamble/worldsmith.md"),
    )
    .with_doc(TemplateRef::from("docs/engine.md"))
    .with_doc(TemplateRef::from("docs/rules.md"))
    .with_doc(TemplateRef::from("docs/campaign.md"))
}
