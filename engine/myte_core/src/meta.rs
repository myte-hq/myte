//! Campaign metadata to set genre, rules, voice etc.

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

/// Metadata editing commands
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(Metadata::build_edit_command());
    reg.register(HouseRule::build_create_command());
    reg.register(HouseRule::build_edit_command());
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

/// A named, actionable house rule for DM and players to uphold.
/// Name + summary meant to always be visible in agent context and must be kept short.
/// Keep each rule concrete and short to avoid overwhelming the DM.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct HouseRule {
    /// Uniquely identifies this rule.
    pub name: NameField,
    /// Summary used for house rule listings.
    pub summary: LabelField,
    /// Optional long text field for this rule, available only via lookup.
    #[serde(default)]
    pub details: Option<TextField>,
}

impl Label for HouseRule {
    fn label(&self) -> String {
        self.name.to_string()
    }
}

impl Entry for HouseRule {
    const SINGULAR: &str = "house rule";
    const PLURAL: &str = "house rules";
    type Address = Id<HouseRule>;

    fn icon() -> &'static str {
        icons::rules()
    }

    fn find<'a>(addr: &Self::Address, campaign: &'a Campaign) -> Option<&'a Self> {
        campaign.rules.get(addr)
    }

    fn find_mut<'a>(addr: &Self::Address, campaign: &'a mut Campaign) -> Option<&'a mut Self> {
        campaign.rules.get_mut(addr)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CreateHouseRuleArgs {
    /// Uniquely identifies this rule.
    pub name: NameField,
    /// Summary used for house rule listings.
    pub summary: LabelField,
    /// Optional long text field for this rule, available only via lookup.
    pub details: Option<TextField>,
}

impl Create for HouseRule {
    const CREATE_CMD_NAME: &'static str = "create_house_rule";

    type CreateArgs = CreateHouseRuleArgs;

    fn create(args: Self::CreateArgs) -> Result<Self, CommandError> {
        Ok(HouseRule {
            name: args.name,
            summary: args.summary,
            details: args.details,
        })
    }

    fn insert(addr: Self::Address, entry: Self, campaign: &mut Campaign) {
        campaign.rules.insert_at(addr, entry);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct EditHouseRuleArgs {
    /// ID of the house rule to edit.
    pub target: Id<HouseRule>,
    /// Uniquely identifies this rule.
    pub name: Patch<NameField>,
    /// Summary used for house rule listings.
    pub summary: Patch<LabelField>,
    /// Optional long text field for this rule, available only via lookup.
    #[serde(default)]
    pub details: Patch<Option<TextField>>,
}

impl_address!(EditHouseRuleArgs, Id<HouseRule>, target);

impl Edit for HouseRule {
    const EDIT_CMD_NAME: &'static str = "edit_house_rule";

    type EditArgs = EditHouseRuleArgs;

    patch_edit_methods!(self, args, [name, summary, details]);
}
