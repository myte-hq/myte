//! Utilities to edit campaign data.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

mod create;
mod edit;

pub use create::{Create, CreateCommand, CreateReport};
pub use edit::{Edit, EditCommand, EditReport};

use crate::campaign::Label;

/// Patch for optional fields (`Option<T>`).
/// Omit to keep. null to clear. Set to replace.
/// Keep / Clear / Set — three states.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct Patch<T>(pub Option<T>);

impl<T: Label> Patch<T> {
    /// Apply the patch to a target value. `None` keeps the current value.
    pub fn apply(self, target: &mut T) -> FieldReport {
        match self.0 {
            None => FieldReport::Unchanged,
            Some(value) => {
                let from = target.label().to_string();
                let to = value.label().to_string();

                *target = value;

                if from == to {
                    FieldReport::Unchanged
                } else {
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
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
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
