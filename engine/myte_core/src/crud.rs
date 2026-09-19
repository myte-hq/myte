//! Utilities to edit campaign data.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub mod create;
pub mod edit;

fn to_value<T: Serialize>(input: &T) -> serde_json::Value {
    serde_json::to_value(input).unwrap_or_default()
}

/// Patch for optional fields (`Option<T>`).
/// Omit to keep. null to clear. Set to replace.
/// Keep / Clear / Set — three states.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct Patch<T>(pub Option<T>);

impl<T> Patch<T> {
    pub fn apply(self, target: &mut T) {
        match self.0 {
            None => {}
            Some(value) => {
                *target = value;
            }
        }
    }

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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldReport {
    Unchanged,
    Changed {
        from: serde_json::Value,
        to: serde_json::Value,
    },
}
