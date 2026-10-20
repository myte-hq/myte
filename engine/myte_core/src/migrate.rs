//! Migration of stored campaigns to the current format.
//! See [campaign formats](crate#campaign-formats) for the two migration phases.

mod tag;

pub use tag::Version;

/// The highest stable campaign format. A format above it is unstable: any commit can change
/// its shape, and saved campaigns of it can then fail to load. When the current format freezes,
/// set this number to [`crate::campaign::VERSION`] and add a fixture. Never decrement it.
pub const STABLE_VERSION: u8 = 0;

/// True when the current format is above [`STABLE_VERSION`].
pub const UNSTABLE: bool = crate::campaign::VERSION > STABLE_VERSION;

#[allow(clippy::absurd_extreme_comparisons)]
const _: () = assert!(
    STABLE_VERSION <= crate::campaign::VERSION,
    "STABLE_VERSION is above the current campaign format"
);
