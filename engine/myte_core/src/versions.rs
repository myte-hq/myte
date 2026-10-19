//! Campaign formats. Each format is a module that owns the types of its serde shape.
//! The crate root re-exports the current format as [`crate::campaign`].

mod tag;
pub mod v1;

pub use tag::Version;

/// The highest stable campaign format. A format above it is unstable: any commit can change
/// its shape, and saved campaigns of it can then fail to load. Increment this number when the
/// current format freezes, and never decrement it.
pub const STABLE_VERSION: u8 = 0;

/// True when the current format is above [`STABLE_VERSION`].
pub const UNSTABLE: bool = crate::campaign::VERSION > STABLE_VERSION;

#[allow(clippy::absurd_extreme_comparisons)]
const _: () = assert!(
    STABLE_VERSION <= crate::campaign::VERSION,
    "STABLE_VERSION is above the current campaign format"
);
