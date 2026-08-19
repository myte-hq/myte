use crate::campaign::Campaign;
use crate::command::{Command, CommandResult, Output, Register};
use crate::crud::Patch;
use crate::field::{Label, Text};
use crate::icons;
use serde::{Deserialize, Serialize};

/// Metadata editing commands
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(EditMetadata);
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, ts_rs::TS)]
pub struct Metadata {
    /// The title of this campaign.
    pub title: Option<Label>,
    /// A short premise for the campaign; what's the hook?
    pub premise: Option<Text>,
    /// A genre of list of genres to lean towards within the campaign world.
    /// Guides the overall campaign mood, setting and use of genre tropes.
    /// Use niche subgenres and genre combos to provoke nuance and originality.
    pub genre: Option<Text>,
    /// Instructions for how the DM should speak; tone, humor, writing style.
    pub voice: Option<Text>,
    /// An open set of "house rules" to uphold for the campaign.
    /// These are always visible in DM agent context.
    /// Keep each rule concrete and short to avoid overwhelming the DM.
    pub rules: Vec<Text>,
}

pub struct EditMetadata;

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct EditMetadataArgs {
    /// The title of this campaign.
    #[serde(default)]
    title: Patch<Label>,
    /// A short premise for the campaign; what's the hook?
    #[serde(default)]
    premise: Patch<Text>,
    /// A genre of list of genres to lean towards within the campaign world.
    /// Guides the overall campaign mood, setting and use of genre tropes.
    /// Use niche subgenres and genre combos to provoke nuance and originality.
    #[serde(default)]
    genre: Patch<Text>,
    /// Instructions for how the DM should speak; tone, humor, writing style.
    #[serde(default)]
    voice: Patch<Text>,
    // TODO: Rules as add/remove/???
}

impl Command for EditMetadata {
    const NAME: &'static str = "edit_metadata";
    type Args = EditMetadataArgs;
    type OutputData = ();

    fn description(&self) -> String {
        "Update metadata for the campaign.".to_string()
    }

    fn icon(&self) -> &'static str {
        icons::edit()
    }

    fn summary(&self, _args: &Self::Args) -> String {
        "Update campaign metadata".to_string()
    }

    fn invoke(&self, args: Self::Args, _: &Campaign) -> CommandResult<Self::OutputData> {
        let mutation = |Campaign { meta, .. }: &mut Campaign| {
            args.title.intent().apply(&mut meta.title);
            args.premise.intent().apply(&mut meta.premise);
            args.genre.intent().apply(&mut meta.genre);
            args.voice.intent().apply(&mut meta.voice);
        };
        Ok(Output::message("Updated campaign metadata").and_mutate(mutation))
    }
}
