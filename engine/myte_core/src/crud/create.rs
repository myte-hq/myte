//! The create half of CRUD: the [`Create`] trait and its generated [`CreateCommand`].

use std::borrow::Cow;
use std::marker::PhantomData;

use crate::campaign::{Campaign, Categorize, Label, Stored};
use crate::command::{ArgsSchema, Command, Invoke};
use crate::crud::Issues;
use crate::document::Print;
use crate::icons;

/// Abstracts over the operation of creating an entry in the campaign.
/// Any impl can be converted to a [`Command`].
pub trait Create: Stored {
    /// Command name for the generated create command, for example `create_house_rule`.
    const CREATE_CMD_NAME: &'static str;

    /// Argument type of the create command.
    type CreateArgs: ArgsSchema + Label;

    /// Create an instance of entry T from args.
    fn create(args: Self::CreateArgs) -> Self;

    /// Collect validation issues for the proposed create args.
    /// Called before [`Create::create`]; any found issue blocks the command.
    fn validate_create(args: &Self::CreateArgs, issues: &mut Issues);

    /// Build the [`Command`] that inserts new entries of this type into a [`Campaign`].
    fn build_create_command() -> CreateCommand<Self> {
        CreateCommand(PhantomData)
    }
}

/// A generated [`Command`] that creates and inserts an entry of type `T`.
/// Produced by [`Create::build_create_command`].
pub struct CreateCommand<T>(PhantomData<T>);

impl<T: Create + Label + Categorize> Invoke for CreateCommand<T> {
    type Args = T::CreateArgs;
    type Output<'c> = CreateReport;
    type Error = CreateError;

    fn invoke<'c>(
        &self,
        args: Self::Args,
        campaign: &'c mut Campaign,
    ) -> Result<Self::Output<'c>, Self::Error> {
        let mut issues = Issues::new();
        T::validate_create(&args, &mut issues);
        if !issues.is_empty() {
            return Err(CreateError::Validation(issues));
        }
        let entry = T::create(args);
        let category = T::category().name().to_string();
        let label = entry.short_label().to_string(); // Produce label while we still own `entry`.
        let address = entry.insert_new(campaign).to_string();
        Ok(CreateReport {
            category,
            label,
            address,
        })
    }
}

/// Errors that can occur when creating an entry through a [`CreateCommand`].
#[derive(Debug, thiserror::Error)]
pub enum CreateError {
    /// The args failed validation. The campaign was not modified.
    #[error("{0}")]
    Validation(Issues),
}

impl<T: Create + Label + Categorize> Command for CreateCommand<T> {
    const CMD_NAME: &'static str = T::CREATE_CMD_NAME;

    fn description(&self) -> String {
        let category = T::category().name().to_string();
        let article = T::ARTICLE;
        format!("Create {article} new {category}")
    }

    fn icon(&self) -> Cow<'_, str> {
        format!("{}{}", icons::create(), T::icon()).into()
    }

    fn summary(&self, args: &Self::Args, _: &Campaign) -> String {
        let category = T::category().name().to_string();
        let label = args.short_label();
        format!("Create {category}: {label}")
    }
}

/// User and agent facing consistent report shape for creating campaign data through commands.
#[derive(Debug, Default, Clone)]
pub struct CreateReport {
    /// The category of entry that was created.
    category: String,
    /// The label of the new entry.
    label: String,
    /// The address of the new entry.
    address: String,
}

impl Print for CreateReport {
    fn print<'a>(&'a self, doc: &mut crate::document::Document<'a>) {
        doc.pairs(vec![
            ("Category", self.category.as_str()),
            ("Label", self.label.as_str()),
            ("Address", self.address.as_str()),
        ]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::{LineField, NameField};
    use crate::rule::{CreateHouseRuleArgs, HouseRule};

    fn house_rule_args(summary: LineField) -> CreateHouseRuleArgs {
        CreateHouseRuleArgs {
            name: NameField::new("Flanking".into()),
            summary,
            details: None,
        }
    }

    #[test]
    fn create_rejects_overlong_summary() {
        let mut campaign = Campaign::default();
        let cmd = HouseRule::build_create_command();
        let args = house_rule_args(LineField::from("x".repeat(120)));
        let result = cmd.invoke(args, &mut campaign);
        assert!(matches!(result, Err(CreateError::Validation(_))));
        assert_eq!(campaign.rules.iter().count(), 0);
    }

    #[test]
    fn create_accepts_valid_args() {
        let mut campaign = Campaign::default();
        let cmd = HouseRule::build_create_command();
        let args = house_rule_args(LineField::from("Flankers get +2 to hit."));
        assert!(cmd.invoke(args, &mut campaign).is_ok());
        assert_eq!(campaign.rules.iter().count(), 1);
    }

    #[test]
    fn create_schema_states_line_cap() {
        let schema: serde_json::Value = HouseRule::build_create_command().parameters().into();
        let description = schema["properties"]["summary"]["description"]
            .as_str()
            .expect("summary schema carries a description");
        assert!(description.contains("80"));
    }
}
