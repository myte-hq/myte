//! Campaign directives - guidelines for the DM

use crate::campaign::{
    Campaign, Entry, Label, impl_address, impl_singleton_address, impl_singleton_entry,
};
use crate::command::{CommandError, Register};
use crate::crud::Patch;
use crate::crud::create::Create;
use crate::crud::edit::{Edit, patch_edit_methods};
use crate::field::{LabelField, NameField, TextField};
use crate::icons;
use crate::id::Id;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Directive editing commands
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(Directives::build_edit_command());
}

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

impl_singleton_entry!(
    Directives,
    directives,
    "directive",
    "directives",
    "a",
    icons::directive()
);

impl_singleton_address!(EditDirectivesArgs);

impl Edit for Directives {
    const EDIT_CMD_NAME: &'static str = "edit_directives";

    type EditArgs = EditDirectivesArgs;

    patch_edit_methods!(self, args, [title, premise, genre, voice]);
}
