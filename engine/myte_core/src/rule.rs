//! Campaign house rules - customize how the DM drives gameplay

use crate::campaign::{Category, entry};
use crate::command::Register;
use crate::crud::{Create, Edit};
use crate::field::{NameField, TextField};
use crate::icons;

/// House rule editing commands
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(HouseRule::build_create_command());
    reg.register(HouseRule::build_edit_command());
}

entry! {
    /// A named, actionable house rule for DM and players to uphold.
    /// All house rules are always visible in full in agent context.
    /// Keep each rule concrete and short to avoid overwhelming the DM.
    pub struct HouseRule {
        /// Short name that identifies this rule.
        pub name: NameField,
        /// What the DM and players must do to uphold this rule.
        /// Use direct, imperative sentences; a few sentences at most.
        pub instructions: TextField,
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
