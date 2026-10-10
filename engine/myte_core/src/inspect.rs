use std::convert::Infallible;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::campaign::Campaign;
use crate::command::{Command, Query};
use crate::icons;
use crate::lore::{LoreId, LoreRef};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct InspectArgs {
    /// The kind and ID of the lore entry to inspect.
    pub id: LoreId,
}

pub struct Inspect;
impl Command for Inspect {
    const CMD_NAME: &str = "inspect";

    fn description(&self) -> String {
        "Inspect a single lore entry by ID.".to_string()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        icons::inspect().into()
    }

    fn summary(&self, args: &Self::Args, _: &Campaign) -> String {
        format!("Inspect {0}", args.id)
    }
}

impl<'a> Query for Inspect {
    type Args = InspectArgs;
    type Output = LoreRef<'a>;
    type Error = Infallible;

    fn query(&self, args: Self::Args, c: &Campaign) -> Result<Self::Output, Self::Error> {}
}
