use std::fmt::Display;

use ts_rs::TS;

use crate::campaign::Campaign;
use crate::id::Id;
use crate::table::Table;

mod category;
mod macros;

pub use category::{Categorize, Category};
pub(crate) use macros::{address, categorize, entry, print, searchable, stored};

/// The capacity for `Self` to be stored in (and looked up from) the campaign.
pub trait Stored: Sized + Send + Sync + 'static {
    type Address: Display + Clone + Send + Sync + 'static;

    fn store(campaign: &Campaign) -> &impl Store<Self::Address, Self>;
    fn store_mut(campaign: &mut Campaign) -> &mut impl Store<Self::Address, Self>;

    fn find<'a>(a: &Self::Address, c: &'a Campaign) -> Option<&'a Self> {
        Self::store(c).get(a)
    }

    fn find_mut<'a>(a: &Self::Address, c: &'a mut Campaign) -> Option<&'a mut Self> {
        Self::store_mut(c).get_mut(a)
    }

    fn exists(a: &Self::Address, c: &Campaign) -> bool {
        Self::find(a, c).is_some()
    }

    fn insert_new(self, c: &mut Campaign) -> Self::Address {
        Self::store_mut(c).insert_new(self)
    }

    fn insert_at(self, a: Self::Address, c: &mut Campaign) -> Option<Self> {
        Self::store_mut(c).insert_at(a, self)
    }

    fn remove(a: &Self::Address, c: &mut Campaign) -> Option<Self> {
        Self::store_mut(c).remove(a)
    }
}

/// The capacity to store entries of `T` using addresses of `A`.
pub trait Store<A, T> {
    fn get(&self, a: &A) -> Option<&T>;
    fn get_mut(&mut self, a: &A) -> Option<&mut T>;
    fn insert_new(&mut self, t: T) -> A;
    fn insert_at(&mut self, a: A, t: T) -> Option<T>;
    fn remove(&mut self, a: &A) -> Option<T>;
}

impl<T: TS> Store<Id<T>, T> for Table<T> {
    fn get(&self, a: &Id<T>) -> Option<&T> {
        Table::get(self, a)
    }

    fn get_mut(&mut self, a: &Id<T>) -> Option<&mut T> {
        Table::get_mut(self, a)
    }

    fn insert_new(&mut self, t: T) -> Id<T> {
        Table::insert_new(self, t)
    }

    fn insert_at(&mut self, a: Id<T>, t: T) -> Option<T> {
        Table::insert_at(self, a, t)
    }

    fn remove(&mut self, a: &Id<T>) -> Option<T> {
        Table::remove(self, a)
    }
}

/// Capacity to carry an entry address of type `A`.
pub trait Address<A> {
    /// Get the entry address carried by this value.
    fn address(&self) -> &A;
}

/// Marker for entry types with only a single address.
#[derive(Clone, Copy, Debug)]
pub struct Singleton;

impl Display for Singleton {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "")
    }
}
