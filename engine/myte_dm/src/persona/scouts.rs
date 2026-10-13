//! Scout personas: fast, cheap, read-only agents for scoped lookups and summaries.
//!
//! Scouts run on the scout model. Masters and workers delegate to them the same way
//! as to workers, through [`worker_tool`](crate::tools::worker_tool).
//! Scouts get no mutating commands and no workers of their own.

use myte_core::inspect::Inspect;
use myte_core::search::Search;

use crate::persona::{Persona, Role, TemplateRef};

/// Scout persona for lore lookups: searches and inspects lore to answer one scoped question.
pub fn insight() -> Persona {
    Persona::new(
        Role::Scout,
        "Insight",
        "Lore scout. Searches and reads the lorebook to answer one scoped question. Read-only.",
        TemplateRef::from("preamble/insight.md"),
    )
    .with_doc(TemplateRef::from("docs/engine.md"))
    .with_doc(TemplateRef::from("docs/scouts.md"))
    .with_doc(TemplateRef::from("docs/campaign.md"))
    .with_cmd(Inspect)
    .with_cmd(Search)
}
