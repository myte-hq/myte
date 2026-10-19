//! Stable campaign formats. Each format is a module that owns the types of its serde shape.
//! The crate root re-exports the current format as [`crate::campaign`].

mod tag;
pub mod v1;

pub use tag::Version;
