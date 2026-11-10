//! # Myte Core
//!
//! Central game engine structures and logic.
//! The key modules are [`campaign`] and [`command`]; [`Campaign`] is a clone-able game state blob
//! and [`Command`](command::Command) implementors query or modify campaigns and can be called by DM or user.
//!
//! See [campaign format](campaign#format) for format versions and migration.

// Framework
pub mod command;
pub mod crud;
pub mod entry;
pub mod primitives;
pub mod validate;

pub use primitives::{document, field, id, link, table, text};

// Campaign format definition and migration
pub mod campaign;
mod migrate;
pub use campaign::Campaign;
pub use migrate::{LoadError, STABLE_VERSION, UNSTABLE, Version};

// Campaign state simulation
pub mod sim;

// Reading and displaying the campaign
pub mod icons;
pub mod inspect;
pub mod search;
pub mod sight;
pub mod view;

/// Register all available commands; for populating a dynamic registry.
pub fn all_commands<T: command::Register>(reg: &mut T) {
    reg.register(inspect::Inspect::default());
    reg.register(search::Search::default());
    reg.register_group(campaign::commands);
}
