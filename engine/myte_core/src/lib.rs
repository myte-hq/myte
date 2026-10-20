//! # Myte Core
//!
//! Central game engine structures and logic.
//! The key modules are [`campaign`] and [`command`]; [`Campaign`] is a clone-able game state blob
//! and [`Command`](command::Command) implementors query or modify campaigns and can be called by DM or user.
//!
//! # Campaign formats
//!
//! [`campaign`] holds the current campaign format, and only the current one. Old formats have no
//! Rust types. They exist only as JSON: saved campaigns, and one fixture file for each stable
//! format. A format change edits [`campaign`] in place.
//!
//! The [`Campaign`] struct carries a [`Version`] tag with the number [`campaign::VERSION`]. The
//! tag reads only that number, so a campaign of another format never loads by accident.
//!
//! Formats up to [`STABLE_VERSION`] are stable. A format above it is unstable and can change in
//! any commit. [`UNSTABLE`] tells if the current format is unstable, so that apps can warn that
//! saves can break. After a freeze, a change to the serde shape of [`campaign`] needs a new
//! number and a migration.
//!
//! The `migrate` module converts a stable format to the current one in two phases:
//!
//! 1. Shape steps work on JSON values. The step for format N gives the JSON of format N + 1. It
//!    adds fields, wraps values and adds empty tables, until the JSON fits [`Campaign`].
//! 2. Semantic steps work on the loaded [`Campaign`]. They fill new data from old data with the
//!    current engine code, for example edges that come from a world graph query.
//!
//! A semantic step uses the current types, so a later format change can break it. The compiler
//! then shows the step to rewrite. If a later format removes data that a step reads, that step
//! must run before the shape step that removes the data. Only that case needs typed old data.
//!
//! The fixture of each stable format is the contract. It must load through the migration and give
//! a valid current campaign. The loader and the fixtures are not built yet, because no format is
//! stable.
//!
//! The primitives below occur all through the campaign tree. A change to their serde shape needs
//! a shape step that finds each use. Make a new type instead:
//!
//! - [`Id`](id::Id), [`Table`](table::Table)
//! - [`TextField`](field::TextField), [`LineField`](field::LineField),
//!   [`NameField`](field::NameField)
//! - [`Relation`](link::Relation), [`OneToOne`](link::OneToOne), [`OneToMany`](link::OneToMany),
//!   [`Adjacency`](link::Adjacency)
//! - [`Version`]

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

// Campaign format
pub mod campaign;
mod migrate;
pub use campaign::Campaign;
pub use migrate::{STABLE_VERSION, UNSTABLE, Version};

// Simulation
pub mod sim;

// Reading
pub mod inspect;
pub mod search;
pub mod view;

/// Register all available commands; for populating a dynamic registry.
pub fn all_commands<T: command::Register>(reg: &mut T) {
    reg.register(inspect::Inspect);
    reg.register(search::Search);
    reg.register_group(campaign::commands);
}
