//! **Engine vocabulary** - what each word means, definitively
//!
//! Harness words name types in [`myte_dm`]. Campaign words name parts of one
//! clone-able state blob. Session words name the backend contract: the engine
//! defines no types for them, and the [`backend`](crate::backend) chapter owns
//! their rules. Terms for planned but unbuilt machinery say so.
//!
//! # Harness
//!
//! The [`Harness`](myte_dm::harness::Harness) holds persistent state:
//! configuration, a connection to an LLM provider, a command registry and a
//! template cache. One harness may serve many sessions. It does not care which
//! session a prompt belongs to.
//!
//! ## Prompt
//!
//! The act of prompting the harness's agent once. As data, a prompt is the full
//! agent round that one [`PromptInput`](myte_dm::prompt::PromptInput) starts:
//! every LLM call, tool call and worker run, bounded by the
//! [`End`](myte_dm::event::StreamEvent::End) event, which carries the
//! authoritative output.
//!
//! ## Prompt stream
//!
//! The live view of a prompt: a sequence of
//! [`StreamEvent`](myte_dm::event::StreamEvent) values mixing
//! agent events, tagged with the emitting agent, and harness events. Delta
//! events exist for display only. The `End` event is authoritative.
//!
//! ## Table view
//!
//! A [`TableView`](myte_dm::table::TableView): a per-prompt projection of session state, built
//! by the backend and sent in the `table` field of a prompt input: the seat links in
//! initiative order, and the active [slot](#slot). Templates read it as `table`.
//! Every mode gets it, but only play prompts have a slot. v1 has structured sessions only.
//!
//! ## Slot
//!
//! Whose turn a play checkpoint holds: a seat link, or the World. The World slot is the DM
//! seat: the Dungeon Master plays NPCs, companions and the world there.
//!
//! The table view carries references, such as character ids, never world data.
//! It is rebuilt from scratch on every prompt. This keeps the campaign blind:
//! session facts ride the prompt pipeline and never enter the campaign.
//!
//! ## Persona
//!
//! A [`Persona`](myte_dm::persona::Persona) decides which agent answers a
//! prompt: preamble, context documents, tools, the worker personas it may
//! delegate to, and a cap on agent loop turns. Personas are built per prompt
//! and rendered against the campaign. A delegating persona renders on the
//! harness's master model.
//!
//! ## Master
//!
//! The root agent of a prompt, built from the persona the
//! game mode and the `Awaiting` pick (see [`myte_dm::session`]). The master answers the
//! user directly and may delegate work to workers.
//!
//! ## Worker
//!
//! A nested prompt: an agent run of a given persona, started by a tool call
//! from its parent. The parent is the master or another worker, so delegation
//! is recursive. Stream events carry a [`WorkerId`](myte_dm::tools::WorkerId),
//! so consumers fold each agent's output on its own.
//!
//! ## Round end
//!
//! How a round ended: completed, failed or interrupted, carried in the `End`
//! output. The engine sets it. See [`myte_dm::session`].
//!
//! ## Session op
//!
//! A request from the master agent to change the session, set through a
//! session tool. A completed round carries at most one. The last op set wins.
//! The backend applies it. See [`myte_dm::session`].
//!
//! ## Awaiting
//!
//! What the next prompt accepts: a message, a choice, a commit
//! confirmation, a kickoff, a recovery, or nothing on a locked checkpoint.
//! The engine computes it at the end of
//! each round. The backend stores it on the round node and sends it back with
//! the next prompt input. See [`myte_dm::session::Awaiting`].
//!
//! ## Reply
//!
//! The answer to an awaiting, sent in the prompt input. A message reply is the
//! manual override: every awaiting that the user answers accepts it.
//! See [`myte_dm::session::Reply`].
//!
//! ## Kickoff
//!
//! A round that the engine starts with no user reply. The input of this round is
//! one engine note with two parts: a context that the engine builds, and an
//! optional message that the caller writes. The first round of a child checkpoint
//! is a kickoff: its context is the last assistant text of the parent chat.
//! The user starts it as is, or writes a message that replaces the message of the caller.
//!
//! # Campaign
//!
//! *"What the world knows."*
//!
//! The [`Campaign`](myte_core::Campaign) is the image of the ongoing
//! story world. It is blind to session concerns: no players, seats or turn
//! order. Stored, a campaign serves as a resume point for a new session.
//!
//! ## Brief
//!
//! [`Brief`](myte_core::campaign::brief::Brief) hold campaign-level
//! direction and tone: title, premise, genre, voice. A singleton, exactly one
//! per campaign.
//!
//! ## House rules
//!
//! The rules table holds [`HouseRule`](myte_core::campaign::rule::HouseRule) entries:
//! rules beyond the base ruleset that the DM and players uphold.
//!
//! ## Lorebook
//!
//! The [`Lorebook`](myte_core::campaign::lore::Lorebook) holds the tables of authored
//! world content: regions, locations, characters, items. It is the campaign's
//! database.
//!
//! ## World graph
//!
//! The [`WorldGraph`](myte_core::campaign::graph::WorldGraph) holds link tables between
//! lore entries. It keeps relationships out of the lore tables and resolves
//! the expanded view of a scene.
//!
//! ## Metadata
//!
//! [`Metadata`](myte_core::campaign::metadata::Metadata) holds structured fields attached to
//! lore entries, validated against a per-lore-kind schema.
//!
//! ## Story
//!
//! The DM-written narrative memory of the campaign: `Campaign::story` holds the closed
//! [scenes](myte_core::campaign::story::SceneRecord) with their public summaries and logs.
//! Chapters are markers: a scene can open a chapter, which runs until the next scene that
//! opens one. The Dungeon Master writes the log during turn resolution through commands.
//! The story lives in the campaign, so each checkpoint seed carries it. Session facts reach
//! agents separately, through the table view.
//!
//! ## Chronicle
//!
//! Every [log entry](myte_core::campaign::story::LogEntry) in order: closed scenes first,
//! then the open scene. Derived by `Campaign::chronicle`, never stored twice. Contrast with
//! the command log: the chronicle says what happened in the fiction, the command log says
//! what the harness did.
//!
//! # Session
//!
//! *"What the table knows."*
//!
//! An ongoing campaign shared between players. The backend owns all session
//! state: a tree of checkpoints, a cursor into that tree, and a roster of
//! seats.
//!
//! ## Checkpoint
//!
//! The session tree node. A checkpoint locks its game mode at creation (edit
//! or play) and holds one chat history, a seed, an edited overlay and a
//! command log. In play mode it also carries a seat attribution and an action.
//! Every checkpoint is a valid rewind and branch point. A closed turn or a
//! mode flip appends a child checkpoint.
//!
//! ## Stamp
//!
//! The label that locks a checkpoint when it gets its first child. It stays on
//! that checkpoint and does not go to the child. The user writes it for a
//! manual checkpoint. A master agent writes it through a session tool.
//! When the last child goes, the stamp stays until undo removes it.
//!
//! ## Seed
//!
//! The campaign snapshot a checkpoint opened from: the outcome of its parent.
//!
//! ## Edited overlay
//!
//! The campaign changes accepted while a checkpoint is active. The active
//! campaign is the edited overlay when present, otherwise the seed. Discarding
//! the overlay rewinds the checkpoint's own edits.
//!
//! ## Cursor
//!
//! The pointer to the active checkpoint. Rewind moves the cursor to an
//! ancestor and appends a new child there. Abandoned descendants survive as a
//! branch.
//!
//! ## Command log
//!
//! A checkpoint's user-inspectable record of every campaign command the harness
//! ran, stored as [`CommandRecord`](myte_dm::round::CommandRecord) values.
//!
//! ## Seat
//!
//! A participant slot for exactly one player, or for the DM. A seat owns links
//! to the party members it acts through. Each link gets its own slot in a pass. The DM seat
//! plays the World slot.
//!
//! ## Turn
//!
//! The play-mode role of a checkpoint: one slot's declaration
//! (discussion with the action master) followed by resolution (a confirmed
//! `Awaiting::Commit`, run by the dungeon master in the `Resolve` phase), recorded on that
//! checkpoint. The World slot has no declaration phase. Strictly one checkpoint per turn.
//!
//! ## Initiative
//!
//! The enforced seat order of a structured session. The backend rejects
//! prompts from seats that are not up next. Absent in freeform sessions.
//!
//! ## Initiative pass
//!
//! Structured sessions only. Each on-screen seat link in initiative order, then World.
//! One unbroken pass through the initiative order,
//! measured over play-mode checkpoints along the active path. Derived on read
//! against the current initiative, never stored. Edit-mode checkpoints are
//! skipped: they act as a pause in the turn order. Freeform sessions have no
//! initiative passes.
//!
//! **Naming.** The harness says *round* for one prompt run (`RoundState`,
//! `RoundLedger`, `RoundEnd`, see [`myte_dm::session`]). The game term is
//! *initiative pass*, so the two never clash.
//!
//! ## Rotation policy
//!
//! The session setting that picks structured or freeform time. Structured:
//! the initiative decides who acts next, and the backend enforces it.
//! Freeform: any seat may act, and the checkpoint attributes to the acting
//! seat.
