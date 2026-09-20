use myte_core::{directive, rule};

use crate::persona::{TemplateRef, workers};

use super::Persona;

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
    // Allow the loremaster himself to edit directives and rules.
    .with_cmd_group(directive::commands)
    .with_cmd_group(rule::commands)
    // ... and evoke worldsmith(s) for creating or editing lore
    .with_worker(workers::worldsmith)
}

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
