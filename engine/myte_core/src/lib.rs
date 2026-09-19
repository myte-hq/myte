//! # Myte Core
//!
//! Central game engine structures and logic.
//! The key modules are [`campaign`] and [`command`]; [`Campaign`](campaign::Campaign) is a clone-able game state blob
//! and [`Command`](command::Command) implementors query or modify campaigns and can be called by DM or user.

/// Utilities for producing markdown "briefs" from campaign structures.
pub mod brief;
/// Self-contained game state snapshot.
pub mod campaign;
/// Functions that modify campaigns.
pub mod command;
/// Utilities to edit campaign data.
pub mod crud;
/// Data field types for campaign structures.
pub mod field;
/// Links lorebook entries together in link tables.
pub mod graph;
/// Icon (emoji) helpers for user-facing messages.
pub mod icons;
/// Identifier for lore registry entries.
pub mod id;
/// Lorebook and its content types; the backing "database" for user-authored worldbuilding.
pub mod lore;
/// Campaign metadata to set genre, rules, voice etc.
pub mod meta;
/// Table structure used for content tables.
pub mod table;
