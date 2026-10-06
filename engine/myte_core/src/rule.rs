//! Campaign house rules - customize how the DM drives gameplay

use crate::campaign::{Category, entry};
use crate::command::Register;
use crate::crud::{Create, Edit};
use crate::field::{LineField, NameField, TextField};
use crate::icons;

/// House rule editing commands
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(HouseRule::build_create_command());
    reg.register(HouseRule::build_edit_command());
}

entry! {
    /// A named, actionable house rule for DM and players to uphold.
    /// Name + summary meant to always be visible in agent context and must be kept short.
    /// Keep each rule concrete and short to avoid overwhelming the DM.
    pub struct HouseRule {
        /// Uniquely identifies this rule.
        pub name: NameField,
        /// Summary used for house rule listings; hard cap at 80 characters.
        pub summary: LineField,
        /// Optional long text field for this rule, available only via lookup.
        pub details: Option<TextField>,
    },
    label = name,
    stored = rules,
    categorize = {
        Category::HouseRule,
        icons::rules(),
        "a",
        "house rule",
        "house rules",
    }
}
