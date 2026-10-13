//! A cache for one value, with the key it was built for.
//!
//! The key must hold every input of the build: a missing input shows as stale content,
//! with no error. Debug builds check this from time to time, see [`Memo::get`](crate::memo::Memo::get).

/// How often a debug build builds a cached value again to check it, in cache hits.
#[cfg(debug_assertions)]
const AUDIT_EVERY: u32 = 16;

/// One cached value, with the key it was built for.
pub struct Memo<K, V> {
    slot: Option<(K, V)>,
    #[cfg(debug_assertions)]
    hits: u32,
}

impl<K, V> Default for Memo<K, V> {
    fn default() -> Self {
        Self {
            slot: None,
            #[cfg(debug_assertions)]
            hits: 0,
        }
    }
}

impl<K: PartialEq, V: PartialEq> Memo<K, V> {
    /// The value for `key`. Builds it again only when the key changed.
    ///
    /// In debug builds, the first hit and then each [`AUDIT_EVERY`]th hit builds the value
    /// again, and panics when it differs from the cached value: the key misses an input.
    pub fn get(&mut self, key: K, build: impl Fn() -> V) -> &V {
        match &self.slot {
            Some((old, _value)) if *old == key => {
                #[cfg(debug_assertions)]
                {
                    self.hits = self.hits.wrapping_add(1);
                    assert!(
                        self.hits % AUDIT_EVERY != 1 || build() == *_value,
                        "stale cache: a fresh {} differs from the cached one. Its key misses an input.",
                        std::any::type_name::<V>(),
                    );
                }
            }
            _ => self.slot = Some((key, build())),
        }
        let (_, value) = self.slot.as_ref().expect("the slot was filled above");
        value
    }
}
