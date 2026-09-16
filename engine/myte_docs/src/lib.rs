//! # Myte Engine
//!
//! This page serves as high-level documentation of the engine project.
//! It is meant as a reference for implementing engine backends,
//! and as a place to update when the plans change, so that
//! design rationale does not end up as lost, only known by the codebase itself.
//!
//! The engine is intended to be controlled by another service - see the [`backend`] chapter.
//!
//! ## For Rust newcomers
//!
//! These pages avoid Rust jargon on purpose. Myte is meant to be readable
//! by developers of many backgrounds.
//!
//! One Rust habit is worth knowing by name: Myte wraps simple values in new
//! named types (the *newtype pattern*), so domain concepts read almost like
//! natural language in code. The jargon stays inside the type. The prose
//! around it does not need it.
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
