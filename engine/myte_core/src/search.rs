use std::collections::HashSet;
use std::convert::Infallible;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::campaign::Category;
use crate::command::{Command, Query};
use crate::icons;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SearchArgs {
    #[serde(default)]
    /// If provided, the search will be limited to only categories named in this array.
    pub in_categories: HashSet<Category>,
    /// Substring search.
    pub text: String,
}

pub struct Search;
impl Command for Search {
    const CMD_NAME: &str = "search";

    fn description(&self) -> String {
        "Search through campagin content for matching text. Matches IDs, names and text fields using a substring search. Search is case-insensitive. For a quick search through all the lore and world, fill out `text` and leave the other arguments blank."
            .to_string()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        icons::search().into()
    }

    fn summary(&self, args: &Self::Args, campaign: &crate::campaign::Campaign) -> String {
        todo!()
    }
}
impl Query for Search {
    type Args = SearchArgs;
    type Output = String;
    type Error = Infallible;

    fn query(
        &self,
        _args: Self::Args,
        _c: &crate::campaign::Campaign,
    ) -> Result<Self::Output, Self::Error> {
        Ok("Search tool gooooooo".to_string())
    }
}
