//! Round protocol: how a round tells the session owner what happens next.
//!
//! The harness does not store sessions. The session owner (a backend) stores
//! checkpoints, history and campaign snapshots. The engine is stateless, so each
//! round hands the backend a small piece of state to store and send back:
//! what the next round accepts.
//! The [backend chapter](../myte_docs/backend/index.html) describes how to store and apply it.
//!
//! **Naming.** In this module, a *round* is one prompt run: one input, one `End`.
//! The [vocab chapter](../myte_docs/vocab/index.html) keeps the game term apart as
//! *initiative pass*: one unbroken pass through the initiative order.
//!
//! # Layers
//!
//! - [`RoundEnd`] says how the round ended: completed, failed or interrupted.
//!   The engine sets it once, at the end of the stream.
//! - [`SessionOp`] says what the master agent wants next. The master sets it through a
//!   session tool. Only a completed round carries a session op.
//! - [`Awaiting`] says what the next round accepts. The engine computes it from the round end.
//!   The backend stores it and sends it back with the next input.
//! - [`Reply`] is the answer of the user (or the backend) to an `Awaiting`.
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
//! - **The engine owns the rules.** The engine computes `Awaiting` and checks each reply.
//!   The backend reads the stored `Awaiting` to know which input to show. It needs no rules of its own.
//! - **The user confirms each round.** The exceptions are `Recover`, and `Kickoff` if the
//!   backend chooses to start it on its own.
//!
//! # Round protocol
//!
//! A prompt input carries the stored `Awaiting` and a `Reply`. The game mode comes from
//! the active checkpoint. The user never sends it.
//!
//! The engine computes the next `Awaiting` from the round end:
//!
//! | Round end                       | Next `Awaiting`                                     |
//! |---------------------------------|-----------------------------------------------------|
//! | Completed, no op                | `Message`                                           |
//! | Completed, `Choices`            | `Choice`                                            |
//! | Completed, `Checkpoint`         | `Kickoff`, in the child checkpoint                  |
//! | Completed, proposed action      | `Commit` (play mode)                                |
//! | Failed                          | `Recover`, which holds the `Awaiting` that failed   |
//! | Interrupted                     | `FollowUp`                                          |
//!
//! Each `Awaiting` accepts a fixed set of replies. [`Awaiting::accepts`] checks the pair.
//! `Reply::Message` is the manual override: the engine accepts it for every `Awaiting`
//! that the user answers, except a `Choice` with `allow_text_input` set to false.
//!
//! | `Awaiting` | Valid replies                             | Backend may start it without the user |
//! |------------|-------------------------------------------|---------------------------------------|
//! | `Message`  | `Message`                                 | no                                    |
//! | `FollowUp` | `Message`                                 | no                                    |
//! | `Choice`   | `Choice`, `Message` (if text allowed)     | no                                    |
//! | `Commit`   | `Confirm`, `Message` (back to discussion) | no                                    |
//! | `Kickoff`  | `Continue`                                | yes, or wait. A backend choice.       |
//! | `Recover`  | `Continue`                                | only when its `auto` is true          |
//!
//! The engine picks the master persona from the game mode and the `Awaiting`:
//!
//! | Game mode | `Awaiting`       | Master          |
//! |-----------|------------------|-----------------|
//! | Edit      | any              | lore master     |
//! | Play      | `Commit`         | dungeon master  |
//! | Play      | any other        | action master   |
//!
//! `Recover` uses the persona of the `Awaiting` it holds.
//!
//! # Follow-up
//!
//! After an interrupt, the user writes the next message. The input message of that round
//! holds two items: an engine note that tells the model about the interrupt, then the text
//! of the user. So the model knows why its work stopped, and reads the new message as the
//! answer to the interrupt.
//!
//! # Recovery
//!
//! The engine sorts the error of a failed round into a [`FailureCause`]. The cause sets how
//! many failed rounds in a row the backend recovers on its own:
//!
//! | Cause       | Examples                                              | Automatic recoveries |
//! |-------------|-------------------------------------------------------|----------------------|
//! | `Transient` | lost connection, 5xx or 429 status, a cut-off reply   | 3                    |
//! | `Agent`     | max turns, unknown tool, no final response            | 1                    |
//! | `Setup`     | rejected credentials, bad URL, unknown model          | 0                    |
//!
//! [`Awaiting::Recover`] counts the failed rounds in a row and sets `auto` from the
//! count and the cause of the last failure. When `auto` is false, the user starts the
//! recovery round, for example after a fix of the provider settings, or uses undo.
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
//! of the kickoff round in that checkpoint sets [`SessionOp::Choices`].
//!
//! A game mode switch always opens a new checkpoint, through the `game_mode` field
//! of [`SessionOp::Checkpoint`]. No other op switches the mode.
//!
//! # Ops per game mode
//!
//! | Op                        | Edit  | Play               |
//! |---------------------------|-------|--------------------|
//! | [`SessionOp::Checkpoint`] | agent | agent              |
//! | [`SessionOp::Choices`]    | agent | agent              |
//! | Propose action            | -     | action master only |
//!
//! # The chat shape
//!
//! Only the engine writes user messages into the chat. Each round writes exactly one:
//! the input message, as the first message of `new_messages`. Clients do not add stamps,
//! failure markers or other notes to the chat. They render a failure from [`RoundEnd`].
//!
//! The input message holds the text of the user, engine notes
//! ([`UserContent::Note`](crate::message::UserContent::Note)), or both. A note tells the model
//! what the engine knows and the user did not write: the input of a recovery round is a note
//! about the failure. The model reads a note as a code block with the `engine` label.
//!
//! The stamp never goes into the chat by itself. It travels in [`Awaiting::Kickoff`] and
//! becomes the input text of the kickoff round, so it shows up once, like any other input.
//!
//! [`input_message`] checks the end of the history before each round:
//!
//! | `Awaiting`             | Expected history                         |
//! |------------------------|------------------------------------------|
//! | `Kickoff`              | empty                                    |
//! | `Choice`, `Commit`     | ends with an assistant message           |
//! | `Message`, `FollowUp`, `Recover` | anything                       |
//!
//! `Choice` and `Commit` come only from a completed round, which ends with the final
//! answer of the master. Any other history means that the client stored the wrong
//! `Awaiting` or changed the chat, so the engine rejects the input.
//! `Message`, `FollowUp` and `Recover` also follow interrupted and failed rounds. These can end
//! with a user message, so the history can hold two user messages in a row.
//! rig joins adjacent user messages before it sends a request, so this needs no fix here.
//!
//! # Cancel and interrupt
//!
//! A cancel drops the stream. The round never happened: no `End`, no output.
//! An interrupt signals the engine to stop the round. The engine ends the stream
//! with an `End` that carries the folded output and [`RoundEnd::Interrupted`].
//!
//! The caller makes an [`Interrupt`](crate::harness::Interrupt) for each round, keeps its
//! [`InterruptHandle`](crate::harness::InterruptHandle) and passes the `Interrupt` to
//! `stream_prompt`. The interrupt stops the running tools and workers. Calls that resolved
//! keep their results. Calls that did not resolve get a placeholder result.
//! An interrupt wins over a failure: a round that failed and got an interrupt ends interrupted.
//!
//! # Status
//!
//! Built: [`Awaiting`], [`Reply`], [`GameMode::Play`], the flat
//! [`PromptInput`](crate::prompt::PromptInput), and the `end` and `next` fields of
//! [`PromptOutput`](crate::prompt::PromptOutput). Master personas carry session tools
//! ([`CheckpointTool`](crate::tools::CheckpointTool), [`ChoicesTool`](crate::tools::ChoicesTool))
//! that set the session op of the round, and a completed round carries it.
//!
//! The master and worker stream folds ([`crate::fold`]) live in round-shared state.
//! A failed or interrupted round ends with an `End` that holds the folded transcript.
//! A failed round drops the session op of the master; the recovery round can set it again.
//!
//! Not built yet: a session op that proposes an action, for `Awaiting::Commit`.

use myte_core::acting::CharacterAction;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::harness::{HarnessError, HarnessResult};
use crate::message::{Message, UserContent};
use crate::persona::{Persona, masters};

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
    /// the backend starts a recovery round on `Awaiting::Recover`.
    /// The user can also use undo, or do something else to remedy the failure manually.
    Failed {
        /// Error description.
        message: String,
        /// The kind of the error. It sets the automatic recoveries, see [recovery](self#recovery).
        cause: FailureCause,
    },
    /// The round received an interrupt signal.
    /// Interruption means the user wants to keep all that's been streamed, and either supply a
    /// follow-up message or manually move around in history.
    Interrupted,
}

/// Why a round failed. See [recovery](self#recovery).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
#[serde(rename_all = "snake_case")]
pub enum FailureCause {
    /// The network or the provider service failed. The same request can work on a retry.
    Transient,
    /// The agent run failed: too many turns, a call to an unknown tool, or a stream
    /// that ended with no final response. A retry can work.
    Agent,
    /// The provider connection is not set up right: the provider rejected the
    /// credentials, the URL, the model or the request. A retry fails the same way.
    Setup,
}

impl FailureCause {
    /// The failed rounds in a row that the backend recovers without the user.
    pub fn auto_recoveries(self) -> u32 {
        match self {
            FailureCause::Transient => 3,
            FailureCause::Agent => 1,
            FailureCause::Setup => 0,
        }
    }
}

/// Enumerates game modes known by the engine. A checkpoint locks its game mode at creation.
/// The agent picks the mode of a new checkpoint through [`SessionOp::Checkpoint`].
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS, schemars::JsonSchema)]
#[ts(export_to = "dm/")]
#[serde(rename_all = "snake_case")]
pub enum GameMode {
    #[default]
    Edit,
    Play,
}

/// A request from the master agent to change the session. See the [module docs](self).
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SessionOp {
    /// Stamp the current checkpoint and create a child checkpoint.
    /// The stamp goes into [`Awaiting::Kickoff`], and becomes the input of the first round
    /// of the child checkpoint.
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
        /// If false, the UI hides the text input, and the engine rejects a message reply.
        allow_text_input: bool,
    },
}

/// What the next round accepts. The engine computes it with [`Awaiting::next`].
/// The backend stores it and sends it back with the next [`Reply`]. See the [module docs](self).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export_to = "dm/")]
pub enum Awaiting {
    /// A free text message from the user.
    Message,
    /// A free text message from the user after an interrupted round.
    /// See [follow-up](self#follow-up).
    FollowUp,
    /// A pick from a list of choices, set by [`SessionOp::Choices`].
    Choice {
        /// The choice strings to show.
        choices: Vec<String>,
        /// If true, the user can pick more than one choice.
        multiple_choice: bool,
        /// If true, the user can also answer with a free text message.
        allow_text_input: bool,
    },
    /// A confirmation of a proposed character action (play mode).
    Commit {
        /// The proposed action.
        action: CharacterAction,
    },
    /// The first round of a new checkpoint. The history is empty.
    Kickoff {
        /// The stamp of [`SessionOp::Checkpoint`]. It is the input text of the kickoff round.
        stamp: String,
    },
    /// A recovery round after a failed round. See [recovery](self#recovery).
    Recover {
        /// The error of the failed round.
        failure: String,
        /// The kind of the error.
        cause: FailureCause,
        /// The failed rounds in a row, the last one included.
        failures: u32,
        /// If true, the backend starts the recovery round without the user.
        auto: bool,
        /// The `Awaiting` of the round that failed. Never a `Recover`.
        after: Box<Awaiting>,
    },
}

impl Awaiting {
    /// `true` if this `Awaiting` accepts the given [`Reply`].
    pub fn accepts(&self, reply: &Reply) -> bool {
        match reply {
            Reply::Message { .. } => matches!(
                self,
                Awaiting::Message
                    | Awaiting::FollowUp
                    | Awaiting::Choice {
                        allow_text_input: true,
                        ..
                    }
                    // A message about a proposed action does not confirm it. `Reply::Confirm` does.
                    | Awaiting::Commit { .. }
            ),
            Reply::Choice { picked } => match self {
                Awaiting::Choice {
                    choices,
                    multiple_choice,
                    ..
                } => {
                    let picked_count_fits_expected = *multiple_choice || (picked.len() == 1);
                    let all_picks_are_within_bounds = picked.iter().all(|idx| *idx < choices.len());
                    picked_count_fits_expected && all_picks_are_within_bounds
                }
                _ => false,
            },
            Reply::Confirm => matches!(self, Awaiting::Commit { .. }),
            Reply::Continue => matches!(self, Awaiting::Kickoff { .. } | Awaiting::Recover { .. }),
        }
    }

    /// The `Awaiting` of the next round, from the end of the round that answered `self`.
    /// See the round end table in the [module docs](self).
    pub fn next(&self, end: &RoundEnd) -> Awaiting {
        match end {
            RoundEnd::Completed { op } => match op {
                None => Awaiting::Message,
                Some(SessionOp::Choices {
                    choices,
                    multiple_choice,
                    allow_text_input,
                }) => Awaiting::Choice {
                    choices: choices.clone(),
                    multiple_choice: *multiple_choice,
                    allow_text_input: *allow_text_input,
                },
                Some(SessionOp::Checkpoint { stamp, .. }) => Awaiting::Kickoff {
                    stamp: stamp.clone(),
                },
            },
            RoundEnd::Failed { message, cause } => {
                let (after, failures) = match self {
                    Awaiting::Recover {
                        after, failures, ..
                    } => (after.clone(), failures + 1),
                    other => (Box::new(other.clone()), 1),
                };
                Awaiting::Recover {
                    failure: message.clone(),
                    cause: *cause,
                    failures,
                    auto: failures <= cause.auto_recoveries(),
                    after,
                }
            }
            RoundEnd::Interrupted => Awaiting::FollowUp,
        }
    }
}

/// The answer of the user (or the backend) to an [`Awaiting`].
/// [`Awaiting::accepts`] tells which replies are valid.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export_to = "dm/")]
pub enum Reply {
    /// A free text message. The manual override, see [`Awaiting::accepts`].
    Message { text: String },
    /// Indices into the choices of [`Awaiting::Choice`].
    Choice { picked: Vec<usize> },
    /// Confirm the action of [`Awaiting::Commit`].
    Confirm,
    /// Start a round that needs no user input: [`Awaiting::Kickoff`] or [`Awaiting::Recover`].
    Continue,
}

/// The master persona for a round. See the persona table in the [module docs](self).
pub fn master_persona(awaiting: &Awaiting, mode: &GameMode) -> Persona {
    match awaiting {
        Awaiting::Recover { after, .. } => master_persona(after, mode),
        _ if matches!(mode, GameMode::Edit) => masters::lore_master(),
        Awaiting::Commit { .. } => masters::dungeon_master(),
        _ => masters::action_master(),
    }
}

/// The input message of a round, see [the chat shape](self#the-chat-shape).
///
/// Fails with [`HarnessError::Input`] when `awaiting` does not accept `reply`,
/// or when `history` does not have the shape that `awaiting` expects.
pub fn input_message(
    awaiting: &Awaiting,
    reply: &Reply,
    history: &[Message],
) -> HarnessResult<Message> {
    if !awaiting.accepts(reply) {
        return Err(HarnessError::Input(rejection(awaiting, reply)));
    }
    check_history(awaiting, history)?;
    let text = |text: String| UserContent::Text { text };
    let note = |text: String| UserContent::Note { text };
    let content = match (awaiting, reply) {
        (Awaiting::FollowUp, Reply::Message { text: message }) => {
            vec![note(INTERRUPT_NOTE.to_string()), text(message.clone())]
        }
        (_, Reply::Message { text: message }) => vec![text(message.clone())],
        (Awaiting::Choice { choices, .. }, Reply::Choice { picked }) => {
            vec![text(picked_text(choices, picked))]
        }
        (Awaiting::Commit { action }, Reply::Confirm) => vec![text(action.to_string())],
        (Awaiting::Kickoff { stamp }, Reply::Continue) => vec![text(stamp.clone())],
        (Awaiting::Recover { failure, .. }, Reply::Continue) => vec![note(recovery_note(failure))],
        _ => unreachable!("accepts() admits only the pairs above"),
    };
    Ok(Message::User { content })
}

/// Check the end of `history` against what `awaiting` expects.
/// `Message` and `Recover` accept any history: an interrupted or failed round can end
/// with a user message, or with no assistant message at all.
fn check_history(awaiting: &Awaiting, history: &[Message]) -> HarnessResult<()> {
    let last = history.iter().rev().find(|message| message.has_content());
    match (awaiting, last) {
        (Awaiting::Kickoff { .. }, Some(_)) => Err(HarnessError::Input(
            "a kickoff needs an empty history: the stamp is the first message".to_string(),
        )),
        (Awaiting::Choice { .. } | Awaiting::Commit { .. }, last)
            if !matches!(last, Some(Message::Assistant { .. })) =>
        {
            Err(HarnessError::Input(format!(
                "awaiting `{}` needs a history that ends with the assistant message that set it",
                awaiting.name()
            )))
        }
        _ => Ok(()),
    }
}

fn picked_text(choices: &[String], picked: &[usize]) -> String {
    match picked {
        [] => "I pick none of the choices.".to_string(),
        [one] => choices[*one].clone(),
        many => many
            .iter()
            .map(|idx| format!("- {}", choices[*idx]))
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

const INTERRUPT_NOTE: &str = "The user interrupted the previous round. \
     The history above holds the work done before the interrupt. Tool calls with no result did not finish. \
     Read the message of the user below before you continue.";

fn recovery_note(failure: &str) -> String {
    format!(
        "The previous round failed with this error: {failure}\n\
         The history above holds the work done before the failure. \
         Continue the task from where it stopped."
    )
}

fn rejection(awaiting: &Awaiting, reply: &Reply) -> String {
    if let (Awaiting::Choice { .. }, Reply::Choice { .. }) = (awaiting, reply) {
        return "the picks do not fit the choices".to_string();
    }
    format!(
        "awaiting `{}` does not accept reply `{}`",
        awaiting.name(),
        reply.name()
    )
}

impl Awaiting {
    fn name(&self) -> &'static str {
        match self {
            Awaiting::Message => "message",
            Awaiting::FollowUp => "follow_up",
            Awaiting::Choice { .. } => "choice",
            Awaiting::Commit { .. } => "commit",
            Awaiting::Kickoff { .. } => "kickoff",
            Awaiting::Recover { .. } => "recover",
        }
    }
}

impl Reply {
    fn name(&self) -> &'static str {
        match self {
            Reply::Message { .. } => "message",
            Reply::Choice { .. } => "choice",
            Reply::Confirm => "confirm",
            Reply::Continue => "continue",
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::message::{AssistantContent, UserContent};
    use myte_core::acting::PlayerAction;
    use myte_core::id::Id;

    use super::*;

    const CHOICE_COUNT: usize = 3;

    fn choice(multiple_choice: bool, allow_text_input: bool) -> Awaiting {
        Awaiting::Choice {
            choices: (0..CHOICE_COUNT).map(|i| format!("Option {i}")).collect(),
            multiple_choice,
            allow_text_input,
        }
    }

    fn pick(picked: &[usize]) -> Reply {
        Reply::Choice {
            picked: picked.to_vec(),
        }
    }

    fn all_replies() -> Vec<(&'static str, Reply)> {
        vec![
            ("pick_first", pick(&[0])),
            ("pick_last", pick(&[CHOICE_COUNT - 1])),
            ("pick_out_of_bounds", pick(&[CHOICE_COUNT])),
            ("pick_none", pick(&[])),
            ("pick_many", pick(&[0, 1, 2])),
            ("pick_many_out_of_bounds", pick(&[0, CHOICE_COUNT])),
            (
                "message",
                Reply::Message {
                    text: "No way".to_string(),
                },
            ),
            ("confirm", Reply::Confirm),
            ("continue", Reply::Continue),
        ]
    }

    #[track_caller]
    fn assert_accepts_exactly(awaiting: &Awaiting, expected: &[&str]) {
        let replies = all_replies();
        for name in expected {
            assert!(
                replies.iter().any(|(n, _)| n == name),
                "unknown reply name: {name}"
            );
        }
        for (name, reply) in &replies {
            assert_eq!(
                awaiting.accepts(reply),
                expected.contains(name),
                "{awaiting:?} with reply `{name}`",
            );
        }
    }

    #[test]
    fn message_accepts_only_message() {
        assert_accepts_exactly(&Awaiting::Message, &["message"]);
    }

    #[test]
    fn single_choice_accepts_only_single_pick() {
        assert_accepts_exactly(&choice(false, false), &["pick_first", "pick_last"]);
    }

    #[test]
    fn single_choice_with_text_accepts_message() {
        assert_accepts_exactly(
            &choice(false, true),
            &["pick_first", "pick_last", "message"],
        );
    }

    #[test]
    fn multiple_choice_accepts_any_in_bounds_picks() {
        assert_accepts_exactly(
            &choice(true, false),
            &["pick_first", "pick_last", "pick_none", "pick_many"],
        );
    }

    #[test]
    fn kickoff_accepts_only_continue() {
        assert_accepts_exactly(&kickoff(), &["continue"]);
    }

    #[test]
    fn recover_accepts_only_continue() {
        assert_accepts_exactly(&recover(Awaiting::Message), &["continue"]);
    }

    fn kickoff() -> Awaiting {
        Awaiting::Kickoff {
            stamp: "The party reaches the gate.".to_string(),
        }
    }

    fn assistant_text(text: &str) -> Message {
        Message::Assistant {
            content: vec![AssistantContent::Text {
                text: text.to_string(),
            }],
        }
    }

    fn talk() -> Awaiting {
        Awaiting::Commit {
            action: CharacterAction {
                character: Id::mint(),
                action: PlayerAction::Talk {
                    dialogue: "Hello".to_string(),
                },
            },
        }
    }

    fn recover(after: Awaiting) -> Awaiting {
        Awaiting::Message
            .next(&failed("Backend timed out"))
            .with_after(after)
    }

    impl Awaiting {
        fn with_after(self, after: Awaiting) -> Awaiting {
            let Awaiting::Recover {
                failure,
                cause,
                failures,
                auto,
                ..
            } = self
            else {
                panic!("expected a recover, got {self:?}");
            };
            Awaiting::Recover {
                failure,
                cause,
                failures,
                auto,
                after: Box::new(after),
            }
        }
    }

    fn failed(message: &str) -> RoundEnd {
        failed_by(message, FailureCause::Transient)
    }

    fn failed_by(message: &str, cause: FailureCause) -> RoundEnd {
        RoundEnd::Failed {
            message: message.to_string(),
            cause,
        }
    }

    fn user_text(text: &str) -> Message {
        Message::User {
            content: vec![UserContent::Text {
                text: text.to_string(),
            }],
        }
    }

    fn message(text: &str) -> Reply {
        Reply::Message {
            text: text.to_string(),
        }
    }

    #[test]
    fn commit_accepts_confirm_and_message() {
        assert_accepts_exactly(&talk(), &["confirm", "message"]);
    }

    #[test]
    fn completed_without_op_awaits_message() {
        let next = choice(false, false).next(&RoundEnd::Completed { op: None });
        assert!(matches!(next, Awaiting::Message));
    }

    #[test]
    fn completed_with_choices_awaits_choice() {
        let op = SessionOp::Choices {
            choices: vec!["A".to_string(), "B".to_string()],
            multiple_choice: true,
            allow_text_input: false,
        };
        let next = Awaiting::Message.next(&RoundEnd::Completed { op: Some(op) });
        let Awaiting::Choice {
            choices,
            multiple_choice,
            allow_text_input,
        } = next
        else {
            panic!("expected a choice, got {next:?}");
        };
        assert_eq!(choices, ["A", "B"]);
        assert!(multiple_choice);
        assert!(!allow_text_input);
    }

    #[test]
    fn completed_with_checkpoint_awaits_kickoff() {
        let op = SessionOp::Checkpoint {
            stamp: "The party reaches the gate.".to_string(),
            game_mode: Some(GameMode::Play),
        };
        let next = Awaiting::Message.next(&RoundEnd::Completed { op: Some(op) });
        let Awaiting::Kickoff { stamp } = next else {
            panic!("expected a kickoff, got {next:?}");
        };
        assert_eq!(stamp, "The party reaches the gate.");
    }

    #[test]
    fn failed_awaits_recover_of_the_failed_awaiting() {
        let next = talk().next(&failed("boom"));
        let Awaiting::Recover {
            failure,
            failures,
            after,
            ..
        } = next
        else {
            panic!("expected a recover, got {next:?}");
        };
        assert_eq!(failure, "boom");
        assert_eq!(failures, 1);
        assert!(matches!(*after, Awaiting::Commit { .. }));
    }

    #[test]
    fn failed_recover_does_not_nest() {
        let next = recover(kickoff()).next(&failed("boom again"));
        let Awaiting::Recover {
            failure,
            failures,
            after,
            ..
        } = next
        else {
            panic!("expected a recover, got {next:?}");
        };
        assert_eq!(failure, "boom again");
        assert_eq!(failures, 2);
        assert!(matches!(*after, Awaiting::Kickoff { .. }));
    }

    /// The `auto` flags of a chain of failed rounds that all fail by `cause`.
    fn autos(cause: FailureCause, rounds: usize) -> Vec<bool> {
        let mut awaiting = Awaiting::Message;
        (0..rounds)
            .map(|_| {
                awaiting = awaiting.next(&failed_by("boom", cause));
                matches!(awaiting, Awaiting::Recover { auto: true, .. })
            })
            .collect()
    }

    #[test]
    fn the_cause_sets_the_automatic_recoveries() {
        assert_eq!(autos(FailureCause::Transient, 4), [true, true, true, false]);
        assert_eq!(autos(FailureCause::Agent, 2), [true, false]);
        assert_eq!(autos(FailureCause::Setup, 1), [false]);
    }

    #[test]
    fn a_setup_failure_stops_a_chain_of_recoveries() {
        let next = Awaiting::Message
            .next(&failed_by("timeout", FailureCause::Transient))
            .next(&failed_by("401", FailureCause::Setup));
        assert!(matches!(
            next,
            Awaiting::Recover {
                auto: false,
                failures: 2,
                cause: FailureCause::Setup,
                ..
            }
        ));
    }

    #[test]
    fn interrupted_awaits_a_follow_up() {
        let next = talk().next(&RoundEnd::Interrupted);
        assert!(matches!(next, Awaiting::FollowUp));
    }

    #[test]
    fn follow_up_accepts_only_message() {
        assert_accepts_exactly(&Awaiting::FollowUp, &["message"]);
    }

    #[test]
    fn follow_up_input_is_the_interrupt_note_and_the_message() {
        let history = [user_text("go")];
        let message = input_message(
            &Awaiting::FollowUp,
            &message("take the north gate"),
            &history,
        )
        .unwrap();
        let Message::User { content } = &message else {
            panic!("expected a user message, got {message:?}");
        };
        assert!(matches!(&content[..], [
            UserContent::Note { text: note },
            UserContent::Text { text },
        ] if note == INTERRUPT_NOTE && text == "take the north gate"));
    }

    #[test]
    fn edit_mode_always_uses_lore_master() {
        let lore = masters::lore_master().name;
        for awaiting in [Awaiting::Message, talk(), kickoff(), recover(talk())] {
            assert_eq!(
                master_persona(&awaiting, &GameMode::Edit).name,
                lore,
                "{awaiting:?}"
            );
        }
    }

    #[test]
    fn play_mode_commit_uses_dungeon_master() {
        let persona = master_persona(&talk(), &GameMode::Play);
        assert_eq!(persona.name, masters::dungeon_master().name);
    }

    #[test]
    fn play_mode_other_uses_action_master() {
        let action = masters::action_master().name;
        for awaiting in [Awaiting::Message, choice(false, true), kickoff()] {
            assert_eq!(
                master_persona(&awaiting, &GameMode::Play).name,
                action,
                "{awaiting:?}"
            );
        }
    }

    #[test]
    fn recover_uses_the_persona_of_after() {
        let persona = master_persona(&recover(talk()), &GameMode::Play);
        assert_eq!(persona.name, masters::dungeon_master().name);
    }

    /// The text of an input message with one text or note item.
    fn input_text_of(
        awaiting: &Awaiting,
        reply: &Reply,
        history: &[Message],
    ) -> HarnessResult<String> {
        let message = input_message(awaiting, reply, history)?;
        let Message::User { content } = &message else {
            panic!("expected a user message, got {message:?}");
        };
        match &content[..] {
            [UserContent::Text { text } | UserContent::Note { text }] => Ok(text.clone()),
            other => panic!("expected one text item, got {other:?}"),
        }
    }

    #[test]
    fn message_text_is_the_message() {
        let text = input_text_of(&Awaiting::Message, &message("hi"), &[]).unwrap();
        assert_eq!(text, "hi");
    }

    #[test]
    fn single_pick_text_is_the_choice() {
        let history = [assistant_text("Pick one.")];
        let text = input_text_of(&choice(false, false), &pick(&[1]), &history).unwrap();
        assert_eq!(text, "Option 1");
    }

    #[test]
    fn many_picks_text_lists_the_choices() {
        let history = [assistant_text("Pick some.")];
        let text = input_text_of(&choice(true, false), &pick(&[0, 2]), &history).unwrap();
        assert_eq!(text, "- Option 0\n- Option 2");
    }

    #[test]
    fn confirm_text_is_the_action() {
        let awaiting = talk();
        let Awaiting::Commit { action } = &awaiting else {
            unreachable!()
        };
        let history = [assistant_text("Shall I?")];
        let text = input_text_of(&awaiting, &Reply::Confirm, &history).unwrap();
        assert_eq!(text, action.to_string());
    }

    #[test]
    fn kickoff_text_is_the_stamp() {
        let text = input_text_of(&kickoff(), &Reply::Continue, &[]).unwrap();
        assert_eq!(text, "The party reaches the gate.");
    }

    #[test]
    fn kickoff_ignores_empty_messages() {
        let history = [Message::User { content: vec![] }];
        assert!(input_message(&kickoff(), &Reply::Continue, &history).is_ok());
    }

    #[test]
    fn recover_input_is_a_note() {
        let message = input_message(&recover(Awaiting::Message), &Reply::Continue, &[]).unwrap();
        assert!(matches!(&message, Message::User { content }
            if matches!(&content[..], [UserContent::Note { .. }])));
    }

    #[test]
    fn recover_text_holds_the_failure() {
        let text = input_text_of(&recover(Awaiting::Message), &Reply::Continue, &[]).unwrap();
        assert!(text.contains("Backend timed out"));
    }

    #[test]
    fn message_and_recover_accept_any_history() {
        let histories: [&[Message]; 3] = [
            &[],
            &[user_text("earlier")],
            &[user_text("earlier"), assistant_text("answer")],
        ];
        for history in histories {
            assert!(input_message(&Awaiting::Message, &message("hi"), history).is_ok());
            assert!(input_message(&recover(talk()), &Reply::Continue, history).is_ok());
        }
    }

    #[test]
    fn rejected_reply_is_an_input_error() {
        let history = [assistant_text("answer")];
        let cases = [
            (Awaiting::Message, Reply::Continue),
            (kickoff(), message("hi")),
            (choice(false, false), pick(&[0, 1])),
            (choice(false, false), message("hi")),
        ];
        for (awaiting, reply) in cases {
            let result = input_message(&awaiting, &reply, &history);
            assert!(
                matches!(result, Err(HarnessError::Input(_))),
                "{awaiting:?} with {reply:?}"
            );
        }
    }

    #[test]
    fn kickoff_with_history_is_an_input_error() {
        let history = [user_text("The party reaches the gate.")];
        let result = input_message(&kickoff(), &Reply::Continue, &history);
        assert!(matches!(result, Err(HarnessError::Input(_))));
    }

    #[test]
    fn choice_and_commit_need_a_closing_assistant_message() {
        let histories: [&[Message]; 3] = [
            &[],
            &[user_text("earlier")],
            &[assistant_text("answer"), user_text("stray")],
        ];
        for history in histories {
            let result = input_message(&choice(false, true), &pick(&[0]), history);
            assert!(matches!(result, Err(HarnessError::Input(_))), "{history:?}");
            let result = input_message(&talk(), &Reply::Confirm, history);
            assert!(matches!(result, Err(HarnessError::Input(_))), "{history:?}");
        }
    }

    #[test]
    fn closing_assistant_check_skips_empty_messages() {
        let history = [assistant_text("answer"), Message::User { content: vec![] }];
        assert!(input_message(&talk(), &Reply::Confirm, &history).is_ok());
    }
}
