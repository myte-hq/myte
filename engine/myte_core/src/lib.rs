//! # Myte Core
//!
//! This crate takes care of central game engine structures and logic.
//! The key modules are campaign and command; `Campaign` is a clone-able game state blob
//! and `Command` implementors query or modify `Campaign`s and can be called by DM or user.
//!
//! ## Other crates
//!
//! Use the sidebar to navigate between crates in the myte project.
//!
//! - [myte_dm](../myte_dm/index.html) - Game-play and campaign edits via LLM agent harness
//! - [myte_node](../myte_node/index.html) - DM Harness as a node plugin
//! - [myte_tui](../myte_tui/index.html) - DM Harness as a simple local TUI app

/// Utilities for producing markdown "briefs" from campaign structures.
pub mod brief;
/// Self-contained game state snapshot
pub mod campaign;
/// Functions that modify campaigns
pub mod command;
/// Utilities for working with data fields in campaign structures.
pub mod field;
/// Icon (emoji) helpers for user-facing messages.
pub mod icons;
/// Identifier for lore registry entries
pub mod id;
/// Lorebook; the backing "database" for user-authored worldbuilding
pub mod lore;
/// Campaign metadata to set genre, rules, voice etc.
pub mod meta;
/// Represents the ongoing tale in play mode taking place in a campaign
pub mod story;
