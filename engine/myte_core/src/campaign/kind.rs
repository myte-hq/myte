use std::fmt::Display;
use std::marker::PhantomData;

use crate::campaign::Entry;

/// Zero size helper for picking casing and form of a kind name.
pub struct KindName<T, U, V> {
    entry: PhantomData<T>,
    casing: PhantomData<U>,
    form: PhantomData<V>,
}

impl<T, U, V> KindName<T, U, V> {
    /// Create a new kind name formatter; starts as lowercase and singular.
    pub fn new() -> Self {
        Self {
            entry: PhantomData,
            casing: PhantomData,
            form: PhantomData,
        }
    }
}

impl<T, U, V> Default for KindName<T, U, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T, U> KindName<T, Lowercase, U> {
    /// Switch to title case: `character` becomes `Character`.
    pub fn title_case(self) -> KindName<T, TitleCase, U> {
        let Self {
            entry,
            casing: _,
            form,
        } = self;

        KindName {
            entry,
            casing: PhantomData,
            form,
        }
    }
}

impl<T, U> KindName<T, U, Singular> {
    /// Switch to plural form: `character` becomes `characters`.
    pub fn plural(self) -> KindName<T, U, Plural> {
        let Self {
            entry,
            casing,
            form: _,
        } = self;

        KindName {
            entry,
            casing,
            form: PhantomData,
        }
    }
}

trait Casing {
    const TITLE: bool;
}
trait Number {
    const PLURAL: bool;
}

impl Casing for Lowercase {
    const TITLE: bool = false;
}
impl Casing for TitleCase {
    const TITLE: bool = true;
}
impl Number for Singular {
    const PLURAL: bool = false;
}
impl Number for Plural {
    const PLURAL: bool = true;
}

impl<T: Entry, C: Casing, N: Number> Display for KindName<T, C, N> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let base = if N::PLURAL { T::PLURAL } else { T::SINGULAR };
        if C::TITLE {
            let mut s = base.to_string();
            if let Some(c) = s.get_mut(0..1) {
                c.make_ascii_uppercase();
            }
            write!(f, "{s}")
        } else {
            write!(f, "{base}")
        }
    }
}

/// Casing marker for [`Kind`]: renders the entry kind name in lowercase.
pub struct Lowercase;
/// Casing marker for [`Kind`]: renders the entry kind name in title case.
pub struct TitleCase;
/// Number marker for [`Kind`]: renders the entry kind name in singular form.
pub struct Singular;
/// Number marker for [`Kind`]: renders the entry kind name in plural form.
pub struct Plural;
