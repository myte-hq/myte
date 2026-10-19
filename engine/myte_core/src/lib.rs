//! # Myte Core
//!
//! Central game engine structures and logic.
//! The key modules are [`campaign`] and [`command`]; [`Campaign`] is a clone-able game state blob
//! and [`Command`](command::Command) implementors query or modify campaigns and can be called by DM or user.
//!
//! # Campaign formats
//!
//! Each stable campaign format is a module in `versions`, for example `versions::v1`. The format
//! module owns every type of its serde shape: the [`Campaign`] struct, the content modules, and
//! sum types such as [`LoreId`](campaign::lore::LoreId) and
//! [`Holder`](campaign::graph::placement::Holder). Code inside a format module names its
//! siblings by the full format path, `crate::versions::v1::lore`, never through [`campaign`].
//!
//! [`campaign`] re-exports the current format. All other code, in this crate and in others,
//! names campaign types through it. A new format starts as a copy of the current one. The switch
//! is the one `pub use` line below, and the compiler errors show each call site to change.
//!
//! Each format carries a [`Version`] tag. A format reads only its own tag, so a file of an older
//! format fails to load until a migration converts it.
//!
//! Formats up to [`STABLE_VERSION`] are stable: their serde shape never changes, and a migration
//! reads them. A format above it is unstable and can change in any commit. [`UNSTABLE`] tells if
//! the current format is unstable, so that apps can warn that saves can break.
//!
//! The primitives below are shared by all formats. Their serde shape is frozen:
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

// Campaign formats
mod versions;
pub use versions::{STABLE_VERSION, UNSTABLE, Version};

pub use campaign::Campaign;
/// The current campaign format.
pub use versions::v1 as campaign;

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
