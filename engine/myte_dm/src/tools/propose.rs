use myte_core::campaign::lore::LoreId;
use myte_core::command::args_schema;
use myte_core::sim::acting::{ActionKind, CharacterAction, PlayerAction};
use rig::tool::{Tool, ToolContext, ToolExecutionError};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{SESSION_TOOLS_NOTE, SessionToolEnv, set_op_result};
use crate::session::{Proposal, SessionOp};

pub(crate) const PROPOSE_RESULT: &str = "Action proposed. Now write a short final reply that \
     restates the action for the player. The player confirms it or keeps the discussion going.";

/// Args of [`ProposeTool`]. Flat, so the schema needs no `oneOf`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ProposeToolArgs {
    /// The kind of action.
    /// `talk` (needs `text`: the spoken words), `emote` (needs `text`: the gesture),
    /// `interact` (needs a character or item `target`), `attack` (needs a character `target`),
    /// `travel` (needs a location `target` among the exits), `inspect` (needs a `target` in the scene),
    /// `search` (the current location, no args).
    pub kind: ActionKind,
    /// The words or the gesture of a talk or emote action, at most 500 chars.
    pub text: Option<String>,
    /// The entry that an interact, attack, travel or inspect action targets.
    pub target: Option<LoreId>,
}

/// Session tool that sets [`SessionOp::Propose`]: the player confirms the action of the
/// active character, and the Dungeon Master resolves it.
pub struct ProposeTool {
    env: SessionToolEnv,
}

impl ProposeTool {
    pub fn new(env: &SessionToolEnv) -> Self {
        Self { env: env.clone() }
    }
}

impl Tool for ProposeTool {
    const NAME: &'static str = "propose_action";

    type Output = String;
    type Error = ToolExecutionError;
    type Args = ProposeToolArgs;

    fn description(&self) -> String {
        format!(
            "Propose the action of the active character for this turn. The engine checks it against \
             what the character sees. The player then confirms it, and the Dungeon Master resolves it. \
             Propose only an action that the player asked for. {SESSION_TOOLS_NOTE}"
        )
    }

    fn parameters(&self) -> serde_json::Value {
        args_schema::<ProposeToolArgs>().into()
    }

    async fn call(
        &self,
        _context: &mut ToolContext,
        args: Self::Args,
    ) -> Result<Self::Output, Self::Error> {
        let table = self.env.state.table();
        let slot = table.as_ref().and_then(|t| t.active.as_ref());
        let Some(actor) = slot.and_then(|s| s.character().cloned()) else {
            return Err(ToolExecutionError::other(
                "no seat acts in this turn: only a seat slot takes a proposed action",
            ));
        };
        let action = PlayerAction::from_parts(args.kind, args.text, args.target)
            .map_err(ToolExecutionError::invalid_args)?;
        let action = CharacterAction {
            character: actor.clone(),
            action,
        };
        let text = self.env.state.with_campaign(|c| {
            action
                .validate(c, &actor)
                .map(|()| action.describe(c))
        });
        let text = text.map_err(|reason| {
            ToolExecutionError::other(format!("the action is not valid: {reason}"))
        })?;
        let replaced = self.env.state.set_op(SessionOp::Propose {
            proposal: Proposal { action, text },
        });
        Ok(set_op_result(PROPOSE_RESULT, replaced.is_some()))
    }
}
