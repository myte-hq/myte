//! Utilities to edit campaign data.
//!
//! Create and edit commands validate their args before mutating anything;
//! see [`Validate`] and [`Issues`].

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

mod create;
mod edit;
mod validate;

pub use create::{Create, CreateCommand, CreateError, CreateReport};
pub use edit::{Edit, EditCommand, EditError, EditReport};
pub use validate::{Issues, Validate};

use crate::campaign::Label;

/// Patch for optional fields (`Option<T>`).
/// Omit to keep. null to clear. Set to replace.
/// Keep / Clear / Set — three states.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct Patch<T>(pub Option<T>);

impl<T: Label + PartialEq> Patch<T> {
    /// Apply the patch to a target value. `None` keeps the current value.
    pub fn apply(self, target: &mut T) -> FieldReport {
        match self.0 {
            None => FieldReport::Unchanged,
            Some(value) => {
                if target == &value {
                    FieldReport::Unchanged
                } else {
                    let from = target.short_label().to_string();
                    let to = value.short_label().to_string();

                    *target = value;

                    FieldReport::Changed { from, to }
                }
            }
        }
    }
}

impl<T> Default for Patch<T> {
    fn default() -> Self {
        Patch(None)
    }
}

/// Per-field change report, collected into an [`EditReport`].
#[derive(Debug, Clone)]
pub enum FieldReport {
    /// The field value did not change.
    Unchanged,
    /// The field value changed.
    Changed {
        /// Label of previous value.
        from: String,
        /// Label of current value.
        to: String,
    },
}
