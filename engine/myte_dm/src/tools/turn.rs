use myte_core::campaign::clock::{AdvanceClock, AdvanceClockArgs, TimeSpan};
use myte_core::campaign::lore::{Character, LoreId};
use myte_core::campaign::story::{LogEvent, LogEventArgs};
use myte_core::command::args_schema;
use myte_core::field::TextField;
use myte_core::id::Id;
use rig::tool::{Tool, ToolContext, ToolExecutionError};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{SESSION_TOOLS_NOTE, SessionToolEnv, set_op_result};
use crate::session::SessionOp;

pub(crate) const END_TURN_RESULT: &str = "Turn closed. The next turn opens when this round ends. \
     Now write your final reply: the narration of this turn for the players. \
     It becomes the context of the next turn.";

/// Args of [`EndTurnTool`].
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct EndTurnToolArgs {
    /// A short label for this turn, for example "Alice asks Falk about salt".
    pub stamp: String,
    /// What happened in this turn, as narration for the log. Name no secrets that the
    /// witnesses did not perceive. Required in a seat turn. In the World turn, omit it when
    /// nothing happened.
    pub outcome: Option<String>,
    /// The lore entries that the turn touches.
    #[serde(default)]
    pub refs: Vec<LoreId>,
    /// The characters who perceived the turn. Omit it for every character at the scene location.
    pub witnesses: Option<Vec<Id<Character>>>,
}

/// Session tool that closes a play turn: writes the log entry of the turn, moves the clock
/// by the action time that the round did not cover yet, and sets [`SessionOp::EndTurn`].
pub struct EndTurnTool {
    env: SessionToolEnv,
}

impl EndTurnTool {
    pub fn new(env: &SessionToolEnv) -> Self {
        Self { env: env.clone() }
    }
}

impl Tool for EndTurnTool {
    const NAME: &'static str = "end_turn";

    type Output = String;
    type Error = ToolExecutionError;
    type Args = EndTurnToolArgs;

    fn description(&self) -> String {
        format!(
            "Close this turn after you resolved it. Writes the log entry of the turn: in a seat turn, \
             the actor and the action come from the confirmed action. Then advances the clock by the \
             time of the action, minus the time that commands of this round advanced already. \
             Call it once, as your last tool call. {SESSION_TOOLS_NOTE}"
        )
    }

    fn parameters(&self) -> serde_json::Value {
        args_schema::<EndTurnToolArgs>().into()
    }

    async fn call(
        &self,
        _context: &mut ToolContext,
        args: Self::Args,
    ) -> Result<Self::Output, Self::Error> {
        let stamp = args.stamp.trim().to_string();
        if stamp.is_empty() {
            return Err(ToolExecutionError::invalid_args(
                "the stamp is empty: write a short label for this turn",
            ));
        }
        if matches!(self.env.state.peek_op(), Some(SessionOp::EndTurn { .. })) {
            return Err(ToolExecutionError::other(
                "end_turn ran already in this round: the turn is closed. Write your final reply.",
            ));
        }
        let play = self.env.state.play();
        let outcome = (args.outcome.as_deref())
            .map(str::trim)
            .filter(|o| !o.is_empty());
        let mut report = Vec::new();
        match (&play.proposal, outcome) {
            (Some(_), None) => {
                return Err(ToolExecutionError::invalid_args(
                    "a seat turn needs `outcome`: what happened in this turn",
                ));
            }
            (proposal, Some(outcome)) => {
                let entry = LogEventArgs {
                    outcome: TextField::from(outcome),
                    actor: proposal.as_ref().map(|p| p.action.character.clone()),
                    action: proposal.as_ref().map(|p| TextField::from(p.text.as_str())),
                    refs: args.refs,
                    witnesses: args.witnesses,
                };
                report.push(self.env.cmd.run(&LogEvent, entry)?);
            }
            (None, None) => {}
        }

        let advanced = self.env.state.clock_advance();
        let action_time = play.action_time.seconds();
        if action_time > advanced {
            let by = TimeSpan::from_seconds(action_time - advanced);
            report.push(self.env.cmd.run(&AdvanceClock, AdvanceClockArgs { by })?);
        } else if action_time > 0 {
            report.push(format!(
                "The clock moved by {} in this round already, which covers the action time of {}.",
                TimeSpan::from_seconds(advanced),
                play.action_time
            ));
        }

        let replaced = self.env.state.set_op(SessionOp::EndTurn { stamp });
        report.push(set_op_result(END_TURN_RESULT, replaced.is_some()));
        Ok(report.join("\n\n"))
    }
}
