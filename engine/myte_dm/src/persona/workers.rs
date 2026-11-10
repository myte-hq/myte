//! Worker personas: specialist agents that master personas delegate tasks to.
//!
//! Workers are exposed to masters as tools through [`worker_tool`](crate::tools::worker_tool).
//!
//! Planned workers:
//! - Judge: judges the legality of player actions.

use myte_core::campaign::scene::{combat, moves};
use myte_core::campaign::{clock, graph, lore, metadata, party, scene, story};

use crate::persona::{Persona, Role, TemplateRef, scouts};

/// Worker persona for worldbuilding: creates and edits lore entries.
pub fn worldsmith() -> Persona {
    Persona::new(
        Role::Worker,
        "Worldsmith",
        "Worldbuilding expert. Forges lore entries.",
        TemplateRef::from("preamble/worldsmith.md"),
    )
    .with_doc(TemplateRef::from("docs/engine.md"))
    .with_doc(TemplateRef::from("docs/workers.md"))
    .with_doc(TemplateRef::from("docs/rules.md"))
    .with_doc(TemplateRef::from("docs/campaign.md"))
    .with_lookups()
    .with_cmd_group(lore::commands)
    .with_worker(scouts::insight)
}

/// Worker persona for linkage: links lore entries together
/// in the [`WorldGraph`](myte_core::campaign::graph::WorldGraph).
pub fn weaver() -> Persona {
    Persona::new(
        Role::Worker,
        "Weaver",
        "World graph expert. Links lore entries together, but creates no lore.",
        TemplateRef::from("preamble/weaver.md"),
    )
    .with_doc(TemplateRef::from("docs/engine.md"))
    .with_doc(TemplateRef::from("docs/workers.md"))
    .with_doc(TemplateRef::from("docs/rules.md"))
    .with_doc(TemplateRef::from("docs/campaign.md"))
    .with_lookups()
    .with_cmd_group(graph::commands)
    .with_worker(scouts::insight)
}

/// Worker persona for metadata: edits the per-kind metadata schemas
/// and sets metadata fields on lore entries.
pub fn bookkeeper() -> Persona {
    Persona::new(
        Role::Worker,
        "Bookkeeper",
        "Metadata clerk. Edits metadata schemas and sets metadata fields on lore entries.",
        TemplateRef::from("preamble/bookkeeper.md"),
    )
    .with_doc(TemplateRef::from("docs/engine.md"))
    .with_doc(TemplateRef::from("docs/workers.md"))
    .with_doc(TemplateRef::from("docs/rules.md"))
    .with_doc(TemplateRef::from("docs/campaign.md"))
    .with_lookups()
    .with_cmd_group(metadata::commands)
    .with_worker(scouts::insight)
}

/// Worker persona for scene direction: the party, the scene, the log, party moves and combat.
/// Play mode has no `clear_scene`: the Director can only replace the scene.
pub fn director() -> Persona {
    Persona::new(
        Role::Worker,
        "Director",
        "Scene director. Opens scenes and chapters, moves and splits the party, logs NPC and world events, runs combat sides.",
        TemplateRef::from("preamble/director.md"),
    )
    .with_doc(TemplateRef::from("docs/engine.md"))
    .with_doc(TemplateRef::from("docs/workers.md"))
    .with_doc(TemplateRef::from("docs/rules.md"))
    .with_doc(TemplateRef::from("docs/scene-dm.md"))
    .with_lookups()
    .with_cmd_group(party::commands)
    .with_cmd_group(scene::commands)
    .with_cmd_group(story::commands)
    .with_cmd_group(moves::commands)
    .with_cmd_group(combat::commands)
    .with_cmd(clock::AdvanceClock)
    .with_worker(scouts::insight)
}
