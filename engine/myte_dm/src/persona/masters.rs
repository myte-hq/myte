use crate::tools::OpTool;

use super::Persona;
use myte_core::campaign::RenameCampaign;

pub fn lore_assistant() -> Persona {
    Persona::builder()
        .name("Lore Assistant")
        .description("Assists in worldbuilding and lore creation.")
        .preamble("loremaster")
        .tools(Box::new(|| vec![Box::new(OpTool::new(RenameCampaign))]))
        .build()
}

pub fn action_assistant() -> Persona {
    Persona::builder()
        .name("Action Assistant")
        .description("Assists in deciding on a player action to use for resolving a turn.")
        .preamble("action_assistant")
        .tools(Box::new(|| vec![Box::new(OpTool::new(RenameCampaign))]))
        .build()
}

pub fn dungeon_master() -> Persona {
    Persona::builder()
        .name("Dungeon Master")
        .description(
            "Determines and commits the consequences of a player action and thus resolves the current turn.",
        )
        .preamble("dungeon_master")
        .tools(Box::new(|| vec![Box::new(OpTool::new(RenameCampaign))]))
        .build()
}
