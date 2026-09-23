//! Campaign house rules - customize how the DM drives gameplay

use crate::campaign::{Campaign, Category, Entry, Label, categorize, impl_address};
use crate::command::Register;
use crate::crud::Patch;
use crate::crud::create::Create;
use crate::crud::edit::{Edit, patch_edit_methods};
use crate::field::{LabelField, NameField, TextField};
use crate::icons;
use crate::id::Id;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// House rule editing commands
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(HouseRule::build_create_command());
    reg.register(HouseRule::build_edit_command());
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

categorize!(
    HouseRule,
    Category::HouseRule,
    icons::rules(),
    "a",
    "house rule",
    "house rules",
);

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

/// Args for the `create_house_rule` command.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CreateHouseRuleArgs {
    /// Uniquely identifies this rule.
    pub name: NameField,
    /// Summary used for house rule listings.
    pub summary: LabelField,
    /// Optional long text field for this rule, available only via lookup.
    pub details: Option<TextField>,
}

impl Label for CreateHouseRuleArgs {
    fn label(&self) -> String {
        self.name.to_string()
    }
}

impl Create for HouseRule {
    const CREATE_CMD_NAME: &'static str = "create_house_rule";

    type CreateArgs = CreateHouseRuleArgs;

    fn create(args: Self::CreateArgs) -> Self {
        HouseRule {
            name: args.name,
            summary: args.summary,
            details: args.details,
        }
    }

    fn insert(addr: Self::Address, entry: Self, campaign: &mut Campaign) {
        campaign.rules.insert_at(addr, entry);
    }
}

/// Args for the `edit_house_rule` command.
/// All fields are [`Patch`]es; omit a field to keep its current value.
/// See the defaults caveat in [`Command::parameters`](crate::command::Command::parameters).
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
