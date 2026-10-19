//! # Myte Core
//!
//! Central game engine structures and logic.
//! The key modules are [`campaign`] and [`command`]; [`Campaign`] is a clone-able game state blob
//! and [`Command`](command::Command) implementors query or modify campaigns and can be called by DM or user.

// Primitives
pub mod document;
pub mod field;
pub mod icons;
pub mod id;
pub mod link;
pub mod table;
pub mod text;
pub mod validate;

// Framework
pub mod command;
pub mod crud;
pub mod entry;

// Content
pub mod brief;
pub mod clock;
pub mod graph;
pub mod lore;
pub mod metadata;
pub mod rule;

// Campaign
pub mod campaign;
pub mod sim;

/// The current campaign format. All crates name the campaign through this path.
pub use campaign::Campaign;

// Reading
pub mod inspect;
pub mod search;
pub mod view;

/// Register all available commands; for populating a dynamic registry.
pub fn all_commands<T: command::Register>(reg: &mut T) {
    reg.register(inspect::Inspect);
    reg.register(search::Search);
    reg.register_group(brief::commands);
    reg.register_group(clock::commands);
    reg.register_group(rule::commands);
    reg.register_group(lore::commands);
    reg.register_group(graph::commands);
    reg.register_group(metadata::commands);
}
