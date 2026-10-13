/// One cached value, with the key it was built for.
pub struct Memo<K, V> {
    slot: Option<(K, V)>,
}

impl<K, V> Default for Memo<K, V> {
    fn default() -> Self {
        Self { slot: None }
    }
}

impl<K: PartialEq, V> Memo<K, V> {
    /// The value for `key`. Builds it again only when the key changed.
    pub fn get(&mut self, key: K, build: impl FnOnce() -> V) -> &V {
        if self.slot.as_ref().is_none_or(|(old, _)| *old != key) {
            self.slot = Some((key, build()));
        }
        let (_, value) = self.slot.as_ref().expect("the slot was filled above");
        value
    }
}
