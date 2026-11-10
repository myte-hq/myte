use std::marker::PhantomData;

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

/// Args of a [`CheckpointTool`], written by the calling master agent.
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
}

/// The game mode that a [`CheckpointTool`] opens.
pub trait CheckpointMode: Send + Sync + 'static {
    const NAME: &'static str;
    const MODE: GameMode;
    /// What the new checkpoint is for, in the tool description.
    const PURPOSE: &'static str;
}

/// Opens an edit checkpoint.
pub struct Edit;
/// Opens a play checkpoint. Fails while the campaign has no scene or no party.
pub struct Play;
/// Opens a debug checkpoint.
pub struct Debug;

impl CheckpointMode for Edit {
    const NAME: &'static str = "open_edit_checkpoint";
    const MODE: GameMode = GameMode::Edit;
    const PURPOSE: &'static str = "The new checkpoint is in edit mode: the Lore Master builds the world with the user.";
}

impl CheckpointMode for Play {
    const NAME: &'static str = "open_play_checkpoint";
    const MODE: GameMode = GameMode::Play;
    const PURPOSE: &'static str = "The new checkpoint is in play mode: the players take turns. \
         Play needs an open scene and a party with members: set them up first.";
}

impl CheckpointMode for Debug {
    const NAME: &'static str = "open_debug_checkpoint";
    const MODE: GameMode = GameMode::Debug;
    const PURPOSE: &'static str = "The new checkpoint belongs to the Dungeon Doctor: it examines the record of this \
         checkpoint and heals the campaign. Open one when a round fails, a tool keeps failing, \
         or the campaign holds damage that you cannot repair. Say what went wrong in your final reply.";
}

/// Session tool that sets [`SessionOp::Checkpoint`] in the game mode `M`: stamp and close the
/// current checkpoint, and open its child.
pub struct CheckpointTool<M> {
    env: SessionToolEnv,
    mode: PhantomData<M>,
}

impl<M> CheckpointTool<M> {
    pub fn new(env: &SessionToolEnv) -> Self {
        Self {
            env: env.clone(),
            mode: PhantomData,
        }
    }
}

/// Why the campaign cannot start play mode, if it cannot.
pub fn play_blocker(campaign: &myte_core::Campaign) -> Option<&'static str> {
    if campaign.scene.is_none() {
        return Some("the campaign has no open scene: open one with set_scene first");
    }
    if campaign.party.iter().next().is_none() {
        return Some("the party has no members: add them with join_party first");
    }
    None
}

impl<M: CheckpointMode> Tool for CheckpointTool<M> {
    const NAME: &'static str = M::NAME;

    type Output = String;
    type Error = ToolExecutionError;
    type Args = CheckpointToolArgs;

    fn description(&self) -> String {
        format!(
            "Schedules a new checkpoint in this session. The engine opens it when this round ends, \
             after your final reply. {} The new checkpoint starts with an empty chat. \
             Only the campaign, your final reply and your instructions reach it. \
             Before you call this tool, commit to the campaign the facts of this chat that you did not commit yet. \
             {SESSION_TOOLS_NOTE}",
            M::PURPOSE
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
        if matches!(M::MODE, GameMode::Play)
            && let Some(blocker) = self.env.state.with_campaign(play_blocker)
        {
            return Err(ToolExecutionError::other(format!(
                "cannot open a play checkpoint: {blocker}"
            )));
        }
        let message = args
            .instructions
            .map(|message| message.trim().to_string())
            .filter(|message| !message.is_empty());
        let replaced = self.env.state.set_op(SessionOp::Checkpoint {
            stamp: stamp.to_string(),
            message,
            author: self.env.persona.to_string(),
            game_mode: Some(M::MODE),
        });
        Ok(set_op_result(CHECKPOINT_RESULT, replaced.is_some()))
    }
}
