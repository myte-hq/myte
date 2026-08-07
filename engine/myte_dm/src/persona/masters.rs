use crate::persona::TemplateRef;
use crate::tools::OpTool;

use super::Persona;
use myte_core::campaign::RenameCampaign;

pub fn lore_assistant() -> Persona {
    Persona::new(
        "Lore Assistant",
        "Assists in worldbuilding and lore creation.",
        TemplateRef::from("preamble/lore-assistant.md"),
    )
    .with_op(RenameCampaign)
}

pub fn action_assistant() -> Persona {
    Persona::new(
        "Action Assistant",
        "Assists in deciding on a player action to use for resolving a turn.",
        TemplateRef::from("preamble/action-assistant.md"),
    )
}

pub fn dungeon_master() -> Persona {
    Persona::new(
        "Dungeon Master",
        "Determines and commits the consequences of a player action and thus resolves the current turn.",
        TemplateRef::from("preamble/dungeon-master.md"),
    )
}
