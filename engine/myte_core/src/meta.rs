use crate::campaign::{Label, impl_singleton_address, impl_singleton_entry};
use crate::command::Register;
use crate::crud::Patch;
use crate::crud::edit::{Edit, patch_edit_methods};
use crate::field::{LabelField, TextField};
use crate::icons;
use serde::{Deserialize, Serialize};

/// Metadata editing commands
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(Metadata::build_edit_command());
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, ts_rs::TS)]
pub struct Metadata {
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

impl Label for Metadata {
    fn label(&self) -> String {
        "fields".to_string()
    }
}

// TODO: in external table:
// An open set of "house rules" to uphold for the campaign.
// These are always visible in DM agent context.
// Keep each rule concrete and short to avoid overwhelming the DM.

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct EditMetadataArgs {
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
    Metadata,
    meta,
    "metadata",
    "metadata",
    "the campaign",
    icons::metadata()
);

impl_singleton_address!(EditMetadataArgs);

impl Edit for Metadata {
    const EDIT_CMD_NAME: &'static str = "edit_metadata";

    type EditArgs = EditMetadataArgs;

    patch_edit_methods!(self, args, [title, premise, genre, voice]);
}
