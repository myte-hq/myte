use myte_core::command::args_schema;
use rig::tool::{Tool, ToolContext, ToolExecutionError};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{SESSION_TOOLS_NOTE, SessionToolEnv, set_op_result};
use crate::session::{GameMode, SessionOp};

pub(crate) const CHECKPOINT_RESULT: &str = "Checkpoint scheduled. It opens when this round ends. \
     Until then, you are still in the current checkpoint, and the chat does not change. \
     The new checkpoint forgets this chat. \
     If you did not commit a fact of this chat to the campaign yet, commit it now with your workers. \
     Then write your final reply. \
     It becomes the context of the new checkpoint, so write what the new checkpoint must know.";

/// Args of [`CheckpointTool`], written by the calling master agent.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CheckpointToolArgs {
    /// A short label for the current checkpoint, which this call closes.
    /// Name what happened in this checkpoint in a few words.
    pub stamp: String,
    /// Leading instructions given to the agent in the kickoff prompt of the new checkpoint.
    /// At this point, the agent will have forgotten all of the chat history you can see.
    /// It is usually recommended to ask for a resume of recent session events, or a relevant call to action for the player(s).
    /// You may also instruct the agent to read up on the relevant lore using `search`, `inspect` and `insight` tools.
    /// The user can replace your instructions with a message of their own before the kickoff starts.
    /// Your final text still goes to the new checkpoint as context.
    pub instructions: Option<String>,
    /// The game mode of the child checkpoint: "edit", "play" or "debug". Omit it to keep the current mode.
    /// A "debug" checkpoint belongs to the Dungeon Doctor: it examines the record of this
    /// checkpoint and heals the campaign. Open one when a round fails, a tool keeps failing,
    /// or the campaign holds damage that you cannot repair. Say what went wrong in your final reply.
    pub game_mode: Option<GameMode>,
}

/// Session tool that sets [`SessionOp::Checkpoint`]: stamp and close the current
/// checkpoint, and open its child.
pub struct CheckpointTool {
    env: SessionToolEnv,
}

impl CheckpointTool {
    pub fn new(env: &SessionToolEnv) -> Self {
        Self { env: env.clone() }
    }
}

impl Tool for CheckpointTool {
    const NAME: &'static str = "open_checkpoint";

    type Output = String;
    type Error = ToolExecutionError;
    type Args = CheckpointToolArgs;

    fn description(&self) -> String {
        format!(
            "Schedules a new checkpoint in this session. The engine opens it when this round ends, \
             after your final reply. The new checkpoint starts with an empty chat. \
             Only the campaign, your final reply and your instructions reach it. \
             Before you call this tool, commit to the campaign the facts of this chat that you did not commit yet. \
             {SESSION_TOOLS_NOTE}"
        )
    }

    fn parameters(&self) -> serde_json::Value {
        args_schema::<CheckpointToolArgs>().into()
    }

    async fn call(
        &self,
        _context: &mut ToolContext,
        args: Self::Args,
    ) -> Result<Self::Output, Self::Error> {
        let stamp = args.stamp.trim();
        if stamp.is_empty() {
            return Err(ToolExecutionError::invalid_args(
                "the stamp is empty: write a short label for the current checkpoint",
            ));
        }
        let message = args
            .instructions
            .map(|message| message.trim().to_string())
            .filter(|message| !message.is_empty());
        let replaced = self.env.state.set_op(SessionOp::Checkpoint {
            stamp: stamp.to_string(),
            message,
            author: self.env.persona.to_string(),
            game_mode: args.game_mode,
        });
        Ok(set_op_result(CHECKPOINT_RESULT, replaced.is_some()))
    }
}
