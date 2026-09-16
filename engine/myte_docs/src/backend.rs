//! # **Backend** - sessions and turns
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
//! The engine expects the backend to host "Sessions" of play centered around a campaign. Sessions
//! can have one or more players; each player can control any amount of characters that are present in the campaign party. The campaign does not care about character turn ordering or rounds; that is the backend's job.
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
//!   update session state; begin new turns, or run entire workflows in reaction to certain campaign events.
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
//! Build a [`PromptInput`](myte_dm::prompt::PromptInput) from three parts: the
//! [`PromptMode`](myte_dm::prompt::PromptMode) derived from the active turn's mode, the active turn's
//! completed chat history, and the active campaign snapshot. Pass only finished messages. The
//! engine never receives a partial stream transcript.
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
//!    the [`PromptOutput`](myte_dm::prompt::PromptOutput) messages and worker transcripts to the turn history.
//!    Apply the output campaign, when present, through the turn rules above. The output is
//!    authoritative. The deltas exist for live display only.
//! 4. Support cancellation with a per-stream token. Ignore events that arrive after a cancel.
//!
//! Engine events carry game state:
//!
//! - [`EngineEvent::Command`](myte_dm::engine::EngineEvent::Command) appends a
//!   [`CommandLogEntry`](myte_dm::prompt::CommandLogEntry) to the active turn's command log.
//! - [`EngineEvent::WorkerStart`](myte_dm::engine::EngineEvent::WorkerStart) and
//!   [`EngineEvent::WorkerEnd`](myte_dm::engine::EngineEvent::WorkerEnd) maintain the worker tree: parent, name, title and
//!   prompt. A worker with no parent belongs to the master agent. An agent pauses while a worker
//!   it spawned streams.
//!
//! ## The session tree
//!
//! **None of this is enforced by the engine**; it is a contract expected by what the engine provides;
//! the context templates given to the LLM may contain some of these assumptions, so it's important
//! to keep this reference up-to-date if a backend drifts with new features or different approaches.
//!
//! A session is a tree of turns. The tree starts at a single root turn, and a cursor marks the
//! active turn. Each turn carries a game mode, fixed at creation. Mode never flips inside a live
//! turn. A mode flip appends a child turn. Edit mode turns modify the campaign without
//! simulating gameplay, while Play mode turns follow a DnD like pattern of:
//! 1. Discussion: "here's the scene, here's your character, now what do you do?"
//! 2. Resolution: "OK, so you want to punch the guard, let me just roll a d20..."
//!
//! A turn holds:
//!
//! - A `seed`: the campaign snapshot the turn started from.
//! - An `edited` overlay: the campaign changes accepted while this turn is current.
//! - Chat history. History never crosses a turn boundary. A new turn starts
//!   with an empty chat. What changed between turns travels through the campaign, not through the
//!   conversation.
//! - An optional player action decision, used for turn resolution in Play mode.
//! - A command log: a user-inspectable record of every campaign command the DM ran in this turn.
//!
//! The active campaign is the `edited` overlay when present, otherwise the `seed`. Discarding the
//! overlay rewinds the edits made in the current turn.
//!
//! Appending a child turn is the single mechanism behind mode switches, play advancement and
//! player rotation. The child seeds from its parent's outcome. Rewind moves the cursor to an
//! ancestor and appends a new child there. The abandoned descendants survive as a branch. The tree
//! representation is a backend choice, as long as the cursor survives persistence.
//!
//! ## Open questions
//!
//! - Rounds. Multiplayer play needs turn order: one turn per seat along the active path, plus a DM
//!   turn for NPCs. NPC turns need no new machinery. A [`CharacterAction`](myte_dm::acting::CharacterAction) accepts
//!   any character, so the backend asks the DM to pick NPC actions and commits them through
//!   [`PromptMode::Commit`](myte_dm::prompt::PromptMode::Commit). Round grouping stays a derived, per-path concept and
//!   has no spec yet.
//! - The Play mode loop. [`PromptMode::Discuss`](myte_dm::prompt::PromptMode::Discuss) is meant to hand an agreed
//!   action back in [`PromptOutput`](myte_dm::prompt::PromptOutput), after which Commit resolves the turn. The
//!   engine does not populate that field yet, and no reference backend drives the flow.
//! - Error modeling. [`PromptEvent::Error`](myte_dm::prompt::PromptEvent::Error) has no
//!   [`Message`](myte_dm::message::Message) variant, so a failure cannot enter chat history. What a backend
//!   persists on failure is undecided.
