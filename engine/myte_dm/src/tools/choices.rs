use myte_core::command::args_schema;
use rig::tool::{Tool, ToolContext, ToolExecutionError};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{SESSION_TOOLS_NOTE, SessionToolEnv, set_op_result};
use crate::session::SessionOp;

pub(crate) const CHOICES_RESULT: &str = "Choices scheduled. Now write the question as your final reply. \
     The user sees the choices below it.";

/// Args of [`ChoicesTool`], written by the calling master agent.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ChoicesToolArgs {
    /// The choice strings the user picks from. At least one, each non-empty.
    pub choices: Vec<String>,
    /// If true, the user may pick more than one choice, or none at all.
    pub multiple_choice: bool,
}

/// Session tool that sets [`SessionOp::Choices`]: the user answers the final
/// message of the round by picking from the given choices.
pub struct ChoicesTool {
    env: SessionToolEnv,
}

impl ChoicesTool {
    pub fn new(env: &SessionToolEnv) -> Self {
        Self { env: env.clone() }
    }
}

impl Tool for ChoicesTool {
    const NAME: &'static str = "offer_choices";

    type Output = String;
    type Error = ToolExecutionError;
    type Args = ChoicesToolArgs;

    fn description(&self) -> String {
        format!(
            "Schedules a pick list that ends your answer. Call this tool first. \
             Then write the question as prose in your final reply. \
             Do not write the question before the call. \
             With multiple_choice set, the user may pick several choices, or none. \
             The user can also answer with free text. {SESSION_TOOLS_NOTE}"
        )
    }

    fn parameters(&self) -> serde_json::Value {
        args_schema::<ChoicesToolArgs>().into()
    }

    async fn call(
        &self,
        _context: &mut ToolContext,
        args: Self::Args,
    ) -> Result<Self::Output, Self::Error> {
        let choices: Vec<String> = args
            .choices
            .iter()
            .map(|choice| choice.trim().to_string())
            .collect();
        if choices.is_empty() {
            return Err(ToolExecutionError::invalid_args(
                "the choice list is empty: give at least one choice",
            ));
        }
        if choices.iter().any(|choice| choice.is_empty()) {
            return Err(ToolExecutionError::invalid_args(
                "a choice string is empty: write every choice",
            ));
        }
        let replaced = self.env.state.set_op(SessionOp::Choices {
            choices,
            multiple_choice: args.multiple_choice,
        });
        Ok(set_op_result(CHOICES_RESULT, replaced.is_some()))
    }
}
