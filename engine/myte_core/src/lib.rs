//! # Myte Core
//!
//! Central game engine structures and logic.
//! The key modules are [`campaign`] and [`command`]; [`Campaign`](campaign::Campaign) is a clone-able game state blob
//! and [`Command`](command::Command) implementors query or modify campaigns and can be called by DM or user.

pub mod campaign;

// Infrastructure
pub mod command;
pub mod crud;
pub mod field;
pub mod icons;
pub mod id;
pub mod table;

// Components
pub mod brief;
pub mod graph;
pub mod lore;
pub mod metadata;
pub mod rule;

// Views
pub mod document;
pub mod inspect;
pub mod search;
pub mod views;
