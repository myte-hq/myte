use std::collections::HashSet;
use std::convert::Infallible;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::campaign::{Campaign, Category};
use crate::command::{Command, Query};
use crate::icons;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SearchArgs {
    /// Search is filtered by entries with content text matching `text` as a substring.
    #[serde(default)]
    pub text: Option<String>,
    /// Search is filtered to only categories named in this array, unless the array is empty.
    #[serde(default)]
    pub in_categories: HashSet<Category>,
}

pub struct Search;
impl Command for Search {
    const CMD_NAME: &str = "search";

    fn description(&self) -> String {
        "Search through campagin content for matching text. Matches IDs, names and text fields using a substring search. Search is case-insensitive. For a quick scan through all the lore and world, leave arguments as `{}`."
            .to_string()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        icons::search().into()
    }

    fn summary(&self, args: &Self::Args, campaign: &Campaign) -> String {
        todo!()
    }
}
impl Query for Search {
    type Args = SearchArgs;
    type Output<'c> = String;
    type Error = Infallible;

    fn query<'c>(
        &self,
        _args: Self::Args,
        _c: &'c Campaign,
    ) -> Result<Self::Output<'c>, Self::Error> {
        Ok("Search tool is not ready yet. try inspect".to_string())
    }
}
