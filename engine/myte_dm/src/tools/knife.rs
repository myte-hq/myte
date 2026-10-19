use std::sync::Arc;

use myte_core::command::args_schema;
use rig::tool::{Tool, ToolContext, ToolExecutionError};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::SessionToolEnv;
use crate::extra::{CutError, ExtraContext};

/// The most bytes of numbered lines that one [`KnifeTool`] call returns.
pub const KNIFE_CAP: usize = 40_000;

/// Args of [`KnifeTool`].
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct KnifeToolArgs {
    /// The first line of the cut, 1-based. Omit it to start at line 1.
    pub from: Option<usize>,
    /// The last line of the cut, inclusive. Omit it to cut to the end.
    pub to: Option<usize>,
    /// Keep only the lines of the range that hold this text, case-insensitive.
    /// Use it to find the lines to cut next.
    pub find: Option<String>,
}

/// Session tool that reads the extra context of the round in slices of numbered lines,
/// see [`crate::extra`]. It sets no session op.
pub struct KnifeTool {
    extra: Option<Arc<ExtraContext>>,
}

impl KnifeTool {
    pub fn new(env: &SessionToolEnv) -> Self {
        Self {
            extra: env.extra.clone(),
        }
    }
}

impl Tool for KnifeTool {
    const NAME: &'static str = "knife";

    type Output = String;
    type Error = ToolExecutionError;
    type Args = KnifeToolArgs;

    fn description(&self) -> String {
        format!(
            "Cuts numbered lines out of the extra context of this round. \
             The extra context is a long text outside your context window. \
             Your docs tell what it holds, and give its outline with the line range of each section. \
             Give `from` and `to` to cut a range. Give `find` to keep only the lines that hold a text. \
             One cut returns at most {KNIFE_CAP} bytes. When the cap stops a cut, the result tells where to go on."
        )
    }

    fn parameters(&self) -> serde_json::Value {
        args_schema::<KnifeToolArgs>().into()
    }

    async fn call(
        &self,
        _context: &mut ToolContext,
        args: Self::Args,
    ) -> Result<Self::Output, Self::Error> {
        let Some(extra) = &self.extra else {
            return Err(ToolExecutionError::other(
                "this round has no extra context: there is nothing to cut",
            ));
        };
        let find = args
            .find
            .as_deref()
            .map(str::trim)
            .filter(|find| !find.is_empty());
        let cut = match find {
            Some(needle) => extra.find(needle, args.from, args.to, KNIFE_CAP),
            None => extra.cut(args.from, args.to, KNIFE_CAP),
        }
        .map_err(|error| match error {
            CutError::Empty => ToolExecutionError::other(error.to_string()),
            _ => ToolExecutionError::invalid_args(error.to_string()),
        })?;

        let lines = extra.len();
        let mut head = match find {
            Some(needle) => format!(
                "{} lines hold \"{needle}\" in lines {}-{} of {lines}.",
                cut.matches, cut.from, cut.to
            ),
            None => format!("Lines {}-{} of {lines}.", cut.from, cut.to),
        };
        if cut.to < cut.end {
            head.push_str(&format!(
                " The cap stopped the cut. To go on, call again with `from` {}.",
                cut.to + 1
            ));
        }
        Ok(format!("{head}\n\n{}", cut.text))
    }
}
