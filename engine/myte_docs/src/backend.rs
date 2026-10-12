//! # **Backend** - sessions and checkpoints
//!
//! The engine is intended to be controlled by a backend service
//! that configures, tracks session state, and handles the prompt stream.
//!
//! Two backends exist:
//! - The *real* HTTP backend, using frontend as its user interface.
//! - [`myte_tui`](../myte_tui/index.html) - a terminal-based minimalist session + game loop.
//!
//! The harness itself can only prompt. Prompting has a few different modes that change the master persona used:
//!
//! - [`PromptMode::Edit`](myte_dm::prompt::PromptMode::Edit): Lore Assistant (Edit mode)
//! - [`PromptMode::Discuss`](myte_dm::prompt::PromptMode::Discuss): Turn discussion / deciding player action (Play mode)
//! - [`PromptMode::Commit`](myte_dm::prompt::PromptMode::Commit): Turn resolution. DM rolls dice, commits consequence, narrates
//!
//! The engine expects the backend to host sessions of play centered around a campaign. Sessions
//! have one or more players. Each player occupies a seat, and a seat may act through any amount of
//! characters present in the campaign party. The campaign does not care about seats, turn ordering
//! or rounds; that is the backend's job. Terminology follows the [`vocab`](crate::vocab) chapter.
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
//! - The prompt loop. The backend builds each [`PromptInput`](myte_dm::prompt::PromptInput),
//!   harness gives back [`EventStream`](myte_dm::harness::EventStream). Drop the stream to cancel the
//!   prompt (and save tokens).
//! - Session storage. Intercept [`StreamEvent::End`](myte_dm::event::StreamEvent::End) to get
//!   [`PromptOutput`](myte_dm::prompt::PromptOutput), carrying everything the DM did and emitted, and use it to
//!   update session state: append new checkpoints, or run entire workflows in reaction to certain
//!   campaign events.
//! - The table view. The backend projects roster, initiative and turn position into every play
//!   mode prompt input, so agents can address turn order and tell PCs from NPCs. The view carries
//!   character ids only, is rebuilt per prompt, and stays out of edit mode prompts.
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
//! Build a [`PromptInput`](myte_dm::prompt::PromptInput) from the prompt mode derived from the
//! active checkpoint's mode, the active checkpoint's completed chat history, the active campaign
//! snapshot, and a fresh table view for play mode prompts. Pass only finished messages. The harness
//! never receives a partial stream transcript.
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
//! 3. On [`StreamEvent::End`](myte_dm::event::StreamEvent::End), drop the scratch fold and
//!    follow [Ending a round](#ending-a-round). The output is authoritative. The deltas exist for
//!    live display only.
//! 4. Support cancellation with a per-stream token. Ignore events that arrive after a cancel.
//!
//! Harness events carry game state:
//!
//! - [`HarnessEvent::Command`](myte_dm::event::HarnessEvent::Command) appends a
//!   [`CommandRecord`](myte_dm::round::CommandRecord) to the active checkpoint's command log.
//! - [`HarnessEvent::WorkerStart`](myte_dm::event::HarnessEvent::WorkerStart) and
//!   [`HarnessEvent::WorkerEnd`](myte_dm::event::HarnessEvent::WorkerEnd) maintain the worker tree: parent, name, title and
//!   prompt. A worker with no parent was spawned by the master. An agent pauses while a worker
//!   it spawned streams.
//!
//! ## Ending a round
//!
//! Every prompt stream that is not cancelled ends with one
//! [`StreamEvent::End`](myte_dm::event::StreamEvent::End). Failed and interrupted rounds end the
//! same way. The output carries a [`RoundEnd`](myte_dm::session::RoundEnd), and a completed
//! round carries at most one [`SessionOp`](myte_dm::session::SessionOp). The
//! [`myte_dm::session`] module defines both. This section defines how the backend applies them
//! to the session tree.
//!
//! Apply the output in this order:
//!
//! 1. Append the new messages and worker transcripts to the active checkpoint's chat.
//! 2. Apply the output campaign, when present, to the active checkpoint's overlay.
//! 3. Apply the round end.
//!
//! Apply each round end as follows:
//!
//! - **Completed, no op.** Keep the cursor. The user prompts again in the same checkpoint and mode.
//! - **Completed, Checkpoint.** Store the stamp on the active checkpoint. Append a child checkpoint
//!   in the same mode, seeded from the active campaign, with the stamp as its first chat message.
//!   Move the cursor to the child.
//! - **Completed, Choices.** Show the choices in place of the text input. Keep the text input only
//!   when `allow_text_input` is set. The selected choices become the next prompt message.
//! - **Failed.** Start a recovery round at once, with `PromptMode::Recover`, in the same
//!   checkpoint. Do not wait for the user. This is the only round the user does not confirm. Show
//!   the failure message in the chat. The backend decides when to stop retrying and wait for the
//!   user.
//! - **Interrupted.** Keep the cursor. The user prompts again. Never start a recovery round.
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
//! 1. Declaration ([`PromptMode::Discuss`](myte_dm::prompt::PromptMode::Discuss)): "here's the scene,
//!    here's your character, now what do you do?"
//! 2. Resolution ([`PromptMode::Commit`](myte_dm::prompt::PromptMode::Commit)): "OK, so you want to
//!    punch the guard, let me just roll a d20..."
//!
//! A checkpoint holds:
//!
//! - A `seed`: the campaign snapshot the checkpoint opened from.
//! - An `edited` overlay: the campaign changes accepted while this checkpoint is active.
//! - One chat history. Exactly one message crosses a checkpoint boundary: the stamp.
//!   A new checkpoint starts with the stamp as its first chat message. Everything else
//!   that changed between checkpoints travels through the campaign.
//! - A stamp, once a child checkpoint exists: the message that closed this checkpoint.
//! - In play mode: the seat attribution and an optional player action decision, used for turn
//!   resolution.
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
//! from seats that are not up next. Rounds are derived on read over the active path: one unbroken
//! pass through the initiative order, skipping edit-mode checkpoints, which act as a pause in the
//! turn order. A freeform session has neither initiative nor rounds: any seat may act, and each
//! checkpoint attributes to the acting seat. The [`vocab`](crate::vocab) chapter holds the exact
//! definitions.
//!
//! ## Open questions
//!
//! - NPC turns. The DM seat acts for NPCs and takes part in the initiative like any other seat.
//!   NPC turns need no new machinery. A [`CharacterAction`](myte_dm::acting::CharacterAction) accepts
//!   any character, so the backend asks the DM to pick NPC actions and commits them through
//!   [`PromptMode::Commit`](myte_dm::prompt::PromptMode::Commit). No reference backend drives this
//!   flow yet.
//! - The Play mode loop. [`PromptMode::Discuss`](myte_dm::prompt::PromptMode::Discuss) is meant to hand an agreed
//!   action back in [`PromptOutput`](myte_dm::prompt::PromptOutput), after which Commit resolves the turn. The
//!   engine does not populate that field yet, and no reference backend drives the flow.
