//! Master personas: orchestrator agents that talk to the player and delegate
//! work to [`workers`].
//!
//! The active master is selected by [`PromptMode`](crate::prompt::PromptMode).

use myte_core::{directive, meta, rule};

use crate::persona::{TemplateRef, workers};

use super::Persona;

/// Master persona for Edit mode: worldbuilding assistant.
/// Can edit campaign [`Directives`](myte_core::directive::Directives) and
/// [`HouseRule`](myte_core::rule::HouseRule)s itself, and delegates lore edits
/// to the [`worldsmith`](crate::persona::workers::worldsmith) worker.
pub fn lore_assistant() -> Persona {
    Persona::new(
        "Lore Assistant",
        "Assists in worldbuilding and lore creation.",
        TemplateRef::from("preamble/lore-assistant.md"),
    )
    .with_doc(TemplateRef::from("docs/engine.md"))
    .with_doc(TemplateRef::from("docs/campaign.md"))
    .with_doc(TemplateRef::from("docs/masters.md"))
    .with_doc(TemplateRef::from("docs/visible.md"))
    // Allow the loremaster himself to edit directives, rules and metadata.
    .with_cmd_group(directive::commands)
    .with_cmd_group(rule::commands)
    .with_cmd_group(meta::commands)
    // ... and evoke worldsmith(s) for creating or editing lore
    .with_worker(workers::worldsmith)
}

/// Master persona for Play mode discussion: helps the player pick a legal
/// action for the current turn.
pub fn action_assistant() -> Persona {
    Persona::new(
        "Action Assistant",
        "Assists in deciding on a player action to use for resolving a turn.",
        TemplateRef::from("preamble/action-assistant.md"),
    )
    .with_doc(TemplateRef::from("docs/engine.md"))
    .with_doc(TemplateRef::from("docs/campaign.md"))
    .with_doc(TemplateRef::from("docs/masters.md"))
}

/// Master persona for turn resolution: determines and commits the
/// consequences of a chosen player action.
pub fn dungeon_master() -> Persona {
    Persona::new(
        "Dungeon Master",
        "Determines and commits the consequences of a player action and thus resolves the current turn.",
        TemplateRef::from("preamble/dungeon-master.md"),
    )
    .with_doc(TemplateRef::from("docs/engine.md"))
    .with_doc(TemplateRef::from("docs/campaign.md"))
    .with_doc(TemplateRef::from("docs/masters.md"))
}
