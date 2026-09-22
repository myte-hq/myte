//! # **Backend** - sessions and checkpoints
//!
//! The engine is intended to be controlled by a backend service
//! that configures, tracks session state, and handles the prompt stream.
//!
//! Two backends exist:
//! - The *real* HTTP backend, using frontend as its user interface.
//! - [`myte_tui`](../myte_tui/index.html) - a terminal-based minimalist session + game loop.
//!
//! The engine itself can only prompt. Prompting has a few different modes that change the master persona used:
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
//! - Engine configuration: provider choice, base URL, API key and model ID.
//! - Template registration. The engine starts with an empty template registry. The backend must
//!   register every template at startup, while it still has sole ownership of the engine. Context
//!   rendering fails on a missing template. The reference walks a `templates/` directory; a web
//!   backend would source templates from a database instead.
//! - The prompt loop. The backend builds each [`PromptInput`](myte_dm::prompt::PromptInput),
//!   engine gives back [`EnginePromptStream`](myte_dm::engine::EnginePromptStream). Drop the stream to cancel the
//!   prompt (and save tokens).
//! - Session storage. Intercept [`EnginePromptEvent::End`](myte_dm::engine::EnginePromptEvent::End) to get
//!   [`PromptOutput`](myte_dm::prompt::PromptOutput), carrying everything the DM did and emitted, and use it to
//!   update session state: append new checkpoints, or run entire workflows in reaction to certain
//!   campaign events.
//! - The table view. The backend projects roster, initiative and turn position into every play
//!   mode prompt input, so agents can address turn order and tell PCs from NPCs. The view carries
//!   character ids only, is rebuilt per prompt, and stays out of edit mode prompts.
//!
//! ## Multiple engines running at once
//!
//! In case the engine config or template list needs to drift per-session, it's completely fine
//! to keep multiple Engine instances running, for example one per session.
//! For a barebones setup where every session uses same LLM provider etc, it's cheaper to keep
//! a single global Engine instance running and use it for many sessions simultaneously.
//! The most "expensive" resource owned by the Engine is the active LLM provider connection.
//!
//! ## Running a prompt
//!
//! Build a [`PromptInput`](myte_dm::prompt::PromptInput) from the prompt mode derived from the
//! active checkpoint's mode, the active checkpoint's completed chat history, the active campaign
//! snapshot, and a fresh table view for play mode prompts. Pass only finished messages. The engine
//! never receives a partial stream transcript.
//!
//! Run at most one prompt per session at a time. Reject new input while a stream is live.
//!
//! The prompt stream ([`EnginePromptEvent`](myte_dm::engine::EnginePromptEvent)) mixes provider events with engine
//! events. The consumption contract:
//!
//! 1. Run the stream detached from the UI. Pump events into the main event loop over a channel. A
//!    web backend may also forward events verbatim to clients: every event type is serde- and
//!    TS-compatible, and `shared/engine` holds the generated typings.
//! 2. Fold delta events into scratch display state, once per agent. The master agent and each
//!    worker agent accumulate separately, distinguished by [`WorkerId`](myte_dm::tools::WorkerId).
//! 3. On [`EnginePromptEvent::End`](myte_dm::engine::EnginePromptEvent::End), drop the scratch fold. Append
//!    the [`PromptOutput`](myte_dm::prompt::PromptOutput) messages and worker transcripts to the active
//!    checkpoint's chat. Apply the output campaign, when present, following the session tree rules
//!    below. The output is authoritative. The deltas exist for live display only.
//! 4. Support cancellation with a per-stream token. Ignore events that arrive after a cancel.
//!
//! Engine events carry game state:
//!
//! - [`EngineEvent::Command`](myte_dm::engine::EngineEvent::Command) appends a
//!   [`CommandLogEntry`](myte_dm::prompt::CommandLogEntry) to the active checkpoint's command log.
//! - [`EngineEvent::WorkerStart`](myte_dm::engine::EngineEvent::WorkerStart) and
//!   [`EngineEvent::WorkerEnd`](myte_dm::engine::EngineEvent::WorkerEnd) maintain the worker tree: parent, name, title and
//!   prompt. A worker with no parent was spawned by the master. An agent pauses while a worker
//!   it spawned streams.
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
//! - One chat history. History never crosses a checkpoint boundary. A new checkpoint starts
//!   with an empty chat. What changed between checkpoints travels through the campaign, not through
//!   the conversation.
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
//! - Error modeling. [`PromptEvent::Error`](myte_dm::prompt::PromptEvent::Error) has no
//!   [`Message`](myte_dm::message::Message) variant, so a failure cannot enter chat history. What a backend
//!   persists on failure is undecided.
