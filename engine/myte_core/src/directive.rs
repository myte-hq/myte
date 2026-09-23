//! Campaign directives - guidelines for the DM

use crate::campaign::{Category, Label, categorize, impl_singleton_address, impl_singleton_entry};
use crate::command::Register;
use crate::crud::Patch;
use crate::crud::edit::{Edit, patch_edit_methods};
use crate::field::{LabelField, TextField};
use crate::icons;
use serde::{Deserialize, Serialize};

/// Directive editing commands
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(Directives::build_edit_command());
}

/// Campaign-level direction and tone: title, premise, genre and voice.
/// A singleton [`Entry`] of the campaign, edited through the `edit_directives` command.
#[derive(Debug, Default, Clone, Serialize, Deserialize, ts_rs::TS)]
pub struct Directives {
    /// The title of this campaign.
    pub title: Option<LabelField>,
    /// A short premise for the campaign; what's the hook?
    pub premise: Option<TextField>,
    /// A genre of list of genres to lean towards within the campaign world.
    /// Guides the overall campaign mood, setting and use of genre tropes.
    /// Use niche subgenres and genre combos to provoke nuance and originality.
    pub genre: Option<TextField>,
    /// Instructions for how the DM should speak; tone, humor, writing style.
    pub voice: Option<TextField>,
}

impl Label for Directives {
    fn label(&self) -> String {
        "fields".to_string()
    }
}

/// Args for the `edit_directives` command.
/// All fields are [`Patch`]es; omit a field to keep its current value.
/// See the defaults caveat in [`Command::parameters`](crate::command::Command::parameters).
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct EditDirectivesArgs {
    /// The title of this campaign.
    #[serde(default)]
    title: Patch<Option<LabelField>>,
    /// A short premise for the campaign; what's the hook?
    #[serde(default)]
    premise: Patch<Option<TextField>>,
    /// A genre of list of genres to lean towards within the campaign world.
    /// Guides the overall campaign mood, setting and use of genre tropes.
    /// Use niche subgenres and genre combos to provoke nuance and originality.
    #[serde(default)]
    genre: Patch<Option<TextField>>,
    /// Instructions for how the DM should speak; tone, humor, writing style.
    #[serde(default)]
    voice: Patch<Option<TextField>>,
}

categorize!(
    Directives,
    Category::Directives,
    icons::directive(),
    "a",
    "directive",
    "directives",
);

impl_singleton_entry!(
    Directives,
    directives,
    "a",
    "directive",
    "directives",
    icons::directive()
);

impl_singleton_address!(EditDirectivesArgs);

impl Edit for Directives {
    const EDIT_CMD_NAME: &'static str = "edit_directives";

    type EditArgs = EditDirectivesArgs;

    patch_edit_methods!(self, args, [title, premise, genre, voice]);
}
