//! # Myte Core
//!
//! Central game engine structures and logic.
//! The key modules are [`campaign`] and [`command`]; [`Campaign`](campaign::Campaign) is a clone-able game state blob
//! and [`Command`](command::Command) implementors query or modify campaigns and can be called by DM or user.

pub mod brief;
pub mod campaign;
pub mod command;
pub mod crud;
pub mod directive;
pub mod field;
pub mod graph;
pub mod icons;
pub mod id;
pub mod lore;
pub mod meta;
pub mod rule;
pub mod schema;
pub mod table;
