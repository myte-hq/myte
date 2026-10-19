//! Version tag of a stable campaign format.
//!
//! **Serde shape frozen.** A [`Version<N>`] is the JSON number `N`. It reads only `N`, so a
//! campaign of one format never loads as another format.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Version<const N: u8>;

impl<const N: u8> Version<N> {
    pub const NUMBER: u8 = N;
}

impl<const N: u8> fmt::Debug for Version<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Version({N})")
    }
}

impl<const N: u8> Serialize for Version<N> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(N)
    }
}

impl<'de, const N: u8> Deserialize<'de> for Version<N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match u8::deserialize(deserializer)? {
            n if n == N => Ok(Version),
            n => Err(de::Error::custom(format_args!(
                "campaign format version {n}, expected {N}"
            ))),
        }
    }
}
