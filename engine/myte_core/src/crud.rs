//! Utilities to edit campaign data.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

mod create;
mod edit;

pub use create::{Create, CreateCommand, CreateReport};
pub use edit::{Edit, EditCommand, EditReport};

fn to_value<T: Serialize>(input: &T) -> serde_json::Value {
    serde_json::to_value(input).unwrap_or_default()
}

/// Patch for optional fields (`Option<T>`).
/// Omit to keep. null to clear. Set to replace.
/// Keep / Clear / Set — three states.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct Patch<T>(pub Option<T>);

impl<T> Patch<T> {
    /// Apply the patch to a target value. `None` keeps the current value.
    pub fn apply(self, target: &mut T) {
        match self.0 {
            None => {}
            Some(value) => {
                *target = value;
            }
        }
    }

    /// Compare the patch against the current value, producing a [`FieldReport`].
    pub fn diff(&self, from: &T) -> FieldReport
    where
        T: Serialize,
    {
        match &self.0 {
            None => FieldReport::Unchanged,
            Some(to) => {
                let from = to_value(&from);
                let to = to_value(&to);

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

/// Per-field change report, collected into an [`EditReport`](crate::crud::edit::EditReport).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldReport {
    /// The field value did not change.
    Unchanged,
    /// The field value changed.
    Changed {
        /// Previous value as JSON.
        from: serde_json::Value,
        /// New value as JSON.
        to: serde_json::Value,
    },
}
