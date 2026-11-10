//! # **Backend** - sessions and checkpoints
//!
//! The engine is intended to be controlled by a backend service
//! that configures, tracks session state, and handles the prompt stream.
//!
//! Two backends exist:
//! - The *real* HTTP backend, using frontend as its user interface.
//! - [`myte_tui`](../myte_tui/index.html) - a terminal-based minimalist session + game loop.
//!
//! The harness itself can only prompt. The engine picks the master persona from the game mode of
//! the active checkpoint and the stored `Awaiting` (see [`myte_dm::session`]):
//!
//! - Edit mode: Lore Master.
//! - Play mode, discussion: Action Master. Turn discussion, deciding the player action.
//! - Play mode, a confirmed `Awaiting::Commit`, `Awaiting::Resolve` or the World slot: Dungeon
//!   Master. Turn resolution. The DM commits consequences and narrates.
//!
//! The engine expects the backend to host sessions of play centered around a campaign. Sessions
//! have one or more players. Each player occupies a seat, and a seat may act through any amount of
//! characters present in the campaign party. The campaign does not care about seats, turn ordering
//! or initiative passes; that is the backend's job. Terminology follows the [`vocab`](crate::vocab) chapter.
//!
//! The [`myte_tui`](../myte_tui/index.html) crate is the reference backend. It is a work in
//! progress: where its code disagrees with this document, this document holds the intent.
//!
//! ## What the backend owns
//!
//! The backend is responsible for everything the engine does not decide:
//!
//! - Harness configuration: provider choice, base URL, API key and model ID.
//! - Template registration. The harness starts with an empty template registry. The backend must
//!   register every template at startup, while it still has sole ownership of the harness. Context
//!   rendering fails on a missing template. The reference walks a `templates/` directory; a web
//!   backend would source templates from a database instead.
//!   `docs/session.md` belongs to the backend: it tells master agents about the session tree,
//!   the user interface and the session JSON. The file in `templates/` describes the reference
//!   backend. Every other backend registers its own version.
//! - The prompt loop. The backend builds each [`PromptInput`](myte_dm::prompt::PromptInput),
//!   harness gives back [`EventStream`](myte_dm::harness::EventStream). Drop the stream to cancel the
//!   prompt (and save tokens).
//! - Session storage. Intercept [`StreamEvent::End`](myte_dm::event::StreamEvent::End) to get
//!   [`PromptOutput`](myte_dm::prompt::PromptOutput), carrying everything the DM did and emitted, and use it to
//!   update session state: append new checkpoints, or run entire workflows in reaction to certain
//!   campaign events.
//! - Session facts. The backend puts any JSON into the `session` field of each prompt input.
//!   Templates read it as `session`. The reference sends the checkpoint path, the branch position
//!   and the undone rounds. Facts that change every round change the context documents, which
//!   come before the chat in a request. This drops the prompt cache of the chat, so keep them stable.
//! - The table view. The backend projects roster, initiative and the active slot into a
//!   [`TableView`](myte_dm::table::TableView) in the `table` field of every play mode prompt
//!   input. The engine rejects a play prompt with no table. The view carries character ids
//!   only, is rebuilt per prompt, and stays out of edit mode prompts.
//! - Turn advancement. On [`SessionOp::EndTurn`](myte_dm::session::SessionOp::EndTurn), stamp
//!   and close the checkpoint, compute [`next_slot`](myte_dm::table::next_slot) and open a play
//!   child for that slot with a kickoff. A new play checkpoint after an edit pause resumes at
//!   the slot after the last play turn on the path.
//!
//! ## Multiple harnesses running at once
//!
//! In case the harness config or template list needs to drift per-session, it's completely fine
//! to keep multiple harness instances running, for example one per session.
//! For a barebones setup where every session uses same LLM provider etc, it's cheaper to keep
//! a single global harness instance running and use it for many sessions simultaneously.
//! The most "expensive" resource owned by the harness is the active LLM provider connection.
//!
//! ## Running a prompt
//!
//! Build a [`PromptInput`](myte_dm::prompt::PromptInput) from:
//!
//! - The game mode of the active checkpoint.
//! - The current `Awaiting` (see [The current Awaiting](#the-current-awaiting)).
//! - A `Reply` to that `Awaiting`: the user input, or `Continue` for a round the backend starts.
//! - The active checkpoint's completed chat history.
//! - The active campaign snapshot.
//! - The session facts, as JSON. Include a fresh table view in play mode prompts.
//!
//! Pass only finished messages. The harness never receives a partial stream transcript.
//! The engine rejects a reply that the `Awaiting` does not accept.
//!
//! Run at most one prompt per session at a time. Reject new input while a stream is live.
//!
//! The prompt stream ([`StreamEvent`](myte_dm::event::StreamEvent)) mixes provider events with harness
//! events. The consumption contract:
//!
//! 1. Run the stream detached from the UI. Pump events into the main event loop over a channel. A
//!    web backend may also forward events verbatim to clients: every event type is serde- and
//!    TS-compatible, and `shared/types` holds the generated typings.
//! 2. Fold delta events into scratch display state, once per agent. The master agent and each
//!    worker agent accumulate separately, distinguished by [`WorkerId`](myte_dm::tools::WorkerId).
//!    A tool result comes the moment its call resolves. Do not expect results in call order.
//! 3. On [`StreamEvent::End`](myte_dm::event::StreamEvent::End), drop the scratch fold and
//!    follow [Ending a round](#ending-a-round). The output is authoritative. The deltas exist for
//!    live display only.
//! 4. Support cancellation with a per-stream token. Ignore events that arrive after a cancel.
//!    Support an interrupt with the [`InterruptHandle`](myte_dm::harness::InterruptHandle) of
//!    the round. Unlike a cancel, keep reading after an interrupt: the stream still ends with `End`.
//!
//! Harness events carry game state:
//!
//! - [`HarnessEvent::Command`](myte_dm::event::HarnessEvent::Command) appends a
//!   [`CommandRecord`](myte_dm::round::CommandRecord) to the active checkpoint's command log.
//! - [`HarnessEvent::WorkerStart`](myte_dm::event::HarnessEvent::WorkerStart) and
//!   [`HarnessEvent::WorkerEnd`](myte_dm::event::HarnessEvent::WorkerEnd) maintain the worker tree: parent, name, title and
//!   prompt. A worker with no parent was spawned by the master. An agent pauses while a worker
//!   it spawned streams.
//! - [`HarnessEvent::AgentContext`](myte_dm::event::HarnessEvent::AgentContext) carries the
//!   rendered preamble and context docs of an agent, for debugging. The output carries them too.
//!
//! ## Ending a round
//!
//! Every prompt stream that is not cancelled ends with one
//! [`StreamEvent::End`](myte_dm::event::StreamEvent::End). Failed and interrupted rounds end the
//! same way. The engine folds each agent stream, so the output of a failed round holds the
//! transcript up to the failure. A tool call that resolved before the failure keeps its real
//! result, also when the stream never showed it. The output carries a [`RoundEnd`](myte_dm::session::RoundEnd)
//! and the next `Awaiting`.
//!
//! A round can also stop before its stream starts: `stream_prompt` returns an error. Then the
//! round did not happen. Store nothing, show the error, and keep the user input for a resend.
//! An [input error](myte_dm::harness::HarnessError::Input) means that the client sent a reply
//! that the `Awaiting` does not accept. A completed round carries at most one [`SessionOp`](myte_dm::session::SessionOp).
//! The [`myte_dm::session`] module defines all of them. This section defines how the backend
//! applies them to the session tree.
//!
//! Apply the output in this order:
//!
//! 1. Store the round as a node on the active checkpoint, with its `RoundEnd` and next `Awaiting`.
//! 2. Append the new messages and worker transcripts to the active checkpoint's chat.
//! 3. Apply the output campaign, when present, to the active checkpoint's overlay.
//! 4. Apply the session op, when present.
//! 5. Show the input that the next `Awaiting` asks for.
//!
//! Apply each session op as follows:
//!
//! - **Checkpoint.** The round node keeps its next `Awaiting`, which is `Nothing`. Lock the active
//!   checkpoint with the stamp of the op. Build the context from the chat of the active checkpoint
//!   with [`kickoff_context`](myte_dm::session::kickoff_context). Append a child checkpoint seeded
//!   from the active campaign, with an empty chat. Its initial `Awaiting` is a `Kickoff` with the
//!   context and the message of the op. Its author is
//!   `Author::Persona` with the `author` name of the op. Use the `game_mode` of the op, or the parent mode when it
//!   is `None`. Move the cursor to the child.
//! - **Choices.** Nothing to apply on the tree. The next `Awaiting` carries the choices.
//!
//! Show the input for each `Awaiting` as follows:
//!
//! - **Message.** A text input.
//! - **FollowUp.** A text input, after an interrupt. Show that the round was interrupted. The
//!   engine adds a note about the interrupt to the message.
//! - **Choice.** The choices and a text input. Typed text replaces the pick: send it as a
//!   `Message` reply.
//! - **Commit.** The proposed action with a confirm button. A message takes the turn back to
//!   discussion.
//! - **Kickoff.** Show the message, the context and a text input. Wait for the user. With an
//!   empty input, start the round with `Continue`. Typed text replaces the message: send it as a
//!   `Message` reply, and gray out the message while the input holds text.
//! - **Nothing.** No input: the checkpoint is locked. Show its stamp, and offer a branch.
//!   A stamped checkpoint with no children left is closed: offer undo as well.
//! - **Recover.** When `auto` is true, start a recovery round at once with `Continue`. When
//!   `auto` is false, wait for the user to start it. Show the failure message from the
//!   `RoundEnd`, but do not write it into the chat. The engine sets `auto` from the
//!   [failure cause](myte_dm::session::FailureCause) and the count of failed rounds in a row.
//!   A setup failure, such as rejected credentials, never retries on its own. The user can
//!   always undo or rewind.
//!
//! Never write user messages into the chat. The engine writes the one user message of each round.
//! See [the chat shape](myte_dm::session#the-chat-shape). That message can hold engine notes
//! ([`UserContent::Note`](myte_dm::message::UserContent::Note)) next to the text of the user.
//! Show a note apart from the user text: the user did not write it.
//!
//! An interrupted round gives `FollowUp`. Never start a recovery round after an interrupt.
//!
//! ### The current Awaiting
//!
//! Do not store the `Awaiting` as a separate checkpoint field. Derive it: the current `Awaiting`
//! is the next `Awaiting` of the last round node in the active checkpoint, or `Nothing` after a
//! lock. A node that is not a round or a lock, such as an import, does not change it. Undo
//! removes a node, so the previous `Awaiting` comes back with no extra state.
//!
//! A checkpoint with no nodes uses its initial `Awaiting`. The backend sets it:
//!
//! - Root checkpoint: `Message`, or `Kickoff` if the DM greets first.
//! - Child checkpoint, from a session op or by hand: `Kickoff`, with the context of the parent
//!   chat and the message of the op or the user. A mode switch is a child checkpoint too.
//!
//! See [checkpoints](myte_dm::session#checkpoints) for the stamp, the context and the message.
//!
//! A cancel drops the stream. The engine emits no `End`, and the backend commits nothing.
//! To stop a round and keep its results, interrupt it instead.
//!
//! ## The session tree
//!
//! **None of this is enforced by the engine**; it is a contract expected by what the engine provides;
//! the context templates given to the LLM may contain some of these assumptions, so it's important
//! to keep this reference up-to-date if a backend drifts with new features or different approaches.
//!
//! A session is a tree of checkpoints. The tree starts at a single root checkpoint, and a cursor
//! marks the active checkpoint. Each checkpoint locks a game mode at creation. Mode never flips
//! inside a live checkpoint. A mode flip appends a child checkpoint. Edit mode checkpoints modify
//! the campaign without simulating gameplay. Play mode checkpoints record turns, exactly one seat
//! per checkpoint, following a DnD like pattern of:
//! 1. Declaration (discussion with the action master): "here's the scene,
//!    here's your character, now what do you do?"
//! 2. Resolution (`Awaiting::Commit`, confirmed by the user, run by the dungeon master): "OK, so
//!    you want to punch the guard, let me just roll a d20..."
//!
//! A checkpoint holds:
//!
//! - A `seed`: the campaign snapshot the checkpoint opened from.
//! - An `edited` overlay: the campaign changes accepted while this checkpoint is active.
//! - One chat history. Only the kickoff crosses a checkpoint boundary: the context from the
//!   parent chat and the message. Everything else that changed between checkpoints travels
//!   through the campaign.
//! - In play mode: the seat attribution.
//! - Round nodes: one per finished round, each with its `RoundEnd` and next `Awaiting`.
//! - Import nodes, optional: a campaign that the user loaded from outside the session. It
//!   replaces the active campaign, and undo removes it like any other node.
//! - A lock with a stamp, after the checkpoint gets its first child. The stamp labels the
//!   checkpoint in the tree. A checkpoint with children is locked: it takes no more rounds, and
//!   undo cannot remove the lock. That keeps each child true to its parent. Further children
//!   are branches with the same stamp and context. Derive the lock from the children, and do
//!   not store it.
//!
//!   The user can delete a checkpoint with no children. A cursor on it moves to the parent.
//!   When the parent has no children left, it unlocks but stays closed: it ends with the lock
//!   node and awaits `Nothing`. Undo removes the lock node and does not put it on the redo
//!   stack. Then the nodes that undo removed before the lock can come back with redo. A
//!   delete of the root checkpoint deletes the session.
//! - An initial `Awaiting`, used while the checkpoint has no nodes. For a child, it is the kickoff.
//! - A command log: a user-inspectable record of every campaign command the DM ran in this
//!   checkpoint.
//!
//! The active campaign is the `edited` overlay when present, otherwise the `seed`. Discarding the
//! overlay rewinds the edits made in the current checkpoint.
//!
//! Appending a child checkpoint is the single mechanism behind mode switches, turn advancement and
//! player rotation. The child's seed is its parent's outcome. Rewind moves the cursor to an
//! ancestor and appends a new child there. The abandoned descendants survive as a branch. The tree
//! representation is a backend choice, as long as the cursor survives persistence.
//!
//! A structured session keeps an initiative: an enforced seat order. The backend rejects prompts
//! from seats that are not up next. Initiative passes are derived on read over the active path: one unbroken
//! pass through the initiative order, skipping edit-mode checkpoints, which act as a pause in the
//! turn order. A freeform session has neither initiative nor initiative passes: any seat may act, and each
//! checkpoint attributes to the acting seat. The [`vocab`](crate::vocab) chapter holds the exact
//! definitions.
//!
//! ## Settled
//!
//! - NPC turns. The DM seat plays the World slot, after the seat links of each pass. The
//!   Dungeon Master resolves the NPCs and the companions there and logs them with `log_event`.
//! - The play mode loop. The Action Master sets [`SessionOp::Propose`](myte_dm::session::SessionOp::Propose),
//!   which gives `Awaiting::Commit`. The confirm starts the `Resolve` phase, see
//!   [turns](myte_dm::session#turns).
//! - Turn advancement. The Dungeon Master sets `EndTurn`. The backend picks the next slot.
//!
//! Also settled: a *round* means one prompt run, in the engine and in this chapter. The game
//! term for one pass through the initiative is *initiative pass*, see [`vocab`](crate::vocab).
