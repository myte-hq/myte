//! Round ends and session ops: how a round tells the session owner what to do next.
//!
//! The harness does not store sessions. The session owner (a backend) stores
//! checkpoints, history and campaign snapshots. Each round reports how it ended
//! with a [`RoundEnd`] in its [`PromptOutput`](crate::prompt::PromptOutput).
//! The [backend chapter](../myte_docs/backend/index.html) describes how to apply it.
//!
//! # Two layers
//!
//! - [`RoundEnd`] says how the round ended: completed, failed or interrupted.
//!   The engine sets it once, at the end of the stream.
//! - [`SessionOp`] says what happens next. The master agent sets it through a session tool.
//!   Only a completed round carries a session op.
//!
//! # Goals
//!
//! - **One end path.** Every round that is not cancelled ends with
//!   [`StreamEvent::End`](crate::event::StreamEvent::End).
//!   Failed and interrupted rounds end the same way, with a different [`RoundEnd`].
//! - **Nothing is lost on failure or interrupt.** The engine folds the master stream.
//!   A failed or interrupted round still returns its partial transcript, usage,
//!   command log and campaign mutations.
//! - **The agent can steer the session.** Master personas get session tools.
//!   Workers get no session tools.
//! - **The engine owns the rules.** The types hold the rules. Consumers match on
//!   [`RoundEnd`] and need no rules of their own.
//! - **The user confirms each round.** The sole exception is recovery after a failure.
//!
//! # One op per round
//!
//! A round carries at most one session op. When the master sets an op again,
//! the last op wins. The session tool tells the agent that it replaced its earlier op.
//!
//! A failed or interrupted round drops the op of the master.
//! The recovery round can set it again.
//!
//! A checkpoint carries no choices. To offer choices in a new checkpoint, the agent
//! of the opening round in that checkpoint sets [`SessionOp::Choices`].
//!
//! # Ops per game mode
//!
//! | Op                        | Edit  | Discuss | Commit |
//! |---------------------------|-------|---------|--------|
//! | [`SessionOp::Checkpoint`] | agent | agent   | agent  |
//! | [`SessionOp::Choices`]    | agent | agent   | agent  |
//!
//! # Cancel and interrupt
//!
//! A cancel drops the stream. The round never happened: no `End`, no output.
//! An interrupt signals the engine to stop the round. The engine ends the stream
//! with an `End` that carries the folded output and [`RoundEnd::Interrupted`].
//!
//! # Status
//!
//! Not built yet:
//!
//! - Session tools for master personas.
//! - The master and worker stream folds, kept in round-shared state.
//! - `PromptOutput::end`.
//! - `PromptMode::Recover { failed, message }`, which takes its persona from the failed mode.
//! - An interrupt handle returned by `stream_prompt`.
//!
//! [`StreamEvent::Failed`](crate::event::StreamEvent::Failed) goes away when the fold is in place.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// How a round ended. Set by the engine. See the [module docs](self).
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RoundEnd {
    /// The master agent gave a final response.
    Completed {
        /// The op set by the master agent, if any. With no op, the user prompts again
        /// in the same checkpoint and game mode.
        op: Option<SessionOp>,
    },
    /// The stream failed. Instead of letting the user respond,
    /// the backend starts a recovery round with `PromptMode::Recover`.
    /// The user can also use undo, or do something else to remedy the failure manually.
    Failed {
        /// Error description.
        message: String,
    },
    /// The round received an interrupt signal.
    /// Interruption means the user wants to keep all that's been streamed, and either supply a
    /// follow-up message or manually move around in history.
    Interrupted,
}

/// Enumerates game modes known by the engine. Using this the agent
/// is able to pick new gamemodes on `checkpoint`.
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
#[serde(rename_all = "snake_case")]
pub enum GameMode {
    #[default]
    Edit,
}

/// A request from the master agent to change the session. See the [module docs](self).
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SessionOp {
    /// Stamp the current checkpoint and create a child checkpoint.
    /// The stamp is the first chat message of the child checkpoint.
    Checkpoint {
        /// The one message that crosses into the child checkpoint.
        stamp: String,
        /// The gamemode of the new session; None keeps the parent mode.
        game_mode: Option<GameMode>,
    },
    /// Instead of letting the user input text, present them with a list of choices and let
    /// them pick one or multiple.
    Choices {
        /// List of choice strings to present in the UI.
        choices: Vec<String>,
        /// If true, allow multiple choice selections.
        multiple_choice: bool,
        /// If true, allow the user to circumvent choices and send a standard text prompt.
        allow_text_input: bool,
    },
}
