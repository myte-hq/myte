use crate::command::{CampaignGuard, Command, Success};
use crate::field::{Field, Label, ListField, ListFieldUpdate, OptField, OptFieldUpdate, Text};
use crate::icons;
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Serialize, Deserialize, ts_rs::TS)]
pub struct Metadata {
    /// The title of this campaign.
    pub title: OptField<Label>,
    /// A short premise for the campaign; what's the hook?
    pub premise: OptField<Label>,
    /// A genre of list of genres to lean towards within the campaign world.
    /// Guides the overall campaign mood, setting and use of genre tropes.
    /// Use niche subgenres and genre combos to provoke nuance and originality.
    pub genre: OptField<Label>,
    /// Instructions for how the DM should speak; tone, humor, writing style.
    pub voice: OptField<Text>,
    /// An open set of "house rules" to uphold for the campaign.
    /// Keep each rule concrete and short to avoid overwhelming the DM.
    pub rules: ListField<Text>,
}

pub struct EditMetadata;

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct EditMetadataArgs {
    /// The title of this campaign.
    #[serde(default)]
    title: OptFieldUpdate<Label>,
    /// A short premise for the campaign; what's the hook?
    #[serde(default)]
    premise: OptFieldUpdate<Label>,
    /// A genre of list of genres to lean towards within the campaign world.
    /// Guides the overall campaign mood, setting and use of genre tropes.
    /// Use niche subgenres and genre combos to provoke nuance and originality.
    #[serde(default)]
    genre: OptFieldUpdate<Label>,
    /// Instructions for how the DM should speak; tone, humor, writing style.
    #[serde(default)]
    voice: OptFieldUpdate<Text>,
    #[serde(default)]
    rules: ListFieldUpdate<Text>,
}

impl Command for EditMetadata {
    const NAME: &'static str = "edit_metadata";
    type Args = EditMetadataArgs;

    fn description(&self) -> String {
        "Update metadata for the campaign.".to_string()
    }

    fn icon(&self) -> &'static str {
        icons::edit()
    }

    fn summary(&self, args: &Self::Args) -> String {
        "Update campaign metadata".to_string()
    }

    fn run(&self, args: Self::Args, campaign: &mut CampaignGuard<'_>) -> crate::command::Result {
        let meta = &mut campaign.get_mut().meta;
        meta.title.apply(args.title);
        meta.premise.apply(args.premise);
        meta.genre.apply(args.genre);
        meta.voice.apply(args.voice);
        meta.rules.apply(args.rules);

        Ok(Success {
            message: "Updated campaign metadata".to_string(),
        })
    }
}
