use std::marker::PhantomData;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Patch field for partial updates.                                                      
/// Omit to keep the current value. Set to null to clear. Set to a string to replace.     
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct Patch<T>(pub Option<Option<T>>);

impl<T> Patch<T> {
    /// Convert the raw patch value to an enum expressing its intent.
    pub fn intent(self) -> Intent<T> {
        match self.0 {
            None => Intent::Keep,
            Some(None) => Intent::Clear,
            Some(Some(value)) => Intent::Set(value),
        }
    }
}

pub enum Intent<T> {
    /// Keep the value as-is.
    Keep,
    /// Clear the value.
    Clear,
    /// Set the value.
    Set(T),
}

impl<T> Intent<T> {
    pub fn apply(self, target: &mut Option<T>) {
        match self {
            Intent::Keep => {}
            Intent::Clear => {
                *target = None;
            }
            Intent::Set(value) => {
                *target = Some(value);
            }
        }
    }
}

pub struct Create<T>(PhantomData<T>);
pub struct Edit<T>(PhantomData<T>);
