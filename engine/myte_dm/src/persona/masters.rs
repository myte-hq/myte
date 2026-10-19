//! Master personas: orchestrator agents that talk to the player and delegate
//! work to [`workers`].
//!
//! The game mode and the [`Awaiting`](crate::session::Awaiting) select the active master.
//! See [`master_persona`](crate::session::master_persona).

use myte_core::campaign::{brief, clock, rule};
use myte_core::inspect::Inspect;
use myte_core::search::Search;

use crate::persona::{Role, TemplateRef, scouts, workers};
use crate::tools::{CheckpointTool, ChoicesTool, KnifeTool};

use super::Persona;

/// Master persona for Edit mode's worldbuilding assistant.
/// Can edit the campaign [`Brief`](myte_core::campaign::brief::Brief) and
/// [`HouseRule`](myte_core::campaign::rule::HouseRule)s and sets the [`Clock`](myte_core::campaign::clock::Clock) itself. Delegates lore edits
/// to the [`worldsmith`](crate::persona::workers::worldsmith) worker, link edits
/// to the [`weaver`](crate::persona::workers::weaver) worker and metadata edits
/// to the [`bookkeeper`](crate::persona::workers::bookkeeper) worker.
pub fn lore_master() -> Persona {
    Persona::new(
        Role::Master,
        "Lore Master",
        "Assists in worldbuilding and lore creation.",
        TemplateRef::from("preamble/lore-master.md"),
    )
    // Often-changing templates go last, to improve caching.
    .with_doc(TemplateRef::from("docs/engine.md"))
    .with_doc(TemplateRef::from("docs/masters.md"))
    .with_doc(TemplateRef::from("docs/delegation.md"))
    .with_doc(TemplateRef::from("docs/rules.md"))
    .with_doc(TemplateRef::from("docs/session.md"))
    .with_doc(TemplateRef::from("docs/campaign.md"))
    .with_cmd(Inspect)
    .with_cmd(Search)
    .with_cmd_group(brief::commands)
    .with_cmd_group(clock::commands)
    .with_cmd_group(rule::commands)
    .with_worker(workers::worldsmith)
    .with_worker(workers::weaver)
    .with_worker(workers::bookkeeper)
    .with_worker(scouts::insight)
    .with_session_tool(CheckpointTool::new)
    .with_session_tool(ChoicesTool::new)
}

/// Master persona for Play mode discussion: helps the player pick a legal
/// action for the current turn.
pub fn action_master() -> Persona {
    Persona::new(
        Role::Master,
        "Action Master",
        "Assists in deciding on a player action to use for resolving a turn.",
        TemplateRef::from("preamble/action-master.md"),
    )
    .with_doc(TemplateRef::from("docs/engine.md"))
    .with_doc(TemplateRef::from("docs/masters.md"))
    .with_doc(TemplateRef::from("docs/rules.md"))
    .with_doc(TemplateRef::from("docs/session.md"))
    .with_doc(TemplateRef::from("docs/campaign.md"))
    .with_session_tool(CheckpointTool::new)
    .with_session_tool(ChoicesTool::new)
}

/// Master persona for turn resolution: determines and commits the
/// consequences of a chosen player action.
pub fn dungeon_master() -> Persona {
    Persona::new(
        Role::Master,
        "Dungeon Master",
        "Determines and commits the consequences of a player action and thus resolves the current turn.",
        TemplateRef::from("preamble/dungeon-master.md"),
    )
    .with_doc(TemplateRef::from("docs/engine.md"))
    .with_doc(TemplateRef::from("docs/masters.md"))
    .with_doc(TemplateRef::from("docs/rules.md"))
    .with_doc(TemplateRef::from("docs/session.md"))
    .with_doc(TemplateRef::from("docs/campaign.md"))
    .with_session_tool(CheckpointTool::new)
    .with_session_tool(ChoicesTool::new)
}

/// Master persona for Debug mode: examines the record of the parent checkpoint with the
/// [`KnifeTool`], and heals the campaign through the worldbuilding workers. Reads lore
/// itself, but edits none. Hands the session back with a checkpoint in the mode of the patient.
pub fn dungeon_doctor() -> Persona {
    Persona::new(
        Role::Master,
        "Dungeon Doctor",
        "Diagnoses failed rounds, failed tool calls and campaign damage, then heals the campaign.",
        TemplateRef::from("preamble/dungeon-doctor.md"),
    )
    .with_doc(TemplateRef::from("docs/engine.md"))
    .with_doc(TemplateRef::from("docs/masters.md"))
    .with_doc(TemplateRef::from("docs/delegation.md"))
    .with_doc(TemplateRef::from("docs/rules.md"))
    .with_doc(TemplateRef::from("docs/clinic.md"))
    .with_doc(TemplateRef::from("docs/session.md"))
    .with_doc(TemplateRef::from("docs/campaign.md"))
    .with_cmd(Inspect)
    .with_cmd(Search)
    .with_worker(workers::worldsmith)
    .with_worker(workers::weaver)
    .with_worker(workers::bookkeeper)
    .with_worker(scouts::insight)
    .with_session_tool(KnifeTool::new)
    .with_session_tool(CheckpointTool::new)
    .with_session_tool(ChoicesTool::new)
}
