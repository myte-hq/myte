//! # Myte Engine
//!
//! This page serves as high-level documentation of the engine project.
//! It is meant as a reference for implementing engine backends,
//! and as a place to update when the plans change, so that
//! design rationale does not end up as lost, only known by the codebase itself.
//!
//! The engine is intended to be controlled by another service - see the [`backend`] chapter.
//!
//! ## Motivation
//!
//! Myte exists because of classic text adventure games. When computers
//! were new, thousands of games let the player talk to the computer
//! through text parsing and deterministic logic. The genre has mostly
//! faded. Visual novels and web-based choose-your-own-adventure games
//! come closest to it today.
//!
//! LLM agents give this genre a new opening. One of the first games to
//! try was AI Dungeon, which ran on GPT-3. The model had little
//! capability and almost no memory. The result was a bad game but a
//! good experience. The looping, uncontrolled hallucination felt like
//! a lucid dream or a shared writing exercise. NovelAI later leaned
//! into this with a writing-oriented interface.
//!
//! Many tools of this kind now exist. Myte is one attempt among many.
//! The project has two goals: try something novel, and build a cozy
//! user experience that makes people prefer it.
//!
//! ### The technicals
//!
//! Myte differs from similar dungeon-master tools in one main way.
//! It keeps an old-school game state ([`Campaign`](myte_core::campaign::Campaign))
//! as the source of truth for the DM. The agent sees the game state in its
//! context and makes decisions from it. It uses specialized tools to
//! invoke commands that change the state in a controlled way.
//!
//! This gives the player more than a conversation with a forgetful,
//! fawning chatbot. The game state is a full game system that the
//! player and the DM can see and change. Through prompt gating and
//! instructions, the DM can validate player intent against the state.
//! The game sets a stable direction. The DM steers and invents
//! obstacles.
//!
//! The game state is also **separate from the play session presented to the users**.
//! It is the Campaign that is developed *during* a Session. This also
//! means when turns advance, the backend may take a snapshot of the state,
//! and store it along with the turn, so that the player can always
//! to back to earlier turns and check out how the game has progressed,
//! or even branch out and take stories a different way, directly from the web UI.
//!
//! This design puts an LLM in a control room with many levers, which
//! places much responsibility on the model. To manage this, each agent
//! gets a persona, and the persona limits the tools it can use.
//! Personas that talk to the player can invoke worker agents to modify
//! the campaign.
//!
//! ## For Rust newcomers
//!
//! These pages strive to avoid Rust jargon when possible. Myte is meant to be readable
//! by developers of many backgrounds.
//!
//! One Rust habit is worth knowing by name: Myte wraps simple values in new
//! named types (the *newtype pattern*), so domain concepts read almost like
//! natural language in code. This may look strange in the TypeScript bindings
//! where simple values can be nested in layers of wrappers, but also serves as
//! a peek (through doc-comments) into the developer intent.
//!
//! ---
//!
//! Two entry points for exploring the project:
//!
//! - Start at the [`campaign_model`] chapter for the core data shapes.
//! - Read the generated TypeScript types in `shared/engine`. They are what
//!   the node bindings and the frontend see.
//!
//! ## Crates
//! - [`myte_core`] - Campaign state, commands and game logic
//! - [`myte_dm`] - Conversation and campaign edits via LLM agents
//! - [`myte_node`](../myte_node/index.html) - DM Engine as a node plugin
//! - [`myte_tui`](../myte_tui/index.html) - DM Engine as a simple local TUI app

#![deny(rustdoc::broken_intra_doc_links)]

pub mod backend;
pub mod campaign_model;
pub mod edit_mode;
pub mod play_mode;
